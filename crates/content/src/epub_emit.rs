//! Deterministic reflowable EPUB 3.3 content emitter.
//!
//! The package is built from the existing typed content model and has no
//! external production dependencies. Publication metadata is supplied by the
//! caller; no timestamp is read from the host clock. All XML and archive
//! resources are validated before a deterministic ZIP buffer is returned.

use crate::epub_zip::{StoredEntry, crc32, write_stored_zip};
use crate::html_emit::{css_font_family, mathml, number};
use crate::{
    Block, ChapterBlock, ChapterDocument, Document, EditionError, EditionKind, ImagePath, Inline,
    LayoutMap, LayoutProfile, Theme,
};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
const MIMETYPE_BYTES: &[u8] = b"application/epub+zip";

/// Caller-supplied publication metadata for an EPUB edition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpubMetadata {
    /// Non-empty unique publication identifier.
    pub identifier: String,
    /// Non-empty publication title.
    pub title: String,
    /// Non-empty BCP 47 language tag such as `zh-CN` or `en`.
    pub language: String,
    /// Valid UTC timestamp in `YYYY-MM-DDThh:mm:ssZ` form.
    pub modified: String,
}

/// A controlled static image resource for an EPUB package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpubResource {
    path: ImagePath,
    media_type: &'static str,
    bytes: Vec<u8>,
}

impl EpubResource {
    /// Construct a controlled static PNG resource with an explicit media type.
    ///
    /// This backwards-compatible constructor is PNG-only; use `jpeg` with the host validator for JPEG. The bytes are validated as
    /// a complete static PNG with valid chunk CRCs before this constructor
    /// succeeds.
    pub fn new(path: ImagePath, media_type: &str, bytes: Vec<u8>) -> Result<Self, EditionError> {
        if media_type != "image/png" {
            return Err(EditionError::InvalidResource {
                path,
                message: "PNG constructor requires image/png; pass verified JPEGs to EpubResource::jpeg",
            });
        }
        // Preserve the legacy PNG API, but never package PNG bytes under a
        // recognized JPEG filename. Media detection is not extension-only.
        if path.as_str().rsplit_once('.').is_some_and(|(_, suffix)| {
            suffix.eq_ignore_ascii_case("jpg") || suffix.eq_ignore_ascii_case("jpeg")
        }) {
            return Err(invalid_resource(&path, "PNG bytes under a JPEG filename"));
        }
        validate_png(&path, &bytes)?;
        Ok(Self {
            path,
            media_type: "image/png",
            bytes,
        })
    }

    /// Construct a validated static PNG resource.
    pub fn png(path: ImagePath, bytes: Vec<u8>) -> Result<Self, EditionError> {
        Self::new(path, "image/png", bytes)
    }

    /// Construct a JPEG from the same original bytes the host has decoded.
    /// The callback must verify the supported marker/frame/profile policy
    /// against this actual slice (not a filename or a separately opened file).
    /// This content-only crate deliberately does not depend on an image decoder.
    pub fn jpeg(
        path: ImagePath,
        bytes: Vec<u8>,
        inspect: impl FnOnce(&[u8]) -> Result<(u32, u32), &'static str>,
    ) -> Result<Self, EditionError> {
        let suffix = path.as_str().rsplit('.').next().unwrap_or_default();
        if !(suffix.eq_ignore_ascii_case("jpg") || suffix.eq_ignore_ascii_case("jpeg"))
            || !bytes.starts_with(&[0xff, 0xd8, 0xff])
            || !bytes.ends_with(&[0xff, 0xd9])
        {
            return Err(invalid_resource(&path, "JPEG name or envelope mismatch"));
        }
        let (w, h) = inspect(&bytes).map_err(|msg| invalid_resource(&path, msg))?;
        if w == 0 || h == 0 {
            return Err(invalid_resource(&path, "zero JPEG dimensions"));
        }
        Ok(Self {
            path,
            media_type: "image/jpeg",
            bytes,
        })
    }

    pub fn path(&self) -> &ImagePath {
        &self.path
    }

