use crate::{
    args::{EditionJob, EditionSettings, EpubOptions},
    output,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use inkfacet_content::{
    Block, Document, EmbeddedImage, EmbeddedPng, EpubResource, ImagePath, LayoutProfile, Theme,
    emit_epub, emit_html_with_images, emit_typst, parse,
};
use inkfacet_render_cpu::{Limits, PreparedPage, Raster};
use inkfacet_scene::{PageScene, Request};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const ENTRY: &str = "edition.typ";
const WEB_VIEWPORT_PX: u32 = 720;
const MAX_HTML_BYTES: usize = 128 << 20;

struct Staging {
    root: PathBuf,
}

impl Staging {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir();
        for _ in 0..128 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("inkfacet-edition-{}-{id}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => return Ok(Self { root }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("temporary build directory: {e}")),
            }
        }
        Err("could not create a temporary build directory".into())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.root)
            && e.kind() != io::ErrorKind::NotFound
        {
            eprintln!("warning: cannot remove {}: {e}", self.root.display());
        }
    }
}

fn read_snapshot(reader: impl Read, length: u64) -> io::Result<Vec<u8>> {
    let limit = length
        .checked_add(1)
        .ok_or_else(|| io::Error::other("file length overflow"))?;
    let mut bytes = Vec::new();
    reader.take(limit).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(io::Error::other("file length changed while reading"));
    }
    Ok(bytes)
}

fn read_limited(path: &Path, display: &str, remaining: &mut u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{display}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{display}: not a regular file"));
    }
    let length = meta.len();
    if length > *remaining {
        return Err(format!(
            "{display}: {length} bytes exceed --max-input-bytes ({} remaining)",
            *remaining
        ));
    }
    let file = fs::File::open(path).map_err(|e| format!("{display}: {e}"))?;
    let opened = file.metadata().map_err(|e| format!("{display}: {e}"))?;
    if !opened.is_file() || opened.len() != length {
        return Err(format!("{display}: file changed before reading"));
    }
    let bytes = read_snapshot(file, length).map_err(|e| format!("{display}: {e}"))?;
    *remaining -= length;
    Ok(bytes)
}

fn controlled_components(relative: &str) -> Result<Vec<&std::ffi::OsStr>, String> {
    let path = Path::new(relative);
    let components: Vec<_> = path.components().collect();
    if relative.is_empty()
        || path.is_absolute()
        || relative.contains('\\')
        || components.is_empty()
        || components
            .iter()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("figure image {relative:?} escapes source root"));
    }
    Ok(components
        .into_iter()
        .map(|component| match component {
            Component::Normal(part) => part,
            _ => unreachable!(),
        })
        .collect())
}

// Reject unsupported chunks even when a decoder would ignore malformed
// ancillary data. Step over chunk bodies so payload bytes cannot match tags.
fn check_chunks(bytes: &[u8]) -> Result<(), &'static str> {
    let mut rest = bytes
        .strip_prefix(b"\x89PNG\r\n\x1a\n")
        .ok_or("invalid PNG signature")?;
    while let Some((header, tail)) = rest.split_first_chunk::<8>() {
        let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        rest = tail
            .get(size.checked_add(4).ok_or("PNG chunk overflow")?..)
            .ok_or("truncated PNG chunk")?;
        match &header[4..] {
            b"acTL" | b"fcTL" | b"fdAT" => return Err("unsupported animated PNG"),
            b"iCCP" => return Err("unsupported PNG color profile"),
            b"IEND" if size == 0 && rest.is_empty() => return Ok(()),
            b"IEND" => return Err("invalid PNG end or trailing data"),
            _ => {}
        }
    }
    Err("missing PNG end")
}

