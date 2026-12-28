use inkfacet_content::{
    Block, Bookmark, ContentId, EditionError, EditionKind, EpubMetadata, EpubResource, ErrorKind,
    ImagePath, Inline, LayoutMap, LayoutProfile, LocateError, TextRange, Theme, emit_epub,
    emit_html, emit_typst, parse,
};
use std::collections::HashSet;

const CHORD: &str = include_str!("../../../examples/edition/chord-note.md");
const BRIDGE: &str = include_str!("../../../examples/edition/bridge.md");
const MARK_PNG: &[u8] = include_bytes!("../../../examples/edition/mark.png");
const REPEATED: &str = "先求半弦长，再求弦长。";

#[derive(Debug)]
struct ZipEntry {
    name: String,
    data: Vec<u8>,
    method: u16,
    flags: u16,
    time: u16,
    date: u16,
    name_len: u16,
    extra_len: u16,
    comment_len: u16,
    crc: u32,
    local_offset: u32,
    version_needed: u16,
}

impl ZipEntry {
    fn text(&self) -> String {
        String::from_utf8(self.data.clone()).expect("UTF-8 ZIP entry")
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn parse_zip(bytes: &[u8]) -> Vec<ZipEntry> {
    assert!(bytes.len() >= 22);
    let eocd = bytes.len() - 22;
    assert_eq!(read_u32(bytes, eocd), 0x0605_4b50);
    assert_eq!(read_u16(bytes, eocd + 4), 0);
    assert_eq!(read_u16(bytes, eocd + 6), 0);
    let disk_count = read_u16(bytes, eocd + 8);
    let total_count = read_u16(bytes, eocd + 10);
    assert_eq!(disk_count, total_count);
    let central_size = read_u32(bytes, eocd + 12) as usize;
    let central_offset = read_u32(bytes, eocd + 16) as usize;
    assert_eq!(read_u16(bytes, eocd + 20), 0);
    assert_eq!(central_offset + central_size, eocd);

    let mut entries = Vec::with_capacity(usize::from(total_count));
    let mut offset = central_offset;
    for _ in 0..total_count {
        assert_eq!(read_u32(bytes, offset), 0x0201_4b50);
        assert_eq!(read_u16(bytes, offset + 4), 20);
        assert_eq!(read_u16(bytes, offset + 6), 20);
        assert_eq!(read_u16(bytes, offset + 8), 0);
        assert_eq!(read_u16(bytes, offset + 10), 0);
        assert_eq!(read_u16(bytes, offset + 12), 0);
        assert_eq!(read_u16(bytes, offset + 14), 0x0021);
        let crc = read_u32(bytes, offset + 16);
        let compressed = read_u32(bytes, offset + 20) as usize;
        let uncompressed = read_u32(bytes, offset + 24) as usize;
        let name_len = read_u16(bytes, offset + 28);
        let extra_len = read_u16(bytes, offset + 30);
        let comment_len = read_u16(bytes, offset + 32);
        assert_eq!(read_u16(bytes, offset + 34), 0);
        assert_eq!(read_u16(bytes, offset + 36), 0);
        assert_eq!(read_u32(bytes, offset + 38), 0);
        let local_offset = read_u32(bytes, offset + 42);
        assert_eq!(extra_len, 0);
        assert_eq!(comment_len, 0);
        let name_start = offset + 46;
        let name_end = name_start + usize::from(name_len);
        let name = String::from_utf8(bytes[name_start..name_end].to_vec()).unwrap();
        offset = name_end;

        let local = local_offset as usize;
        assert_eq!(read_u32(bytes, local), 0x0403_4b50);
        assert_eq!(read_u16(bytes, local + 4), 20);
        assert_eq!(read_u16(bytes, local + 6), 0);
        assert_eq!(read_u16(bytes, local + 8), 0);
        assert_eq!(read_u16(bytes, local + 10), 0);
        assert_eq!(read_u16(bytes, local + 12), 0x0021);
        assert_eq!(read_u32(bytes, local + 14), crc);
        assert_eq!(read_u32(bytes, local + 18) as usize, compressed);
        assert_eq!(read_u32(bytes, local + 22) as usize, uncompressed);
        assert_eq!(read_u16(bytes, local + 26), name_len);
        assert_eq!(read_u16(bytes, local + 28), 0);
        let local_name = &bytes[local + 30..local + 30 + usize::from(name_len)];
        assert_eq!(local_name, name.as_bytes());
        let data_start = local + 30 + usize::from(name_len);
        let data = bytes[data_start..data_start + compressed].to_vec();
        assert_eq!(compressed, uncompressed);
        assert_eq!(crc, crc32(&data));
        entries.push(ZipEntry {
            name,
            data,
            method: 0,
            flags: 0,
            time: 0,
            date: 0x0021,
            name_len,
            extra_len: 0,
            comment_len: 0,
            crc,
            local_offset,
            version_needed: 20,
        });
    }
    assert_eq!(offset, eocd);
    entries
}

fn entry<'a>(entries: &'a [ZipEntry], name: &str) -> &'a ZipEntry {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("missing ZIP entry {name}"))
}