    pub fn media_type(&self) -> &'static str {
        self.media_type
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// A deterministic EPUB 3.3 package and its content-to-anchor layout map.
#[derive(Clone, Debug, PartialEq)]
pub struct EpubEdition {
    pub bytes: Vec<u8>,
    pub layout: LayoutMap,
}

/// Emit a deterministic reflowable EPUB 3.3 package from a validated document.
///
/// `resources` must contain exactly the referenced static image resources. Every
/// referenced path must be present once, every supplied path must be referenced
/// by a figure, and conflicting or malformed resources are rejected.
pub fn emit_epub(
    document: &Document,
    metadata: &EpubMetadata,
    theme: &Theme,
    resources: &[EpubResource],
) -> Result<EpubEdition, EditionError> {
    theme.validate()?;
    validate_metadata(metadata)?;
    document.validate().map_err(EditionError::InvalidDocument)?;
    validate_document_xml(document)?;

    let mapped = map_resources(document, resources)?;
    let has_math = document_has_math(document);
    let container = container_xml();
    let package = package_xml(metadata, &mapped, has_math);
    let navigation = navigation_xhtml(metadata, document)?;
    let content = content_xhtml(document, metadata, theme, &mapped)?;

    let mut entries = Vec::with_capacity(5 + mapped.len());
    entries.push(StoredEntry {
        name: "mimetype",
        data: MIMETYPE_BYTES,
    });
    entries.push(StoredEntry {
        name: "META-INF/container.xml",
        data: container.as_bytes(),
    });
    entries.push(StoredEntry {
        name: "EPUB/package.opf",
        data: package.as_bytes(),
    });
    entries.push(StoredEntry {
        name: "EPUB/nav.xhtml",
        data: navigation.as_bytes(),
    });
    entries.push(StoredEntry {
        name: "EPUB/content.xhtml",
        data: content.as_bytes(),
    });
    for item in &mapped {
        entries.push(StoredEntry {
            name: item.zip_path.as_str(),
            data: item.resource.bytes(),
        });
    }

    let bytes = write_stored_zip(&entries)?;
    let layout = LayoutMap::from_document(document, EditionKind::Epub3, theme, LayoutProfile::Epub);
    Ok(EpubEdition { bytes, layout })
}

/// Emit a deterministic reflowable EPUB 3.3 package from a validated chapter.
///
/// The single navigation document mirrors the chapter hierarchy with nested
/// lists, while the single content document keeps the source order of sections
/// and blocks. Each logical image table is one figure with one caption; its
/// parts appear in order with relative resource links and distinct alternative
/// names. Supplied resources must match the chapter's referenced paths exactly.
pub fn emit_chapter_epub(
    chapter: &ChapterDocument,
    metadata: &EpubMetadata,
    theme: &Theme,
    resources: &[EpubResource],
) -> Result<EpubEdition, EditionError> {
    theme.validate()?;
    validate_metadata(metadata)?;
    validate_chapter_xml(chapter)?;

    let mapped = map_chapter_resources(chapter, resources)?;
    let has_math = chapter_has_math(chapter);
    let container = container_xml();
    let package = package_xml(metadata, &mapped, has_math);
    let navigation = chapter_navigation_xhtml(metadata, chapter)?;
    let content = chapter_content_xhtml(chapter, metadata, theme, &mapped)?;

    let mut entries = Vec::with_capacity(5 + mapped.len());
    entries.push(StoredEntry {
        name: "mimetype",
        data: MIMETYPE_BYTES,
    });
    entries.push(StoredEntry {
        name: "META-INF/container.xml",
        data: container.as_bytes(),
    });
    entries.push(StoredEntry {
        name: "EPUB/package.opf",
        data: package.as_bytes(),
    });
    entries.push(StoredEntry {
        name: "EPUB/nav.xhtml",
        data: navigation.as_bytes(),
    });
    entries.push(StoredEntry {
        name: "EPUB/content.xhtml",
        data: content.as_bytes(),
    });
    for item in &mapped {
        entries.push(StoredEntry {
            name: item.zip_path.as_str(),
            data: item.resource.bytes(),
        });
    }

    let bytes = write_stored_zip(&entries)?;
    let layout = LayoutMap::from_chapter(chapter, EditionKind::Epub3, theme, LayoutProfile::Epub);
    Ok(EpubEdition { bytes, layout })
}

fn validate_metadata(metadata: &EpubMetadata) -> Result<(), EditionError> {
    for (field, value) in [
        ("identifier", metadata.identifier.as_str()),
        ("title", metadata.title.as_str()),
        ("language", metadata.language.as_str()),
        ("modified", metadata.modified.as_str()),
    ] {
        if value.trim().is_empty() || value.trim() != value {
            return Err(EditionError::InvalidMetadata {
                field,
                message: "must be non-empty without leading or trailing whitespace",
            });
        }
        validate_xml_chars(value, field)?;
    }
    validate_language(&metadata.language)?;
    validate_modified(&metadata.modified)?;
    Ok(())
}

fn validate_language(language: &str) -> Result<(), EditionError> {
    if language.len() > 64 || !language.is_ascii() {
        return Err(EditionError::InvalidMetadata {
            field: "language",
            message: "must be an ASCII BCP 47 language tag",
        });
    }
    let mut parts = language.split('-');
    let primary = parts.next().unwrap_or_default();
    if !(2..=8).contains(&primary.len()) || !primary.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return Err(EditionError::InvalidMetadata {
            field: "language",
            message: "must start with a 2-8 letter primary language subtag",
        });
    }
    for part in parts {
        if part.is_empty()
            || part.len() > 8
            || !part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(EditionError::InvalidMetadata {
                field: "language",
                message: "must contain only ASCII subtags",
            });
        }
    }
    Ok(())
}