fn validate_png(bytes: &[u8], remaining: &mut usize) -> Result<(), String> {
    check_chunks(bytes)?;
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    let mut decoder = png::Decoder::new_with_options(io::Cursor::new(bytes), options);
    decoder.set_transformations(png::Transformations::EXPAND);
    let invalid = |e| format!("invalid PNG: {e}");
    let header = decoder.read_header_info().map_err(invalid)?;
    let charge = (header.width as usize)
        .checked_mul(header.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("PNG resource bytes overflow")?;
    *remaining = remaining
        .checked_sub(charge)
        .ok_or("PNG resource bytes exceed --max-resource-bytes")?;
    let mut reader = decoder.read_info().map_err(invalid)?;
    while reader.next_row().map_err(invalid)?.is_some() {}
    reader.finish().map_err(invalid)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Media {
    Png,
    Jpeg,
}
impl Media {
    fn from_path(path: &str) -> Result<Self, String> {
        let suffix = path.rsplit('.').next().unwrap_or_default();
        if suffix.eq_ignore_ascii_case("png") {
            Ok(Self::Png)
        } else if suffix.eq_ignore_ascii_case("jpg") || suffix.eq_ignore_ascii_case("jpeg") {
            Ok(Self::Jpeg)
        } else {
            Err(format!(
                "figure image {path:?}: expected a .png, .jpg or .jpeg file"
            ))
        }
    }
}
fn validate_jpeg(bytes: &[u8], remaining: &mut usize) -> Result<(), String> {
    let (w, h) = inkfacet_import_typst::jpeg_dimensions(bytes)?;
    let charge = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("JPEG resource bytes overflow")?;
    *remaining = remaining
        .checked_sub(charge)
        .ok_or("JPEG resource bytes exceed --max-resource-bytes")?;
    // Decode even an asset not on the chosen physical page. No pixels from
    // this validation pass are cached; Typst owns orientation and paper pixels.
    let options = zune_core::options::DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(w as usize)
        .set_max_height(h as usize);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
        zune_core::bytestream::ZCursor::new(bytes),
        options,
    );
    decoder.decode().map_err(|e| format!("invalid JPEG: {e}"))?;
    Ok(())
}

fn charge_payload(length: usize, remaining: &mut usize) -> Result<(), String> {
    *remaining = base64::encoded_len(length, true)
        .and_then(|size| remaining.checked_sub(size))
        .ok_or_else(|| format!("embedded images exceed HTML limit of {MAX_HTML_BYTES} bytes"))?;
    Ok(())
}

fn collect_assets(
    document: &Document,
    root: &Path,
    remaining: &mut u64,
    mut resource_bytes: usize,
) -> Result<HashMap<ImagePath, Vec<u8>>, String> {
    let canonical_root =
        fs::canonicalize(root).map_err(|e| format!("input directory {}: {e}", root.display()))?;
    let mut assets: HashMap<ImagePath, Vec<u8>> = HashMap::new();
    let mut html_bytes = MAX_HTML_BYTES;
    for section in &document.sections {
        for block in &section.blocks {
            let Block::Figure(figure) = block else {
                continue;
            };
            let relative = figure.path.as_str();
            if let Some(bytes) = assets.get(&figure.path) {
                charge_payload(bytes.len(), &mut html_bytes)?;
                continue;
            }
            let components = controlled_components(relative)?;
            let lower = relative.to_ascii_lowercase();
            if lower == ENTRY || lower.starts_with("edition.typ/") {
                return Err(format!(
                    "figure image {relative:?} conflicts with the temporary build entry"
                ));
            }
            let media = Media::from_path(relative)?;
            let mut prefix = canonical_root.clone();
            let last = components.len() - 1;
            for (index, part) in components.into_iter().enumerate() {
                prefix.push(part);
                let meta = fs::symlink_metadata(&prefix)
                    .map_err(|e| format!("figure image {relative:?}: {e}"))?;
                if meta.file_type().is_symlink() {
                    return Err(format!("figure image {relative:?} uses a symlink"));
                }
                if index == last && !meta.is_file() {
                    return Err(format!("figure image {relative:?} is not a regular file"));
                }
                if index != last && !meta.is_dir() {
                    return Err(format!(
                        "figure image {relative:?}: a parent is not a directory"
                    ));
                }
            }
            let canonical =
                fs::canonicalize(&prefix).map_err(|e| format!("figure image {relative:?}: {e}"))?;
            if !canonical.starts_with(&canonical_root) {
                return Err(format!("figure image {relative:?} escapes source root"));
            }
            let bytes = read_limited(&canonical, &format!("figure image {relative:?}"), remaining)?;
            charge_payload(bytes.len(), &mut html_bytes)?;
            match media {
                Media::Png => validate_png(&bytes, &mut resource_bytes),
                Media::Jpeg => validate_jpeg(&bytes, &mut resource_bytes),
            }
            .map_err(|e| format!("figure image {relative:?}: {e}"))?;
            assets.insert(figure.path.clone(), bytes);
        }
    }
    Ok(assets)
}

fn encode_assets(
    assets: &HashMap<ImagePath, Vec<u8>>,
) -> Result<HashMap<ImagePath, EmbeddedImage>, String> {
    let mut images = HashMap::new();
    for (path, bytes) in assets {
        let payload = STANDARD.encode(bytes);
        let image = match Media::from_path(path.as_str())? {
            Media::Png => EmbeddedPng::from_base64(payload).map(EmbeddedImage::Png),
            Media::Jpeg => EmbeddedImage::jpeg_from_base64(payload),
        }
        .map_err(|e| e.to_string())?;
        images.insert(path.clone(), image);
    }
    Ok(images)
}

pub(crate) struct Prepared {
    pub html: String,
    pub document: inkfacet_import_typst::Document,
    pub epub: Option<Vec<u8>>,
}

fn base_theme(settings: &EditionSettings) -> Theme {
    let mut theme = Theme::default();
    if let Some(family) = &settings.body_font {
        theme.body_family = family.clone();
        theme.heading_family = family.clone();
    }
    theme
}

fn build_html(
    settings: &EditionSettings,
    document: &Document,
    assets: &HashMap<ImagePath, Vec<u8>>,
) -> Result<String, String> {
    let web_theme = base_theme(settings)
        .scaled(settings.web_scale)
        .map_err(|e| format!("web theme: {e}"))?;
    emit_html_with_images(
        document,
        &web_theme,
        &LayoutProfile::web(WEB_VIEWPORT_PX),
        &encode_assets(assets)?,
        MAX_HTML_BYTES,
    )
    .map(|edition| edition.source)
    .map_err(|e| format!("HTML edition: {e}"))
}

fn compile_typst(
    settings: &EditionSettings,
    document: &Document,
    assets: &HashMap<ImagePath, Vec<u8>>,
    remaining_input_bytes: u64,
) -> Result<inkfacet_import_typst::Document, String> {
    let theme = base_theme(settings);
    let print_profile = if settings.columns == 2 {
        LayoutProfile::print_two_columns()
    } else {
        LayoutProfile::print_one_column()
    };
    let typst =
        emit_typst(document, &theme, &print_profile).map_err(|e| format!("print edition: {e}"))?;

    let staging = Staging::new()?;
    let entry = staging.root.join(ENTRY);
    fs::write(&entry, typst.source.as_bytes()).map_err(|e| format!("temporary build: {e}"))?;
    let mut staged_bytes = typst.source.len() as u64;
    for (path, bytes) in assets {
        let target = staging.root.join(path.as_str());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("temporary build: {e}"))?;
        }
        fs::File::create_new(&target)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(|e| format!("temporary build: {e}"))?;
        staged_bytes = staged_bytes
            .checked_add(bytes.len() as u64)
            .ok_or("staged input length overflow")?;
    }
    // The source read already charged INPUT.md and every copied image. Allow
    // the compiler to charge its staged entry and images again while leaving
    // exactly the remaining input budget for added font files.
    let options = inkfacet_import_typst::Options {
        max_input_bytes: staged_bytes
            .checked_add(remaining_input_bytes)
            .ok_or("compiler input budget overflow")?,
        font_dir: settings.options.font_dir.clone(),
    };
    let compiled = inkfacet_import_typst::compile(&entry, &options).map_err(|e| e.to_string())?;
    drop(staging);
    for warning in &compiled.warnings {
        eprintln!("warning: {warning}");
    }
    Ok(compiled)
}