fn metadata(kind: &str) -> EpubMetadata {
    EpubMetadata {
        identifier: format!("urn:inkfacet:test:{kind}"),
        title: format!("InkFacet 测试 {kind}"),
        language: "zh-CN".to_string(),
        modified: "2026-12-28T00:00:00Z".to_string(),
    }
}

fn png(path: &str, bytes: &[u8]) -> EpubResource {
    EpubResource::png(ImagePath::new(path).unwrap(), bytes.to_vec()).unwrap()
}

fn assert_xml_entities(text: &str) {
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        let after = &rest[index + 1..];
        let Some(end) = after.find(';') else {
            panic!("unterminated XML entity in {text:?}");
        };
        let entity = &after[..end];
        let valid = matches!(entity, "amp" | "lt" | "gt" | "quot" | "apos")
            || (entity.starts_with("#x")
                && entity.len() > 2
                && entity[2..].bytes().all(|byte| byte.is_ascii_hexdigit()))
            || (entity.starts_with('#')
                && entity.len() > 1
                && entity[1..].bytes().all(|byte| byte.is_ascii_digit()));
        assert!(valid, "invalid XML entity &{entity};");
        rest = &after[end + 1..];
    }
}

fn assert_well_formed_xml(xml: &str) {
    assert!(!xml.starts_with('\u{feff}'), "XML must not contain a BOM");
    for character in xml.chars() {
        let code = u32::from(character);
        assert!(
            matches!(code, 0x9 | 0xa | 0xd)
                || (0x20..=0xd7ff).contains(&code)
                || (0xe000..=0xfffd).contains(&code)
                || (0x10000..=0x10ffff).contains(&code),
            "illegal XML character U+{code:04X}"
        );
    }
    let mut stack: Vec<String> = Vec::new();
    let bytes = xml.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            let end = xml[index..]
                .find('<')
                .map(|relative| index + relative)
                .unwrap_or(xml.len());
            assert_xml_entities(&xml[index..end]);
            index = end;
            continue;
        }
        if xml[index..].starts_with("<?") {
            let end = xml[index..]
                .find("?>")
                .expect("unterminated XML declaration")
                + index;
            index = end + 2;
            continue;
        }
        if xml[index..].starts_with("<!--") {
            let end = xml[index..].find("-->").expect("unterminated XML comment") + index;
            index = end + 3;
            continue;
        }
        if xml[index..].starts_with("<!DOCTYPE html>") {
            index += "<!DOCTYPE html>".len();
            continue;
        }
        assert!(
            !xml[index..].starts_with("<!"),
            "unexpected XML declaration or doctype"
        );
        if xml[index..].starts_with("</") {
            let end = xml[index..].find('>').expect("unterminated closing tag") + index;
            let name = &xml[index + 2..end];
            assert!(!name.is_empty() && !name.contains(char::is_whitespace));
            assert_eq!(
                stack.pop().as_deref(),
                Some(name),
                "mismatched closing tag </{name}>"
            );
            index = end + 1;
            continue;
        }
        let mut cursor = index + 1;
        let mut quote = None;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            if let Some(active) = quote {
                if byte == active {
                    quote = None;
                }
            } else if byte == b'"' || byte == b'\'' {
                quote = Some(byte);
            } else if byte == b'>' {
                break;
            }
            cursor += 1;
        }
        assert!(quote.is_none() && cursor < bytes.len(), "unclosed XML tag");
        let content = &xml[index + 1..cursor];
        assert!(!content.contains('<'), "raw '<' inside a tag");
        let trimmed = content.trim_end();
        let self_closing = trimmed.ends_with('/');
        let body = if self_closing {
            trimmed[..trimmed.len() - 1].trim_end()
        } else {
            trimmed
        };
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        let name = &body[..name_end];
        assert!(!name.is_empty(), "empty XML tag name");
        assert!(
            name.bytes()
                .all(|byte| byte.is_ascii_alphanumeric()
                    || matches!(byte, b':' | b'-' | b'_' | b'.')),
            "invalid XML name {name:?}"
        );
        let attrs = &body[name_end..];
        let mut attr_cursor = 0usize;
        let chars: Vec<char> = attrs.chars().collect();
        let mut seen_attrs = HashSet::new();
        while attr_cursor < chars.len() {
            while attr_cursor < chars.len() && chars[attr_cursor].is_whitespace() {
                attr_cursor += 1;
            }
            if attr_cursor == chars.len() {
                break;
            }
            let attr_start = attr_cursor;
            while attr_cursor < chars.len()
                && !chars[attr_cursor].is_whitespace()
                && chars[attr_cursor] != '='
            {
                attr_cursor += 1;
            }
            let attr_name: String = chars[attr_start..attr_cursor].iter().collect();
            assert!(!attr_name.is_empty(), "empty XML attribute name");
            assert!(
                seen_attrs.insert(attr_name.clone()),
                "duplicate attribute {attr_name}"
            );
            while attr_cursor < chars.len() && chars[attr_cursor].is_whitespace() {
                attr_cursor += 1;
            }
            assert_eq!(
                chars.get(attr_cursor),
                Some(&'='),
                "attribute {attr_name} lacks '='"
            );
            attr_cursor += 1;
            while attr_cursor < chars.len() && chars[attr_cursor].is_whitespace() {
                attr_cursor += 1;
            }
            let quote_char = *chars.get(attr_cursor).expect("attribute lacks a quote");
            assert!(
                quote_char == '"' || quote_char == '\'',
                "attribute {attr_name} must be quoted"
            );
            attr_cursor += 1;
            let value_start = attr_cursor;
            while attr_cursor < chars.len() && chars[attr_cursor] != quote_char {
                attr_cursor += 1;
            }
            assert!(
                attr_cursor < chars.len(),
                "unterminated attribute {attr_name}"
            );
            let value: String = chars[value_start..attr_cursor].iter().collect();
            assert_xml_entities(&value);
            attr_cursor += 1;
        }
        if !self_closing {
            stack.push(name.to_string());
        }
        index = cursor + 1;
    }
    assert!(stack.is_empty(), "unclosed XML tags {stack:?}");
}