fn validate_modified(modified: &str) -> Result<(), EditionError> {
    let bytes = modified.as_bytes();
    if bytes.len() != 20 {
        return Err(invalid_modified());
    }
    for (index, expected) in [
        (4, b'-'),
        (7, b'-'),
        (10, b'T'),
        (13, b':'),
        (16, b':'),
        (19, b'Z'),
    ] {
        if bytes[index] != expected {
            return Err(invalid_modified());
        }
    }
    let parse = |start: usize, end: usize| -> Option<u32> {
        let slice = modified.get(start..end)?;
        if !slice.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        slice.parse().ok()
    };
    let Some(year) = parse(0, 4) else {
        return Err(invalid_modified());
    };
    let Some(month) = parse(5, 7) else {
        return Err(invalid_modified());
    };
    let Some(day) = parse(8, 10) else {
        return Err(invalid_modified());
    };
    let Some(hour) = parse(11, 13) else {
        return Err(invalid_modified());
    };
    let Some(minute) = parse(14, 16) else {
        return Err(invalid_modified());
    };
    let Some(second) = parse(17, 19) else {
        return Err(invalid_modified());
    };
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return Err(invalid_modified());
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(invalid_modified()),
    };
    if day == 0 || day > days {
        return Err(invalid_modified());
    }
    Ok(())
}

fn invalid_modified() -> EditionError {
    EditionError::InvalidMetadata {
        field: "modified",
        message: "must be a valid UTC timestamp formatted YYYY-MM-DDThh:mm:ssZ",
    }
}

fn validate_xml_chars(value: &str, field: &'static str) -> Result<(), EditionError> {
    for character in value.chars() {
        let code = u32::from(character);
        let legal = matches!(code, 0x9 | 0xa | 0xd)
            || (0x20..=0xd7ff).contains(&code)
            || (0xe000..=0xfffd).contains(&code)
            || (0x10000..=0x10ffff).contains(&code);
        if !legal || (character.is_control() && !matches!(character, '\t' | '\n' | '\r')) {
            return Err(EditionError::InvalidXml { field });
        }
    }
    Ok(())
}

fn validate_document_xml(document: &Document) -> Result<(), EditionError> {
    for section in &document.sections {
        validate_xml_chars(section.id.as_str(), "section id")?;
        validate_xml_chars(&section.title, "section title")?;
        for block in &section.blocks {
            validate_xml_chars(block.id().as_str(), "block id")?;
            match block {
                Block::Paragraph(paragraph) => validate_inlines_xml(&paragraph.content)?,
                Block::Note(note) => validate_inlines_xml(&note.content)?,
                Block::Figure(figure) => {
                    validate_xml_chars(&figure.alt, "figure alt text")?;
                    validate_xml_chars(figure.path.as_str(), "figure path")?;
                }
                Block::Formula(formula) => {
                    validate_xml_chars(&formula.source, "formula source")?;
                    validate_xml_chars(&formula.alt, "formula alt text")?;
                }
            }
        }
    }
    Ok(())
}

fn validate_inlines_xml(inlines: &[Inline]) -> Result<(), EditionError> {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => validate_xml_chars(text, "paragraph text")?,
            Inline::Reference { label, .. } => validate_xml_chars(label, "reference label")?,
            Inline::Math { source, alt, .. } => {
                validate_xml_chars(source, "inline formula source")?;
                validate_xml_chars(alt, "inline formula alt text")?;
            }
        }
    }
    Ok(())
}

fn validate_png(path: &ImagePath, bytes: &[u8]) -> Result<(), EditionError> {
    if bytes.len() < 8 + 25 + 12 || bytes[..8] != PNG_SIGNATURE {
        return Err(invalid_resource(path, "bad or truncated PNG signature"));
    }
    let mut offset = 8usize;
    let mut first = true;
    let mut saw_ihdr = false;
    let mut saw_iend = false;
    while offset < bytes.len() {
        if bytes.len() - offset < 12 {
            return Err(invalid_resource(path, "truncated PNG chunk header"));
        }
        let length = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .expect("four-byte PNG chunk length"),
        ) as usize;
        let chunk_end = offset
            .checked_add(12)
            .and_then(|value| value.checked_add(length))
            .ok_or_else(|| invalid_resource(path, "PNG chunk length overflow"))?;
        if chunk_end > bytes.len() {
            return Err(invalid_resource(path, "PNG chunk extends beyond file"));
        }
        let chunk_type = &bytes[offset + 4..offset + 8];
        let data = &bytes[offset + 8..offset + 8 + length];
        let expected_crc = u32::from_be_bytes(
            bytes[chunk_end - 4..chunk_end]
                .try_into()
                .expect("four-byte PNG chunk CRC"),
        );
        if crc32(&bytes[offset + 4..chunk_end - 4]) != expected_crc {
            return Err(invalid_resource(path, "PNG chunk CRC mismatch"));
        }
        if first && chunk_type != b"IHDR" {
            return Err(invalid_resource(path, "PNG must begin with IHDR"));
        }
        match chunk_type {
            b"IHDR" => {
                if saw_ihdr || !first || length != 13 {
                    return Err(invalid_resource(path, "invalid or duplicate PNG IHDR"));
                }
                let width = u32::from_be_bytes(data[0..4].try_into().expect("PNG width"));
                let height = u32::from_be_bytes(data[4..8].try_into().expect("PNG height"));
                if width == 0 || height == 0 {
                    return Err(invalid_resource(path, "PNG dimensions must be non-zero"));
                }
                let bit_depth = data[8];
                let color_type = data[9];
                let valid_depth = matches!(bit_depth, 1 | 2 | 4 | 8 | 16);
                let valid_color = matches!(color_type, 0 | 2 | 3 | 4 | 6);
                if !valid_depth
                    || !valid_color
                    || data[10] != 0
                    || data[11] != 0
                    || !matches!(data[12], 0 | 1)
                {
                    return Err(invalid_resource(path, "invalid PNG IHDR fields"));
                }
                saw_ihdr = true;
            }
            b"IEND" => {
                if length != 0 || saw_iend || !saw_ihdr || chunk_end != bytes.len() {
                    return Err(invalid_resource(path, "invalid PNG IEND"));
                }
                saw_iend = true;
            }
            b"acTL" | b"fcTL" | b"fdAT" => {
                return Err(invalid_resource(path, "animated PNG is not supported"));
            }
            b"iCCP" => {
                return Err(invalid_resource(
                    path,
                    "embedded ICC profile is not supported",
                ));
            }
            _ => {}
        }
        first = false;
        offset = chunk_end;
        if saw_iend {
            break;
        }
    }
    if !saw_ihdr || !saw_iend {
        return Err(invalid_resource(path, "PNG is missing IHDR or IEND"));
    }
    Ok(())
}