pub(crate) fn prepare(
    settings: &EditionSettings,
    epub_options: Option<&EpubOptions>,
) -> Result<Prepared, String> {
    let mut remaining = settings.options.max_input_bytes;
    let input_display = format!("input {}", settings.input.display());
    let source = read_limited(&settings.input, &input_display, &mut remaining)?;
    let source = String::from_utf8(source).map_err(|e| format!("{input_display}: {e}"))?;
    let content_document =
        parse(&source).map_err(|e| format!("content {}: {e}", settings.input.display()))?;
    let parent = settings
        .input
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let assets = collect_assets(
        &content_document,
        parent,
        &mut remaining,
        settings.import.resource_bytes,
    )?;
    let html = build_html(settings, &content_document, &assets)?;
    let metadata = match epub_options {
        Some(options) => {
            let default_title = content_document
                .sections
                .first()
                .map(|section| section.title.as_str())
                .unwrap_or_default();
            Some(
                options
                    .metadata(default_title)
                    .map_err(|error| format!("EPUB metadata: {error}"))?,
            )
        }
        None => None,
    };
    let document = compile_typst(settings, &content_document, &assets, remaining)?;
    let epub = match metadata {
        Some(metadata) => {
            let mut entries: Vec<_> = assets.into_iter().collect();
            entries.sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
            let mut resources = Vec::with_capacity(entries.len());
            for (path, bytes) in entries {
                resources.push(
                    match Media::from_path(path.as_str())? {
                        Media::Png => EpubResource::png(path, bytes),
                        Media::Jpeg => {
                            EpubResource::jpeg(path, bytes, inkfacet_import_typst::jpeg_dimensions)
                        }
                    }
                    .map_err(|error| format!("EPUB edition resource validation: {error}"))?,
                );
            }
            let edition = emit_epub(
                &content_document,
                &metadata,
                &base_theme(settings),
                &resources,
            )
            .map_err(|error| format!("EPUB edition: {error}"))?;
            Some(edition.bytes)
        }
        None => None,
    };
    Ok(Prepared {
        html,
        document,
        epub,
    })
}