fn assert_common_package(entries: &[ZipEntry], expected_entries: &[&str]) {
    let names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, expected_entries);
    for entry in entries {
        assert_eq!(entry.method, 0, "{}", entry.name);
        assert_eq!(entry.flags, 0, "{}", entry.name);
        assert_eq!(entry.time, 0, "{}", entry.name);
        assert_eq!(entry.date, 0x0021, "{}", entry.name);
        assert_eq!(entry.version_needed, 20, "{}", entry.name);
        assert_eq!(entry.extra_len, 0, "{}", entry.name);
        assert_eq!(entry.comment_len, 0, "{}", entry.name);
        assert_eq!(entry.name_len as usize, entry.name.len());
    }
    let mimetype = entry(entries, "mimetype");
    assert_eq!(mimetype.local_offset, 0);
    assert_eq!(mimetype.name, "mimetype");
    assert_eq!(mimetype.data, b"application/epub+zip");
    assert_eq!(mimetype.crc, 0x2cab_616f);
    let container = entry(entries, "META-INF/container.xml").text();
    assert_well_formed_xml(&container);
    assert!(container.contains(
        "<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">"
    ));
    assert!(
        container.contains(
            "full-path=\"EPUB/package.opf\" media-type=\"application/oebps-package+xml\""
        )
    );
    let opf = entry(entries, "EPUB/package.opf").text();
    assert_well_formed_xml(&opf);
    assert!(opf.contains("<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"pub-id\">"));
    assert!(opf.contains("<dc:identifier id=\"pub-id\">"));
    assert!(opf.contains("<dc:title>"));
    assert!(opf.contains("<dc:language>"));
    assert!(opf.contains("<meta property=\"dcterms:modified\">"));
    assert!(opf.contains("<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>"));
    assert!(opf.contains("<spine>"));
    let nav = entry(entries, "EPUB/nav.xhtml").text();
    assert_well_formed_xml(&nav);
    assert!(nav.contains("xmlns:epub=\"http://www.idpf.org/2007/ops\""));
    assert!(nav.contains("<nav epub:type=\"toc\" id=\"toc\">"));
    let content = entry(entries, "EPUB/content.xhtml").text();
    assert_well_formed_xml(&content);
    assert!(content.contains(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"zh-CN\" lang=\"zh-CN\">"
    ));
    assert!(content.contains("<meta charset=\"utf-8\"/>"));
    assert_eq!(content.matches("</main>").count(), 1);
}