fn invalid_resource(path: &ImagePath, message: &'static str) -> EditionError {
    EditionError::InvalidResource {
        path: path.clone(),
        message,
    }
}

struct MappedResource<'a> {
    resource: &'a EpubResource,
    href: String,
    zip_path: String,
}

fn map_resources<'a>(
    document: &Document,
    resources: &'a [EpubResource],
) -> Result<Vec<MappedResource<'a>>, EditionError> {
    map_resource_paths(
        document
            .sections
            .iter()
            .flat_map(|section| &section.blocks)
            .filter_map(|block| match block {
                Block::Figure(figure) => Some(&figure.path),
                _ => None,
            }),
        resources,
    )
}

fn map_chapter_resources<'a>(
    chapter: &ChapterDocument,
    resources: &'a [EpubResource],
) -> Result<Vec<MappedResource<'a>>, EditionError> {
    map_resource_paths(
        chapter.image_references().map(|reference| reference.path()),
        resources,
    )
}

fn map_resource_paths<'a, 'p>(
    paths: impl Iterator<Item = &'p ImagePath>,
    resources: &'a [EpubResource],
) -> Result<Vec<MappedResource<'a>>, EditionError> {
    let mut by_path: HashMap<&str, &EpubResource> = HashMap::with_capacity(resources.len());
    let mut folded: HashMap<String, &str> = HashMap::with_capacity(resources.len());
    for resource in resources {
        let path = resource.path.as_str();
        if by_path.insert(path, resource).is_some() {
            return Err(EditionError::DuplicateResource(resource.path.clone()));
        }
        let lower = path.to_ascii_lowercase();
        if let Some(previous) = folded.insert(lower, path)
            && previous != path
        {
            return Err(EditionError::InvalidResource {
                path: resource.path.clone(),
                message: "resource path conflicts case-insensitively",
            });
        }
    }

    let mut referenced = HashSet::new();
    for path in paths {
        if !by_path.contains_key(path.as_str()) {
            return Err(EditionError::MissingResource(path.clone()));
        }
        referenced.insert(path.as_str());
    }
    for resource in resources {
        if !referenced.contains(resource.path.as_str()) {
            return Err(EditionError::UnexpectedResource(resource.path.clone()));
        }
    }

    let mut mapped: Vec<MappedResource<'a>> = resources
        .iter()
        .map(|resource| MappedResource {
            resource,
            href: format!("images/{}", resource.path.as_str()),
            zip_path: format!("EPUB/images/{}", resource.path.as_str()),
        })
        .collect();
    mapped.sort_by(|left, right| {
        left.resource
            .path
            .as_str()
            .cmp(right.resource.path.as_str())
    });
    Ok(mapped)
}

fn document_has_math(document: &Document) -> bool {
    document.sections.iter().any(|section| {
        section.blocks.iter().any(|block| match block {
            Block::Formula(_) => true,
            Block::Paragraph(paragraph) => paragraph
                .content
                .iter()
                .any(|inline| matches!(inline, Inline::Math { .. })),
            Block::Note(note) => note
                .content
                .iter()
                .any(|inline| matches!(inline, Inline::Math { .. })),
            Block::Figure(_) => false,
        })
    })
}

fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
}

fn container_xml() -> String {
    [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">",
        "  <rootfiles>",
        "    <rootfile full-path=\"EPUB/package.opf\" media-type=\"application/oebps-package+xml\"/>",
        "  </rootfiles>",
        "</container>",
        "",
    ]
    .join("\n")
}