pub(crate) fn draw_scene(
    request: &Request,
    limits: Limits,
    scene: PageScene,
) -> Result<Raster, String> {
    let region = request.target(scene.size).map_err(|e| {
        format!(
            "{} × {} pt at {} px/pt: {e}",
            scene.size.0, scene.size.1, request.scale
        )
    })?;
    output::check_budget(region, limits)?;
    let prepared = PreparedPage::new(&scene).map_err(|e| e.to_string())?;
    drop(scene);
    prepared
        .render_with(*request, limits, |_, _, _| {})
        .map_err(|e| e.to_string())
}

fn preflight_output(path: &Path) -> Result<(), (u8, String)> {
    match fs::symlink_metadata(path) {
        Ok(_) => return Err((5, format!("output {} already exists", path.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err((5, format!("output {}: {error}", path.display()))),
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    match fs::metadata(parent) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err((
            5,
            format!(
                "output {}: parent {} is not a directory",
                path.display(),
                parent.display()
            ),
        )),
        Err(error) => Err((5, format!("output {}: {error}", path.display()))),
    }
}

pub fn run(job: &EditionJob) -> Result<(), (u8, String)> {
    preflight_output(&job.html)?;
    preflight_output(&job.png)?;
    if let Some(epub) = &job.epub {
        preflight_output(&epub.output)?;
    }
    let Prepared {
        html,
        document,
        epub,
    } = prepare(&job.settings, job.epub.as_ref().map(|epub| &epub.options)).map_err(|e| (3, e))?;
    let imported = document
        .import(job.page, job.settings.import)
        .map_err(|e| (3, e.to_string()))?;
    let raster = draw_scene(&job.settings.request, job.settings.limits, imported.scene)
        .map_err(|e| (4, format!("render page {}: {e}", job.page)))?;
    let (w, h) = raster.size();
    match (&job.epub, epub) {
        (Some(epub_job), Some(bytes)) => {
            output::save_edition(
                &job.html,
                &html,
                &job.png,
                &raster,
                Some((&epub_job.output, &bytes)),
            )
            .map_err(|e| {
                (
                    5,
                    format!(
                        "outputs {}, {} and {}: {e}",
                        job.html.display(),
                        job.png.display(),
                        epub_job.output.display()
                    ),
                )
            })?;
            println!("{} ({} bytes)", job.html.display(), html.len());
            println!("{} ({w} × {h} px)", job.png.display());
            println!("{} ({} bytes)", epub_job.output.display(), bytes.len());
        }
        (None, None) => {
            output::save_edition(&job.html, &html, &job.png, &raster, None).map_err(|e| {
                (
                    5,
                    format!(
                        "outputs {} and {}: {e}",
                        job.html.display(),
                        job.png.display()
                    ),
                )
            })?;
            println!("{} ({} bytes)", job.html.display(), html.len());
            println!("{} ({w} × {h} px)", job.png.display());
        }
        _ => return Err((3, "internal EPUB output state mismatch".into())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_read_detects_growth_shrinkage_and_overflow() {
        let mut growing = io::Cursor::new(b"abcde");
        assert!(read_snapshot(&mut growing, 2).is_err());
        assert_eq!(growing.position(), 3);
        assert!(read_snapshot(b"ab".as_slice(), 3).is_err());
        assert!(read_snapshot(io::empty(), u64::MAX).is_err());
        assert_eq!(read_snapshot(b"abc".as_slice(), 3).unwrap(), b"abc");
    }

    #[test]
    fn standard_padded_encoding_matches_known_vectors() {
        // RFC 4648 section 10 and an independently encoded binary vector.
        for (input, expected) in [
            (&b""[..], ""),
            (&b"f"[..], "Zg=="),
            (&b"fo"[..], "Zm8="),
            (&b"foo"[..], "Zm9v"),
            (&b"foob"[..], "Zm9vYg=="),
            (&b"fooba"[..], "Zm9vYmE="),
            (&b"foobar"[..], "Zm9vYmFy"),
            (&[0, 255, 128, 0, 1, 254, 127, 16][..], "AP+AAAH+fxA="),
        ] {
            assert_eq!(STANDARD.encode(input), expected);
            assert_eq!(base64::encoded_len(input.len(), true), Some(expected.len()));
            assert_eq!(STANDARD.decode(expected).unwrap(), input);
        }
        for length in 0_usize..=1027 {
            let bytes: Vec<u8> = (0..length).map(|i| (i % 256) as u8).collect();
            let expected = length.div_ceil(3) * 4;
            assert_eq!(base64::encoded_len(length, true), Some(expected));
            assert_eq!(STANDARD.encode(bytes).len(), expected);
        }
        // STANDARD must not accept missing/excess padding or noncanonical trailing bits.
        for invalid in ["Zg", "Zg=", "Zg===", "Zh==", "Zm-9"] {
            assert!(STANDARD.decode(invalid).is_err());
        }
    }

    #[test]
    fn encoding_charges_padding_before_allocation() {
        let bytes = include_bytes!("../../../examples/mark.png");
        assert_eq!(bytes.len(), 133);
        let encoded = 180; // 4 * ceil(133 / 3), independent of the library.
        let mut remaining = encoded * 2;
        charge_payload(bytes.len(), &mut remaining).unwrap();
        assert_eq!(remaining, encoded);
        charge_payload(bytes.len(), &mut remaining).unwrap();
        assert_eq!(remaining, 0);
        assert!(charge_payload(1, &mut remaining).is_err());
        assert_eq!(remaining, 0);

        let mut short = encoded - 1;
        assert!(charge_payload(bytes.len(), &mut short).is_err());
        assert_eq!(short, encoded - 1);

        // Exercise the checked length calculation without allocating either buffer.
        let max_input = (usize::MAX / 4) * 3;
        let max_encoded = (usize::MAX / 4) * 4;
        assert_eq!(base64::encoded_len(max_input, true), Some(max_encoded));
        assert_eq!(base64::encoded_len(max_input + 1, true), None);
        let mut remaining = usize::MAX;
        charge_payload(max_input, &mut remaining).unwrap();
        assert_eq!(remaining, usize::MAX - max_encoded);
        for length in [max_input + 1, usize::MAX] {
            let before = remaining;
            assert!(charge_payload(length, &mut remaining).is_err());
            assert_eq!(remaining, before);
        }
    }
}

#[cfg(test)]
mod jpeg_budget_tests {
    use super::*;
    #[test]
    fn snapshot_is_charged_before_entropy_decode() {
        // Original cjpeg grayscale card as in the import integration suite.
        let src=STANDARD.decode("/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAIBAQEBAQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYFBgYGBwkIBgcJBwYGCAsICQoKCgoKBggLDAsKDAkKCgr/wAALCAAMABgBAREA/8QAFQABAQAAAAAAAAAAAAAAAAAABwj/xAAYEAEAAwEAAAAAAAAAAAAAAAAACEWEw//aAAgBAQAAPwCUxnIqn0chmpgZyKp9HIZv/9k=").unwrap();
        let mut remaining = 1152;
        validate_jpeg(&src, &mut remaining).unwrap();
        assert_eq!(remaining, 0);
        let mut short = 1151;
        assert!(
            validate_jpeg(&src, &mut short)
                .unwrap_err()
                .contains("--max-resource-bytes")
        );
        assert_eq!(short, 1151);
        // A structurally sound envelope is not proof of decodability.
        let mut corrupt = src;
        let h = corrupt.windows(2).position(|p| p == [255, 196]).unwrap();
        corrupt[h + 5] = 255;
        assert!(inkfacet_import_typst::jpeg_dimensions(&corrupt).is_ok());
        assert!(validate_jpeg(&corrupt, &mut 1152).is_err());
    }
}