#[test]
fn chord_epub_is_deterministic_with_conforming_zip_and_metadata() {
    let document = parse(CHORD).unwrap();
    let meta = metadata("chord");
    let resources = [png("mark.png", MARK_PNG)];
    let first = emit_epub(&document, &meta, &Theme::default(), &resources).unwrap();
    let second = emit_epub(&document, &meta, &Theme::default(), &resources).unwrap();
    assert_eq!(first.bytes, second.bytes);
    assert_eq!(first.layout, second.layout);
    assert_eq!(first.layout.edition, EditionKind::Epub3);
    assert_eq!(first.layout.profile, LayoutProfile::Epub);
    assert_eq!(first.layout.nodes.len(), 17);
    for node in &first.layout.nodes {
        assert_eq!(node.anchor, format!("EPUB/content.xhtml#{}", node.id));
    }
    assert_eq!(
        first.layout.node("p-close").unwrap().anchor,
        "EPUB/content.xhtml#p-close"
    );
    assert_eq!(
        first.layout.node("fig-mark").unwrap().anchor,
        "EPUB/content.xhtml#fig-mark"
    );

    let entries = parse_zip(&first.bytes);
    assert_common_package(
        &entries,
        &[
            "mimetype",
            "META-INF/container.xml",
            "EPUB/package.opf",
            "EPUB/nav.xhtml",
            "EPUB/content.xhtml",
            "EPUB/images/mark.png",
        ],
    );
    let opf = entry(&entries, "EPUB/package.opf").text();
    assert!(opf.contains("<dc:identifier id=\"pub-id\">urn:inkfacet:test:chord</dc:identifier>"));
    assert!(opf.contains("<dc:title>InkFacet 测试 chord</dc:title>"));
    assert!(opf.contains("<dc:language>zh-CN</dc:language>"));
    assert!(opf.contains("<meta property=\"dcterms:modified\">2026-12-28T00:00:00Z</meta>"));
    assert!(opf.contains("<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\" properties=\"mathml\"/>"));
    assert!(opf.contains("<item id=\"img-1\" href=\"images/mark.png\" media-type=\"image/png\"/>"));
    assert!(opf.contains("<itemref idref=\"content\"/>"));

    let nav = entry(&entries, "EPUB/nav.xhtml").text();
    assert!(nav.contains("<a href=\"content.xhtml#sec-chord\">第一节 弦的中点</a>"));
    assert!(nav.contains("<a href=\"content.xhtml#sec-formula\">第二节 求弦长</a>"));

    let content = entry(&entries, "EPUB/content.xhtml").text();
    assert!(content.contains("<section id=\"sec-formula\" data-content-id=\"sec-formula\" aria-labelledby=\"_if_heading_sec-formula\">"));
    assert!(content.contains("<h2 id=\"_if_heading_sec-formula\">第二节 求弦长</h2>"));
    assert!(
        content
            .contains("<p id=\"p-close\" data-content-id=\"p-close\">先求半弦长，再求弦长。</p>")
    );
    assert!(content.contains("<a href=\"#sec-formula\">第二节</a>"));
    assert!(content.contains("<details id=\"note-measure\" class=\"note\" data-content-id=\"note-measure\"><summary>注释</summary><p>量弦心距时，尺要与弦垂直。</p></details>"));
    assert!(content.contains("<figure id=\"fig-mark\" data-content-id=\"fig-mark\"><img src=\"images/mark.png\" alt=\"弦中点 M 的标记\"/><figcaption>弦中点 M 的标记</figcaption></figure>"));
    assert!(content.contains("<figure id=\"eq-chord\" class=\"formula\" tabindex=\"0\" data-content-id=\"eq-chord\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\" aria-label=\"用 r 的平方减去 d 的平方，开平方后加倍，就得到弦长 L。\">"));
    assert!(content.contains(
        "<span class=\"formula-alt\">用 r 的平方减去 d 的平方，开平方后加倍，就得到弦长 L。</span>"
    ));
    assert_eq!(entry(&entries, "EPUB/images/mark.png").data, MARK_PNG);

    let mut changed = meta.clone();
    changed.title = "另一个标题".to_string();
    let changed_bytes = emit_epub(&document, &changed, &Theme::default(), &resources)
        .unwrap()
        .bytes;
    assert_ne!(first.bytes, changed_bytes);
}

#[test]
fn bridge_epub_preserves_all_ids_navigation_math_and_counts() {
    let document = parse(BRIDGE).unwrap();
    assert_eq!(document.sections.len(), 6);
    let mut paragraph_count = 0;
    let mut formula_count = 0;
    let mut inline_math_count = 0;
    let mut ids = Vec::new();
    for section in &document.sections {
        ids.push(section.id.as_str().to_string());
        for block in &section.blocks {
            ids.push(block.id().as_str().to_string());
            match block {
                Block::Paragraph(paragraph) => {
                    paragraph_count += 1;
                    inline_math_count += paragraph
                        .content
                        .iter()
                        .filter(|inline| matches!(inline, Inline::Math { .. }))
                        .count();
                }
                Block::Note(note) => {
                    inline_math_count += note
                        .content
                        .iter()
                        .filter(|inline| matches!(inline, Inline::Math { .. }))
                        .count();
                }
                Block::Figure(_) => panic!("bridge fixture must remain image-free"),
                Block::Formula(_) => formula_count += 1,
            }
        }
    }
    assert_eq!(paragraph_count, 24);
    assert_eq!(formula_count, 5);
    assert_eq!(inline_math_count, 18);
    assert_eq!(ids.len(), 35);

    let meta = metadata("bridge");
    let first = emit_epub(&document, &meta, &Theme::default(), &[]).unwrap();
    let second = emit_epub(&document, &meta, &Theme::default(), &[]).unwrap();
    assert_eq!(first.bytes, second.bytes);
    assert_eq!(first.layout.nodes.len(), 35);
    let entries = parse_zip(&first.bytes);
    assert_common_package(
        &entries,
        &[
            "mimetype",
            "META-INF/container.xml",
            "EPUB/package.opf",
            "EPUB/nav.xhtml",
            "EPUB/content.xhtml",
        ],
    );
    let opf = entry(&entries, "EPUB/package.opf").text();
    assert!(opf.contains("<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\" properties=\"mathml\"/>"));
    assert!(!opf.contains("img-"));
    let nav = entry(&entries, "EPUB/nav.xhtml").text();
    let content = entry(&entries, "EPUB/content.xhtml").text();
    assert_eq!(content.matches("<math ").count(), 23);
    assert_eq!(content.matches("display=\"inline\"").count(), 18);
    assert_eq!(content.matches("display=\"block\"").count(), 5);
    assert!(!content.contains("<img "));
    assert!(!content.contains("<details "));
    for section in &document.sections {
        assert!(nav.contains(&format!(
            "<a href=\"content.xhtml#{}\">{}</a>",
            section.id.as_str(),
            section.title
        )));
    }
    for id in &ids {
        let id_attr = format!("id=\"{id}\"");
        assert!(content.contains(&id_attr), "missing content id {id}");
        if id.starts_with("sec-") {
            assert!(content.contains(&format!("data-content-id=\"{id}\"")));
        }
    }
    assert_eq!(content.matches("aria-label=").count(), 23);
    assert!(content.contains("<span class=\"formula-alt\">"));
    for node in &first.layout.nodes {
        if node.kind == inkfacet_content::NodeKind::Section {
            assert_eq!(node.anchor, format!("EPUB/content.xhtml#{}", node.id));
        }
    }
}