fn package_xml(metadata: &EpubMetadata, mapped: &[MappedResource<'_>], has_math: bool) -> String {
    let identifier = escape_xml(&metadata.identifier);
    let title = escape_xml(&metadata.title);
    let language = escape_xml(&metadata.language);
    let modified = escape_xml(&metadata.modified);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"pub-id\">\n");
    out.push_str("  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    writeln!(
        out,
        "    <dc:identifier id=\"pub-id\">{identifier}</dc:identifier>"
    )
    .unwrap();
    writeln!(out, "    <dc:title>{title}</dc:title>").unwrap();
    writeln!(out, "    <dc:language>{language}</dc:language>").unwrap();
    writeln!(
        out,
        "    <meta property=\"dcterms:modified\">{modified}</meta>"
    )
    .unwrap();
    out.push_str("  </metadata>\n");
    out.push_str("  <manifest>\n");
    out.push_str("    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n");
    if has_math {
        out.push_str("    <item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\" properties=\"mathml\"/>\n");
    } else {
        out.push_str("    <item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\"/>\n");
    }
    for (index, item) in mapped.iter().enumerate() {
        writeln!(
            out,
            "    <item id=\"img-{}\" href=\"{}\" media-type=\"{}\"/>",
            index + 1,
            escape_xml(&item.href),
            item.resource.media_type()
        )
        .unwrap();
    }
    out.push_str("  </manifest>\n");
    out.push_str("  <spine>\n");
    out.push_str("    <itemref idref=\"content\"/>\n");
    out.push_str("  </spine>\n");
    out.push_str("</package>\n");
    out
}

fn navigation_xhtml(metadata: &EpubMetadata, document: &Document) -> Result<String, EditionError> {
    let language = escape_xml(&metadata.language);
    let title = escape_xml(&metadata.title);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE html>\n");
    writeln!(
        out,
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{language}\" lang=\"{language}\">"
    )
    .unwrap();
    out.push_str("  <head>\n");
    out.push_str("    <meta charset=\"utf-8\"/>\n");
    writeln!(out, "    <title>{title}</title>").unwrap();
    out.push_str("  </head>\n");
    out.push_str("  <body>\n");
    out.push_str("    <nav epub:type=\"toc\" id=\"toc\">\n");
    out.push_str("      <h1>目录</h1>\n");
    out.push_str("      <ol>\n");
    for section in &document.sections {
        let id = escape_xml(section.id.as_str());
        let section_title = escape_xml(&section.title);
        writeln!(
            out,
            "        <li><a href=\"content.xhtml#{id}\">{section_title}</a></li>"
        )
        .unwrap();
    }
    out.push_str("      </ol>\n");
    out.push_str("    </nav>\n");
    out.push_str("  </body>\n");
    out.push_str("</html>\n");
    Ok(out)
}

fn stylesheet(theme: &Theme) -> String {
    let mut css = String::new();
    let body_family = css_font_family(&theme.body_family, "serif");
    let heading_family = css_font_family(&theme.heading_family, "serif");
    let formula_family = css_font_family(&theme.formula_family, "math");
    writeln!(
        css,
        "html {{ color: {}; background: {}; }}",
        theme.text_color.css_hex(),
        theme.background.css_hex()
    )
    .unwrap();
    writeln!(
        css,
        "body {{ margin: 0 auto; max-width: 42rem; padding: 1.5rem 1.25rem 3rem; background: {}; color: {}; font-family: {}; font-size: {}pt; line-height: 1.75; }}",
        theme.background.css_hex(),
        theme.text_color.css_hex(),
        body_family,
        number(theme.body_size_pt)
    )
    .unwrap();
    writeln!(css, "section {{ margin-block: 2.5rem; }}").unwrap();
    writeln!(
        css,
        "h2 {{ margin: 0 0 1rem; color: {}; font-family: {}; font-size: {}pt; line-height: 1.3; }}",
        theme.accent_color.css_hex(),
        heading_family,
        number(theme.heading_size_pt)
    )
    .unwrap();
    writeln!(css, "p {{ margin: 0 0 1rem; }}").unwrap();
    writeln!(css, "a {{ color: {}; }}", theme.accent_color.css_hex()).unwrap();
    writeln!(
        css,
        ".note {{ margin: 1rem 0; padding: 0.65rem 0.9rem; border: 1px solid {}; border-radius: 0.35rem; background: {}; color: {}; }}",
        theme.muted_color.css_hex(),
        theme.background.css_hex(),
        theme.text_color.css_hex()
    )
    .unwrap();
    writeln!(
        css,
        ".note summary {{ color: {}; font-size: {}pt; }}",
        theme.accent_color.css_hex(),
        number(theme.note_size_pt)
    )
    .unwrap();
    writeln!(css, "figure {{ margin: 1.5rem 0; }}").unwrap();
    writeln!(css, "figure img {{ max-width: 100%; height: auto; }}").unwrap();
    writeln!(
        css,
        "figcaption {{ margin-top: 0.4rem; color: {}; font-size: {}pt; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )
    .unwrap();
    writeln!(
        css,
        ".formula {{ box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain; padding: 0.75rem 0.9rem; border-left: 0.2rem solid {}; background: {}; }}",
        theme.accent_color.css_hex(),
        theme.background.css_hex()
    )
    .unwrap();
    writeln!(
        css,
        ".formula math {{ display: block; width: max-content; min-width: 100%; max-width: none; color: {}; font-family: {}; font-size: {}pt; }}",
        theme.text_color.css_hex(),
        formula_family,
        number(theme.body_size_pt)
    )
    .unwrap();
    writeln!(
        css,
        ".formula-alt {{ display: block; margin-top: 0.35rem; color: {}; font-size: {}pt; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )
    .unwrap();
    writeln!(
        css,
        "math[display=\"inline\"] {{ font-family: {}; font-size: 1em; color: {}; }}",
        formula_family,
        theme.text_color.css_hex()
    )
    .unwrap();
    css
}

fn inline_xhtml(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => out.push_str(&escape_xml(text)),
            Inline::Reference { label, target, .. } => {
                write!(
                    out,
                    "<a href=\"#{}\">{}</a>",
                    escape_xml(target.as_str()),
                    escape_xml(label)
                )
                .unwrap();
            }
            Inline::Math { alt, expr, .. } => {
                write!(
                    out,
                    "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\" aria-label=\"{}\">{}</math>",
                    escape_xml(alt),
                    mathml(expr)
                )
                .unwrap();
            }
        }
    }
    out
}

