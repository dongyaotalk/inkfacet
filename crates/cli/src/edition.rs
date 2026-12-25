use crate::{args::EditionJob, output};
use inkfacet_content::{Block, Document, LayoutProfile, Theme, emit_html, emit_typst, parse};
use inkfacet_render_cpu::{PreparedPage, Raster};
use inkfacet_scene::PageScene;
use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const ENTRY: &str = "edition.typ";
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

struct Asset {
    relative: String,
    bytes: Vec<u8>,
}

fn read_limited(path: &Path, display: &str, remaining: &mut u64) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{display}: {e}"))?;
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
    let bytes = fs::read(path).map_err(|e| format!("{display}: {e}"))?;
    let read = bytes.len() as u64;
    if read > *remaining {
        return Err(format!(
            "{display}: {read} bytes exceed --max-input-bytes ({} remaining)",
            *remaining
        ));
    }
    *remaining -= read;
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

fn collect_assets(
    document: &Document,
    root: &Path,
    remaining: &mut u64,
) -> Result<Vec<Asset>, String> {
    let canonical_root =
        fs::canonicalize(root).map_err(|e| format!("input directory {}: {e}", root.display()))?;
    let mut seen = HashSet::new();
    let mut assets = Vec::new();
    for section in &document.sections {
        for block in &section.blocks {
            let Block::Figure(figure) = block else {
                continue;
            };
            let relative = figure.path.as_str();
            if !seen.insert(relative.to_string()) {
                continue;
            }
            let components = controlled_components(relative)?;
            let lower = relative.to_ascii_lowercase();
            if lower == ENTRY || lower.starts_with("edition.typ/") {
                return Err(format!(
                    "figure image {relative:?} conflicts with the temporary build entry"
                ));
            }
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
            assets.push(Asset {
                relative: relative.to_string(),
                bytes,
            });
        }
    }
    Ok(assets)
}

fn load(job: &EditionJob) -> Result<(String, PageScene), String> {
    let mut remaining = job.options.max_input_bytes;
    let input_display = format!("input {}", job.input.display());
    let source = read_limited(&job.input, &input_display, &mut remaining)?;
    let source = String::from_utf8(source).map_err(|e| format!("{input_display}: {e}"))?;
    let document = parse(&source).map_err(|e| format!("content {}: {e}", job.input.display()))?;
    let parent = job
        .input
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let assets = collect_assets(&document, parent, &mut remaining)?;

    let mut base_theme = Theme::default();
    if let Some(family) = &job.body_font {
        base_theme.body_family = family.clone();
        base_theme.heading_family = family.clone();
    }
    let web_theme = base_theme
        .scaled(job.web_scale)
        .map_err(|e| format!("web theme: {e}"))?;
    let print_profile = if job.columns == 2 {
        LayoutProfile::print_two_columns()
    } else {
        LayoutProfile::print_one_column()
    };
    let html = emit_html(&document, &web_theme, &LayoutProfile::web(WEB_VIEWPORT_PX))
        .map_err(|e| format!("HTML edition: {e}"))?;
    let typst = emit_typst(&document, &base_theme, &print_profile)
        .map_err(|e| format!("print edition: {e}"))?;

    let staging = Staging::new()?;
    let entry = staging.root.join(ENTRY);
    fs::write(&entry, typst.source.as_bytes()).map_err(|e| format!("temporary build: {e}"))?;
    let mut staged_bytes = typst.source.len() as u64;
    for asset in &assets {
        let target = staging.root.join(&asset.relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("temporary build: {e}"))?;
        }
        fs::write(&target, &asset.bytes).map_err(|e| format!("temporary build: {e}"))?;
        staged_bytes = staged_bytes.saturating_add(asset.bytes.len() as u64);
    }
    // The source read already charged INPUT.md and every copied image. Allow
    // the compiler to charge its staged entry and images again while leaving
    // exactly the remaining input budget for added font files.
    let options = inkfacet_import_typst::Options {
        max_input_bytes: staged_bytes.saturating_add(remaining),
        font_dir: job.options.font_dir.clone(),
    };
    let compiled = inkfacet_import_typst::compile(&entry, &options).map_err(|e| e.to_string())?;
    drop(staging);
    for warning in &compiled.warnings {
        eprintln!("warning: {warning}");
    }
    let imported = compiled
        .import(job.page, job.import)
        .map_err(|e| e.to_string())?;
    Ok((html.source, imported.scene))
}

fn draw(job: &EditionJob, scene: PageScene) -> Result<Raster, String> {
    let region = job.request.target(scene.size).map_err(|e| {
        format!(
            "{} × {} pt at {} px/pt: {e}",
            scene.size.0, scene.size.1, job.request.scale
        )
    })?;
    output::check_budget(region, job.limits)?;
    let prepared = PreparedPage::new(&scene).map_err(|e| e.to_string())?;
    drop(scene);
    prepared
        .render_with(job.request, job.limits, |_, _, _| {})
        .map_err(|e| e.to_string())
}

pub fn run(job: &EditionJob) -> Result<(), (u8, String)> {
    for path in [&job.html, &job.png] {
        match fs::symlink_metadata(path) {
            Ok(_) => return Err((5, format!("output {} already exists", path.display()))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err((5, format!("output {}: {e}", path.display()))),
        }
    }
    let (html, scene) = load(job).map_err(|e| (3, e))?;
    let raster = draw(job, scene).map_err(|e| (4, format!("render page {}: {e}", job.page)))?;
    let (w, h) = raster.size();
    output::save_pair(&job.html, &html, &job.png, &raster).map_err(|e| {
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
    Ok(())
}