#[test]
fn inline_math_alone_requires_mathml_manifest_property() {
    let with_inline = parse("## 式子 {#sec-inline}\n\n把弦长记成 $L$。 {#p-inline}\n").unwrap();
    let entries = parse_zip(
        &emit_epub(&with_inline, &metadata("inline"), &Theme::default(), &[])
            .unwrap()
            .bytes,
    );
    let opf = entry(&entries, "EPUB/package.opf").text();
    assert!(opf.contains("<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\" properties=\"mathml\"/>"));
    let content = entry(&entries, "EPUB/content.xhtml").text();
    assert!(
        content.contains("<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\"")
    );
    assert_eq!(content.matches("<math ").count(), 1);

    let plain = parse("## 纯文本 {#sec-plain}\n\n只有文字。 {#p-plain}\n").unwrap();
    let entries = parse_zip(
        &emit_epub(&plain, &metadata("plain"), &Theme::default(), &[])
            .unwrap()
            .bytes,
    );
    let opf = entry(&entries, "EPUB/package.opf").text();
    assert!(opf.contains(
        "<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\"/>"
    ));
    assert!(!opf.contains("properties=\"mathml\""));
    let content = entry(&entries, "EPUB/content.xhtml").text();
    assert!(!content.contains("<math "));
}

#[test]
fn epub_rejects_invalid_metadata_documents_and_xml_characters() {
    let document = parse("## 标题 {#sec}\n\n文字。 {#p}\n").unwrap();
    let base = metadata("validation");
    let emit = |meta: &EpubMetadata, doc: &inkfacet_content::Document| {
        emit_epub(doc, meta, &Theme::default(), &[])
    };

    for (field, value) in [
        ("identifier", String::new()),
        ("identifier", " leading space".to_string()),
        ("title", "   ".to_string()),
        ("language", "zh_CN".to_string()),
        ("language", "x".to_string()),
        ("language", "zh--CN".to_string()),
        ("modified", "2026-12-28T00:00:00+00:00".to_string()),
        ("modified", "2026-02-29T00:00:00Z".to_string()),
        ("modified", "2024-02-29T24:00:00Z".to_string()),
        ("modified", "2024-02-29T00:60:00Z".to_string()),
        ("modified", "2024-02-29T00:00:60Z".to_string()),
        ("modified", "0000-01-01T00:00:00Z".to_string()),
    ] {
        let mut meta = base.clone();
        match field {
            "identifier" => meta.identifier = value.clone(),
            "title" => meta.title = value.clone(),
            "language" => meta.language = value.clone(),
            "modified" => meta.modified = value.clone(),
            _ => unreachable!(),
        }
        assert!(
            matches!(
                emit(&meta, &document),
                Err(EditionError::InvalidMetadata { field: actual, .. }) if actual == field
            ),
            "{field} should reject {value:?}"
        );
    }
    let mut invalid_xml = base.clone();
    invalid_xml.title = "bad\u{1}title".to_string();
    assert!(matches!(
        emit(&invalid_xml, &document),
        Err(EditionError::InvalidXml { field: "title" })
    ));

    let mut bad_title = document.clone();
    bad_title.sections[0].title = "bad\u{1}title".to_string();
    assert!(matches!(
        emit(&base, &bad_title),
        Err(EditionError::InvalidXml {
            field: "section title"
        })
    ));

    let mut duplicate = document.clone();
    let first_section = duplicate.sections[0].clone();
    duplicate.sections.push(first_section);
    assert!(matches!(
        emit(&base, &duplicate),
        Err(EditionError::InvalidDocument(error))
            if matches!(error.kind, ErrorKind::DuplicateId { .. })
    ));

    let mut dangling = parse("## 标题 {#sec}\n\n[链接](#sec) 文字。 {#p}\n").unwrap();
    if let Block::Paragraph(paragraph) = &mut dangling.sections[0].blocks[0] {
        for inline in &mut paragraph.content {
            if let Inline::Reference { target, .. } = inline {
                *target = ContentId::new("missing").unwrap();
            }
        }
    } else {
        panic!("expected paragraph");
    }
    assert!(matches!(
        emit(&base, &dangling),
        Err(EditionError::InvalidDocument(error))
            if matches!(error.kind, ErrorKind::DanglingReference { .. })
    ));

    let mut bad_text = parse("## 标题 {#sec}\n\n文字。 {#p}\n").unwrap();
    if let Block::Paragraph(paragraph) = &mut bad_text.sections[0].blocks[0]
        && let Some(Inline::Text { text, .. }) = paragraph.content.first_mut()
    {
        text.push('\u{1}');
    }
    assert!(matches!(
        emit(&base, &bad_text),
        Err(EditionError::InvalidXml {
            field: "paragraph text"
        })
    ));

    let mut leap = base.clone();
    leap.modified = "2024-02-29T23:59:59Z".to_string();
    leap.language = "en".to_string();
    assert!(emit(&leap, &document).is_ok());
}