fn content_xhtml(
    document: &Document,
    metadata: &EpubMetadata,
    theme: &Theme,
    mapped: &[MappedResource<'_>],
) -> Result<String, EditionError> {
    let language = escape_xml(&metadata.language);
    let title = escape_xml(&metadata.title);
    let mut image_hrefs = HashMap::new();
    for item in mapped {
        image_hrefs.insert(item.resource.path().as_str(), item.href.as_str());
    }
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE html>\n");
    writeln!(
        out,
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"{language}\" lang=\"{language}\">"
    )
    .unwrap();
    out.push_str("  <head>\n");
    out.push_str("    <meta charset=\"utf-8\"/>\n");
    writeln!(out, "    <title>{title}</title>").unwrap();
    out.push_str("    <style>\n");
    out.push_str(&escape_xml(&stylesheet(theme)));
    out.push_str("    </style>\n");
    out.push_str("  </head>\n");
    out.push_str("  <body>\n");
    out.push_str("    <main>\n");
    for section in &document.sections {
        let id = escape_xml(section.id.as_str());
        let heading_id = format!("_if_heading_{}", section.id.as_str());
        writeln!(
            out,
            "      <section id=\"{id}\" data-content-id=\"{id}\" aria-labelledby=\"{}\">",
            escape_xml(&heading_id)
        )
        .unwrap();
        writeln!(
            out,
            "        <h2 id=\"{}\">{}</h2>",
            escape_xml(&heading_id),
            escape_xml(&section.title)
        )
        .unwrap();
        for block in &section.blocks {
            let block_id = escape_xml(block.id().as_str());
            match block {
                Block::Paragraph(paragraph) => {
                    writeln!(
                        out,
                        "        <p id=\"{block_id}\" data-content-id=\"{block_id}\">{}</p>",
                        inline_xhtml(&paragraph.content)
                    )
                    .unwrap();
                }
                Block::Note(note) => {
                    writeln!(
                        out,
                        "        <details id=\"{block_id}\" class=\"note\" data-content-id=\"{block_id}\"><summary>注释</summary><p>{}</p></details>",
                        inline_xhtml(&note.content)
                    )
                    .unwrap();
                }
                Block::Figure(figure) => {
                    let href = image_hrefs
                        .get(figure.path.as_str())
                        .ok_or_else(|| EditionError::MissingResource(figure.path.clone()))?;
                    writeln!(
                        out,
                        "        <figure id=\"{block_id}\" data-content-id=\"{block_id}\"><img src=\"{}\" alt=\"{}\"/><figcaption>{}</figcaption></figure>",
                        escape_xml(href),
                        escape_xml(&figure.alt),
                        escape_xml(&figure.alt)
                    )
                    .unwrap();
                }
                Block::Formula(formula) => {
                    writeln!(
                        out,
                        "        <figure id=\"{block_id}\" class=\"formula\" tabindex=\"0\" data-content-id=\"{block_id}\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\" aria-label=\"{}\">{}</math><span class=\"formula-alt\">{}</span></figure>",
                        escape_xml(&formula.alt),
                        mathml(&formula.expr),
                        escape_xml(&formula.alt)
                    )
                    .unwrap();
                }
            }
        }
        out.push_str("      </section>\n");
    }
    out.push_str("    </main>\n");
    out.push_str("  </body>\n");
    out.push_str("</html>\n");
    Ok(out)
}

fn validate_chapter_xml(chapter: &ChapterDocument) -> Result<(), EditionError> {
    for section in chapter.sections() {
        validate_xml_chars(section.id().as_str(), "section id")?;
        validate_xml_chars(section.title(), "section title")?;
        for block in section.blocks() {
            match block {
                ChapterBlock::Paragraph(paragraph) => {
                    validate_xml_chars(paragraph.id().as_str(), "block id")?;
                    validate_inlines_xml(paragraph.content())?;
                }
                ChapterBlock::ImageTable(table) => {
                    validate_xml_chars(table.id().as_str(), "block id")?;
                    validate_xml_chars(table.caption(), "figure caption")?;
                    for part in table.parts() {
                        validate_xml_chars(part.path().as_str(), "figure path")?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn chapter_has_math(chapter: &ChapterDocument) -> bool {
    chapter.sections().iter().any(|section| {
        section.blocks().iter().any(|block| match block {
            ChapterBlock::Paragraph(paragraph) => paragraph
                .content()
                .iter()
                .any(|inline| matches!(inline, Inline::Math { .. })),
            ChapterBlock::ImageTable(_) => false,
        })
    })
}

struct ChapterHierarchy {
    roots: Vec<usize>,
    children: Vec<Vec<usize>>,
}

fn chapter_hierarchy(chapter: &ChapterDocument) -> Result<ChapterHierarchy, EditionError> {
    let sections = chapter.sections();
    let mut roots = Vec::new();
    let mut children = vec![Vec::new(); sections.len()];
    for (index, section) in sections.iter().enumerate() {
        match section.parent() {
            None => roots.push(index),
            Some(parent) if parent < index => children[parent].push(index),
            Some(_) => {
                return Err(EditionError::InvalidConfig {
                    field: "chapter hierarchy",
                    message: "section parent must precede its child",
                });
            }
        }
    }
    if roots.len() != 1 {
        return Err(EditionError::InvalidConfig {
            field: "chapter hierarchy",
            message: "chapter must have exactly one root section",
        });
    }

    let mut visited = 0usize;
    let mut stack = vec![(roots[0], 1usize)];
    while let Some((index, depth)) = stack.pop() {
        visited += 1;
        if usize::from(sections[index].level()) != depth || depth > 3 {
            return Err(EditionError::InvalidConfig {
                field: "chapter hierarchy",
                message: "section levels must match nesting depth",
            });
        }
        for &child in children[index].iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    if visited != sections.len() {
        return Err(EditionError::InvalidConfig {
            field: "chapter hierarchy",
            message: "every section must belong to the root hierarchy",
        });
    }
    Ok(ChapterHierarchy { roots, children })
}

fn chapter_navigation_xhtml(
    metadata: &EpubMetadata,
    chapter: &ChapterDocument,
) -> Result<String, EditionError> {
    let hierarchy = chapter_hierarchy(chapter)?;
    let language = escape_xml(&metadata.language);
    let title = escape_xml(&metadata.title);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE html>\n");
    writeln!(
        out,
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{language}\" lang=\"{language}\">"
    )
    .unwrap();
    out.push_str("  <head>\n");
    out.push_str("    <meta charset=\"utf-8\"/>\n");
    writeln!(out, "    <title>{title}</title>").unwrap();
    out.push_str("  </head>\n");
    out.push_str("  <body>\n");
    out.push_str("    <nav epub:type=\"toc\" id=\"toc\">\n");
    out.push_str("      <h1>目录</h1>\n");
    out.push_str("      <ol>\n");
    write_chapter_navigation_items(&mut out, chapter, &hierarchy, hierarchy.roots[0], 0)?;
    out.push_str("      </ol>\n");
    out.push_str("    </nav>\n");
    out.push_str("  </body>\n");
    out.push_str("</html>\n");
    Ok(out)
}

fn write_chapter_navigation_items(
    out: &mut String,
    chapter: &ChapterDocument,
    hierarchy: &ChapterHierarchy,
    index: usize,
    depth: usize,
) -> Result<(), EditionError> {
    let section = &chapter.sections()[index];
    let indent = " ".repeat(8 + depth * 4);
    let id = escape_xml(section.id().as_str());
    let title = escape_xml(section.title());
    writeln!(
        out,
        "{indent}<li><a href=\"content.xhtml#{id}\">{title}</a>"
    )
    .unwrap();
    if !hierarchy.children[index].is_empty() {
        writeln!(out, "{indent}  <ol>").unwrap();
        for &child in &hierarchy.children[index] {
            write_chapter_navigation_items(out, chapter, hierarchy, child, depth + 1)?;
        }
        writeln!(out, "{indent}  </ol>").unwrap();
    }
    writeln!(out, "{indent}</li>").unwrap();
    Ok(())
}

fn chapter_stylesheet(theme: &Theme) -> String {
    let mut css = stylesheet(theme);
    writeln!(css, "section section {{ margin-block: 1.75rem; }}").unwrap();
    let body_family = css_font_family(&theme.body_family, "serif");
    let heading_family = css_font_family(&theme.heading_family, "serif");
    for (tag, factor) in [("h1", 1.0_f32), ("h2", 0.82_f32), ("h3", 0.68_f32)] {
        writeln!(
            css,
            "{tag} {{ margin: 0 0 1rem; color: {}; font-family: {heading_family}; font-size: {}pt; line-height: 1.3; }}",
            theme.accent_color.css_hex(),
            number(theme.heading_size_pt * factor)
        )
        .unwrap();
    }
    writeln!(
        css,
        "figure[data-source-kind=\"table\"] {{ margin: 1.5rem 0; }}"
    )
    .unwrap();
    writeln!(
        css,
        "figure[data-source-kind=\"table\"] figcaption {{ margin-top: 0; margin-bottom: 0.4rem; color: {}; font-size: {}pt; font-family: {body_family}; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )
    .unwrap();
    writeln!(
        css,
        "figure[data-source-kind=\"table\"] img {{ display: block; max-width: 100%; height: auto; margin: 0.5rem 0 0; }}"
    )
    .unwrap();
    css
}

fn chapter_content_xhtml(
    chapter: &ChapterDocument,
    metadata: &EpubMetadata,
    theme: &Theme,
    mapped: &[MappedResource<'_>],
) -> Result<String, EditionError> {
    let hierarchy = chapter_hierarchy(chapter)?;
    let language = escape_xml(&metadata.language);
    let title = escape_xml(&metadata.title);
    let mut image_hrefs = HashMap::new();
    for item in mapped {
        image_hrefs.insert(item.resource.path().as_str(), item.href.as_str());
    }
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE html>\n");
    writeln!(
        out,
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"{language}\" lang=\"{language}\">"
    )
    .unwrap();
    out.push_str("  <head>\n");
    out.push_str("    <meta charset=\"utf-8\"/>\n");
    writeln!(out, "    <title>{title}</title>").unwrap();
    out.push_str("    <style>\n");
    out.push_str(&escape_xml(&chapter_stylesheet(theme)));
    out.push_str("    </style>\n");
    out.push_str("  </head>\n");
    out.push_str("  <body>\n");
    out.push_str("    <main>\n");
    write_chapter_section(
        &mut out,
        chapter,
        &hierarchy,
        hierarchy.roots[0],
        0,
        &image_hrefs,
    )?;
    out.push_str("    </main>\n");
    out.push_str("  </body>\n");
    out.push_str("</html>\n");
    Ok(out)
}

fn write_chapter_section(
    out: &mut String,
    chapter: &ChapterDocument,
    hierarchy: &ChapterHierarchy,
    index: usize,
    depth: usize,
    image_hrefs: &HashMap<&str, &str>,
) -> Result<(), EditionError> {
    let section = &chapter.sections()[index];
    let indent = " ".repeat(6 + depth * 2);
    let id = escape_xml(section.id().as_str());
    let heading_id = escape_xml(&format!("_if_chapter_heading_{}", section.id().as_str()));
    let heading = match section.level() {
        1 => "h1",
        2 => "h2",
        3 => "h3",
        _ => {
            return Err(EditionError::InvalidConfig {
                field: "chapter hierarchy",
                message: "section level must be between 1 and 3",
            });
        }
    };
    writeln!(
        out,
        "{indent}<section id=\"{id}\" data-content-id=\"{id}\" aria-labelledby=\"{heading_id}\">"
    )
    .unwrap();
    writeln!(
        out,
        "{indent}  <{heading} id=\"{heading_id}\">{}</{heading}>",
        escape_xml(section.title())
    )
    .unwrap();
    for block in section.blocks() {
        match block {
            ChapterBlock::Paragraph(paragraph) => {
                let block_id = escape_xml(paragraph.id().as_str());
                writeln!(
                    out,
                    "{indent}  <p id=\"{block_id}\" data-content-id=\"{block_id}\">{}</p>",
                    inline_xhtml(paragraph.content())
                )
                .unwrap();
            }
            ChapterBlock::ImageTable(table) => {
                let block_id = escape_xml(table.id().as_str());
                let caption = table.caption();
                let multiple = table.parts().len() > 1;
                writeln!(
                    out,
                    "{indent}  <figure id=\"{block_id}\" data-content-id=\"{block_id}\" data-source-kind=\"table\" data-part-count=\"{}\">",
                    table.parts().len()
                )
                .unwrap();
                writeln!(
                    out,
                    "{indent}    <figcaption>{}</figcaption>",
                    escape_xml(caption)
                )
                .unwrap();
                for (part_index, part) in table.parts().iter().enumerate() {
                    let ordinal = part_index + 1;
                    let href = image_hrefs
                        .get(part.path().as_str())
                        .ok_or_else(|| EditionError::MissingResource(part.path().clone()))?;
                    let alt = if multiple {
                        format!("{caption} 第 {ordinal} 片")
                    } else {
                        caption.to_string()
                    };
                    writeln!(
                        out,
                        "{indent}    <img src=\"{}\" alt=\"{}\" data-source-path=\"{}\"/>",
                        escape_xml(href),
                        escape_xml(&alt),
                        escape_xml(part.path().as_str())
                    )
                    .unwrap();
                }
                writeln!(out, "{indent}  </figure>").unwrap();
            }
        }
    }
    for &child in &hierarchy.children[index] {
        write_chapter_section(out, chapter, hierarchy, child, depth + 1, image_hrefs)?;
    }
    writeln!(out, "{indent}</section>").unwrap();
    Ok(())
}
