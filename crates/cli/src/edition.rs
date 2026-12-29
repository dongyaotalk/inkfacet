use crate::{
    args::{EditionJob, EditionSettings, EpubOptions},
    output,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use inkfacet_content::{
    Block, Document, EmbeddedImage, EmbeddedPng, EpubResource, ImagePath, LayoutProfile, Theme,
    emit_epub, emit_html_with_images, emit_typst, parse,
};
use inkfacet_edition_input::{
    AssetLimits, AssetLoader, MAX_HTML_BYTES, Media, STAGING_ENTRY as ENTRY, jpeg_dimensions,
    read_limited,
};
use inkfacet_render_cpu::{Limits, PreparedPage, Raster};
use inkfacet_scene::{PageScene, Request};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const WEB_VIEWPORT_PX: u32 = 720;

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

fn encode_assets(
    assets: &HashMap<ImagePath, Vec<u8>>,
) -> Result<HashMap<ImagePath, EmbeddedImage>, String> {
    let mut images = HashMap::new();
    for (path, bytes) in assets {
        let payload = STANDARD.encode(bytes);
        let image = match Media::from_path(path.as_str()).map_err(|error| error.to_string())? {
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
    let mut loader = AssetLoader::new(
        parent,
        AssetLimits {
            max_input_bytes: remaining,
            max_resource_bytes: settings.import.resource_bytes,
            max_html_bytes: MAX_HTML_BYTES,
        },
    )
    .map_err(|error| error.to_string())?;
    for section in &content_document.sections {
        for block in &section.blocks {
            let Block::Figure(figure) = block else {
                continue;
            };
            loader
                .resolve_reference(&figure.path)
                .map_err(|error| error.to_string())?;
        }
    }
    remaining = loader.remaining_input_bytes();
    let assets = loader.into_asset_bytes();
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
                    match Media::from_path(path.as_str()).map_err(|error| error.to_string())? {
                        Media::Png => EpubResource::png(path, bytes),
                        Media::Jpeg => EpubResource::jpeg(path, bytes, jpeg_dimensions),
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
            assert_eq!(
                inkfacet_edition_input::encoded_payload_len(input.len()),
                Some(expected.len())
            );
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
}