#[test]
fn epub_escapes_hostile_author_text_and_preserves_ids_and_links() {
    let source = r###"## <标签> & "引号" {#sec-safe}

正文 <b>& "引号" 与 [链接 &](#sec-safe) 和 $x_1$。结尾 </main>。 {#p-safe}

:::note {#note-safe}
注释 <script> & "引号"。
:::

![<img> & "图"](mark.png) {#fig-safe}

$$ a^2 + b^2 = c^2 $$ {#eq-safe alt="<b>可读</b> & 说明"}
"###;
    let document = parse(source).unwrap();
    let resources = [png("mark.png", MARK_PNG)];
    let edition = emit_epub(
        &document,
        &metadata("hostile"),
        &Theme::default(),
        &resources,
    )
    .unwrap();
    let entries = parse_zip(&edition.bytes);
    assert_common_package(
        &entries,
        &[
            "mimetype",
            "META-INF/container.xml",
            "EPUB/package.opf",
            "EPUB/nav.xhtml",
            "EPUB/content.xhtml",
            "EPUB/images/mark.png",
        ],
    );
    let opf = entry(&entries, "EPUB/package.opf").text();
    let nav = entry(&entries, "EPUB/nav.xhtml").text();
    let content = entry(&entries, "EPUB/content.xhtml").text();
    for xml in [&opf, &nav, &content] {
        assert!(!xml.contains("<script>"));
        assert!(!xml.contains("<标签>"));
        assert!(!xml.contains("<b>"));
        assert!(!xml.contains("<img>"));
    }
    assert!(opf.contains("<dc:title>InkFacet 测试 hostile</dc:title>"));
    assert!(nav.contains("&lt;标签&gt; &amp; &quot;引号&quot;"));
    assert!(
        content
            .contains("<h2 id=\"_if_heading_sec-safe\">&lt;标签&gt; &amp; &quot;引号&quot;</h2>")
    );
    assert!(
        content.contains(
            "正文 &lt;b&gt;&amp; &quot;引号&quot; 与 <a href=\"#sec-safe\">链接 &amp;</a>"
        )
    );
    assert!(content.contains("结尾 &lt;/main&gt;。"));
    assert!(content.contains("<details id=\"note-safe\" class=\"note\" data-content-id=\"note-safe\"><summary>注释</summary><p>注释 &lt;script&gt; &amp; &quot;引号&quot;。</p></details>"));
    assert!(
        content.contains("<img src=\"images/mark.png\" alt=\"&lt;img&gt; &amp; &quot;图&quot;\"/>")
    );
    assert!(content.contains("aria-label=\"&lt;b&gt;可读&lt;/b&gt; &amp; 说明\""));
    assert!(content.contains("id=\"p-safe\""));
    assert!(content.contains("id=\"fig-safe\""));
    assert!(content.contains("id=\"eq-safe\""));
    assert_eq!(content.matches("</main>").count(), 1);
}

#[test]
fn epub_rejects_missing_extra_duplicate_conflicting_and_malformed_resources() {
    let mark = ImagePath::new("mark.png").unwrap();
    let with_figure = parse("## 图 {#sec}\n\n![图](mark.png) {#fig}\n").unwrap();
    let without_figure = parse("## 文字 {#sec}\n\n正文。 {#p}\n").unwrap();
    let meta = metadata("resources");

    assert_eq!(
        emit_epub(&with_figure, &meta, &Theme::default(), &[]),
        Err(EditionError::MissingResource(mark.clone()))
    );
    let good = EpubResource::png(mark.clone(), MARK_PNG.to_vec()).unwrap();
    assert_eq!(good.path(), &mark);
    assert_eq!(good.media_type(), "image/png");
    assert_eq!(good.bytes(), MARK_PNG);
    assert_eq!(
        emit_epub(
            &without_figure,
            &meta,
            &Theme::default(),
            std::slice::from_ref(&good)
        ),
        Err(EditionError::UnexpectedResource(mark.clone()))
    );
    assert_eq!(
        emit_epub(
            &with_figure,
            &meta,
            &Theme::default(),
            &[good.clone(), good.clone()]
        ),
        Err(EditionError::DuplicateResource(mark.clone()))
    );

    let extra_path = ImagePath::new("extra.png").unwrap();
    let extra = EpubResource::png(extra_path.clone(), MARK_PNG.to_vec()).unwrap();
    assert_eq!(
        emit_epub(
            &with_figure,
            &meta,
            &Theme::default(),
            &[good.clone(), extra]
        ),
        Err(EditionError::UnexpectedResource(extra_path))
    );

    assert!(matches!(
        EpubResource::png(mark.clone(), Vec::new()),
        Err(EditionError::InvalidResource { .. })
    ));
    assert!(matches!(
        EpubResource::new(mark.clone(), "image/jpeg", MARK_PNG.to_vec()),
        Err(EditionError::InvalidResource { .. })
    ));
    assert!(matches!(
        EpubResource::new(mark.clone(), "image/png", b"GIF89a".to_vec()),
        Err(EditionError::InvalidResource { .. })
    ));
    assert!(matches!(
        EpubResource::new(
            mark.clone(),
            "image/png",
            vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10],
        ),
        Err(EditionError::InvalidResource { .. })
    ));
    let mut corrupt = MARK_PNG.to_vec();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    assert!(matches!(
        EpubResource::png(mark.clone(), corrupt),
        Err(EditionError::InvalidResource { .. })
    ));
    let truncated = MARK_PNG[..MARK_PNG.len() - 5].to_vec();
    assert!(matches!(
        EpubResource::png(mark.clone(), truncated),
        Err(EditionError::InvalidResource { .. })
    ));

    let conflicting =
        parse("## 图 {#sec}\n\n![大写](A.png) {#fig-a}\n\n![小写](a.png) {#fig-b}\n").unwrap();
    let upper = EpubResource::png(ImagePath::new("A.png").unwrap(), MARK_PNG.to_vec()).unwrap();
    let lower = EpubResource::png(ImagePath::new("a.png").unwrap(), MARK_PNG.to_vec()).unwrap();
    assert!(matches!(
        emit_epub(&conflicting, &meta, &Theme::default(), &[upper, lower]),
        Err(EditionError::InvalidResource { .. })
    ));

    for unsafe_path in [
        "../mark.png",
        "/tmp/mark.png",
        "images/../mark.png",
        "a//b.png",
    ] {
        assert!(ImagePath::new(unsafe_path).is_err(), "{unsafe_path}");
    }
    assert!(matches!(
        parse("## 图 {#sec}\n\n![图](../mark.png) {#fig}\n"),
        Err(error) if matches!(error.kind, ErrorKind::UnsafeImagePath { .. })
    ));

    let repeated =
        parse("## 图 {#sec}\n\n![第一张](mark.png) {#fig-a}\n\n![第二张](mark.png) {#fig-b}\n")
            .unwrap();
    let edition = emit_epub(
        &repeated,
        &meta,
        &Theme::default(),
        std::slice::from_ref(&good),
    )
    .unwrap();
    let entries = parse_zip(&edition.bytes);
    assert_eq!(
        entry(&entries, "EPUB/content.xhtml")
            .text()
            .matches("src=\"images/mark.png\"")
            .count(),
        2
    );
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.name == "EPUB/images/mark.png")
            .count(),
        1
    );
}

#[test]
fn bookmarks_resolve_across_print_web_and_epub_with_insertion_and_ambiguity() {
    let document = parse(CHORD).unwrap();
    let text = document.logical_text("p-close").unwrap().text;
    assert_eq!(text, REPEATED);
    let range = TextRange::new(0, "先求半弦长".len());
    let range_bookmark = Bookmark::from_range(&document, "p-close", range).unwrap();
    let document_bookmark = Bookmark::from_document(&document, "p-close", REPEATED).unwrap();
    assert_eq!(range_bookmark.quote, "先求半弦长");
    assert_eq!(document_bookmark.quote, REPEATED);

    let theme = Theme::default();
    let large = theme.scaled(1.5).unwrap();
    let resources = [png("mark.png", MARK_PNG)];
    let print_one = emit_typst(&document, &theme, &LayoutProfile::print_one_column()).unwrap();
    let print_two = emit_typst(&document, &theme, &LayoutProfile::print_two_columns()).unwrap();
    let web_100 = emit_html(&document, &theme, &LayoutProfile::web(720)).unwrap();
    let web_150 = emit_html(&document, &large, &LayoutProfile::web(720)).unwrap();
    let epub = emit_epub(&document, &metadata("bookmarks"), &theme, &resources).unwrap();
    let layouts = [
        (&print_one.layout, "p-close"),
        (&print_two.layout, "p-close"),
        (&web_100.layout, "p-close"),
        (&web_150.layout, "p-close"),
        (&epub.layout, "EPUB/content.xhtml#p-close"),
    ];
    for bookmark in [&range_bookmark, &document_bookmark] {
        for (layout, expected_anchor) in &layouts {
            let located = bookmark.resolve(layout).unwrap();
            assert_eq!(located.node_id.as_str(), "p-close");
            assert_eq!(located.anchor, *expected_anchor);
            assert_eq!(located.range, bookmark.range);
            assert_eq!(
                layout
                    .node("p-close")
                    .unwrap()
                    .text
                    .get(located.range.start..located.range.end),
                Some(bookmark.quote.as_str())
            );
        }
    }
    assert_eq!(print_one.layout.edition, EditionKind::PrintTypst);
    assert_eq!(web_100.layout.edition, EditionKind::SemanticHtml);
    assert_eq!(epub.layout.edition, EditionKind::Epub3);

    let header = "## 第一节 弦的中点 {#sec-chord}\n\n";
    let inserted_source = CHORD.replacen(
        header,
        &format!("{header}开头插入的新段落，用来改变后续元素的位置。 {{#p-inserted}}\n\n"),
        1,
    );
    let inserted = parse(&inserted_source).unwrap();
    let old_span = epub.layout.node("p-close").unwrap().source_span;
    let inserted_epub = emit_epub(&inserted, &metadata("bookmarks"), &theme, &resources).unwrap();
    let inserted_web = emit_html(&inserted, &large, &LayoutProfile::web(720)).unwrap();
    let inserted_print =
        emit_typst(&inserted, &theme, &LayoutProfile::print_two_columns()).unwrap();
    for (layout, anchor) in [
        (&inserted_epub.layout, "EPUB/content.xhtml#p-close"),
        (&inserted_web.layout, "p-close"),
        (&inserted_print.layout, "p-close"),
    ] {
        let located = range_bookmark.resolve(layout).unwrap();
        assert_eq!(located.node_id.as_str(), "p-close");
        assert_eq!(located.anchor, anchor);
        assert_eq!(located.text_slice_for_test(layout), Some("先求半弦长"));
        let new_span = layout.node("p-close").unwrap().source_span;
        assert_ne!(old_span, new_span);
        assert_eq!(located.source_span, new_span);
        let ids: Vec<_> = layout.nodes.iter().map(|node| node.id.as_str()).collect();
        assert!(
            ids.iter().position(|id| *id == "p-inserted").unwrap()
                < ids.iter().position(|id| *id == "p-close").unwrap()
        );
    }

    let ambiguous = parse(&format!(
        "## 标题 {{#sec}}\n\n{REPEATED} {{#dup-a}}\n\n{REPEATED} {{#dup-b}}\n"
    ))
    .unwrap();
    let ambiguous_print =
        emit_typst(&ambiguous, &theme, &LayoutProfile::print_one_column()).unwrap();
    let ambiguous_web = emit_html(&ambiguous, &theme, &LayoutProfile::web(720)).unwrap();
    let ambiguous_epub = emit_epub(&ambiguous, &metadata("ambiguous"), &theme, &[]).unwrap();
    for layout in [
        &ambiguous_print.layout,
        &ambiguous_web.layout,
        &ambiguous_epub.layout,
    ] {
        let error = document_bookmark.resolve(layout).unwrap_err();
        let LocateError::Ambiguous { candidates } = error else {
            panic!("expected Ambiguous, got {error}");
        };
        let ids: Vec<_> = candidates.iter().map(|id| id.as_str()).collect();
        assert_eq!(ids, ["dup-a", "dup-b"]);
    }
}

// Small local helper to inspect a resolved range without depending on test-only
// traits from the other integration test crate.
trait LocatedSlice {
    fn text_slice_for_test<'a>(&self, map: &'a LayoutMap) -> Option<&'a str>;
}

impl LocatedSlice for inkfacet_content::Located {
    fn text_slice_for_test<'a>(&self, map: &'a LayoutMap) -> Option<&'a str> {
        let node = map.node(self.node_id.as_str())?;
        node.text.get(self.range.start..self.range.end)
    }
}

#[test]
fn jpeg_resource_invokes_the_host_policy_on_the_original_snapshot() {
    use inkfacet_import_typst::jpeg_dimensions;
    // Original cjpeg grayscale split-field fixture. content itself has no codec dependency.
    let hex = "ffd8ffe000104a46494600010100000100010000ffdb0043000201010101010201010102020202020403020202020504040304060506060605060606070908060709070606080b08090a0a0a0a0a06080b0c0b0a0c090a0a0affc0000b08000c001801011100ffc4001500010100000000000000000000000000000708ffc40018100100030100000000000000000000000000084584c3ffda0008010100003f0094c6722a9f47219a9819c8aa7d1c866fffd9";
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let path = ImagePath::new("plate.JPEG").unwrap();
    assert!(EpubResource::png(path.clone(), MARK_PNG.to_vec()).is_err());
    let image = EpubResource::jpeg(path.clone(), bytes.clone(), jpeg_dimensions).unwrap();
    assert_eq!(image.media_type(), "image/jpeg");
    assert_eq!(image.bytes(), bytes);
    assert!(
        EpubResource::jpeg(
            ImagePath::new("plate.png").unwrap(),
            bytes.clone(),
            jpeg_dimensions
        )
        .is_err()
    );
    let mut icc = bytes.clone();
    icc.splice(
        2..2,
        [
            255, 226, 0, 16, b'I', b'C', b'C', b'_', b'P', b'R', b'O', b'F', b'I', b'L', b'E', 0,
            1, 1,
        ],
    );
    assert!(EpubResource::jpeg(path, icc, jpeg_dimensions).is_err());
    let doc = parse("## Title {#title}\n\n![Photo](plate.JPEG) {#photo}\n").unwrap();
    let epub = emit_epub(&doc, &metadata("jpeg"), &Theme::default(), &[image]).unwrap();
    assert!(epub.bytes.windows(bytes.len()).any(|b| b == bytes));
    assert!(epub.bytes.windows(10).any(|b| b == b"image/jpeg"));
}
