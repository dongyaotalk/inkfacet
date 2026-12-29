use crate::{
    AssetLimits, AssetLoader, AssetSnapshot, FontCoverageLimits, STAGING_ENTRY, VisibleNode,
    check_font_coverage, collect_visible_nodes, decode,
    envelope::{DEFAULT_MAX_SOURCE_BYTES, InputFormat, NewlineWarning},
    parse_decoded_chapter,
};
use inkfacet_content::{
    ChapterDocument, ChapterImageGeometry, ImagePath, LayoutMap, LayoutProfile, PageLocation,
    Theme, TypstEdition, emit_chapter_typst,
};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Default cumulative source, local asset and font byte budget (64 MiB).
pub const DEFAULT_MAX_INPUT_BYTES: u64 = DEFAULT_MAX_SOURCE_BYTES as u64;
/// Default cumulative decoded image and copied font byte budget (128 MiB).
pub const DEFAULT_MAX_RESOURCE_BYTES: usize = 128 << 20;
/// Maximum ordered diagnostics printed for one category (total is still reported).
pub const MAX_DIAGNOSTICS: usize = 64;

/// Explicit chapter carrier selected by a host CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapterFormat {
    /// Raw UTF-8 restricted HTML fragment.
    ChapterHtml,
    /// Strict JSON envelope (or Content-only newline compatibility).
    ChapterJson,
}

impl ChapterFormat {
    /// Parse the exact public CLI spelling.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "chapter-html" => Ok(Self::ChapterHtml),
            "chapter-json" => Ok(Self::ChapterJson),
            _ => Err(format!(
                "--input-format must be chapter-html or chapter-json, got {value:?}"
            )),
        }
    }

    /// Canonical CLI spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChapterHtml => "chapter-html",
            Self::ChapterJson => "chapter-json",
        }
    }

    /// Resolve the explicit carrier and compatibility option to a decoder format.
    pub fn input_format(self, allow_content_newlines: bool) -> Result<InputFormat, String> {
        match self {
            Self::ChapterHtml if allow_content_newlines => Err(
                "--allow-content-newlines is only valid with --input-format chapter-json".into(),
            ),
            Self::ChapterHtml => Ok(InputFormat::HtmlFragment),
            Self::ChapterJson if allow_content_newlines => Ok(InputFormat::JsonContentNewlines),
            Self::ChapterJson => Ok(InputFormat::JsonStrict),
        }
    }
}

/// A bounded chapter input read from one local file.
pub struct LoadedChapter {
    /// Validated shared chapter document.
    pub document: ChapterDocument,
    /// Compatibility newline normalization warning, if any.
    pub warning: Option<NewlineWarning>,
    /// Raw source bytes consumed from the input budget.
    pub source_bytes: usize,
    /// Input budget left after reading the source file.
    pub remaining_input_bytes: u64,
    /// Explicit carrier chosen by the caller.
    pub format: ChapterFormat,
    /// Resolved decoder format (including Content-newline compatibility).
    pub input_format: InputFormat,
}

/// Read an entire file without ever buffering more than its declared length.
pub fn read_snapshot(reader: impl Read, length: u64) -> io::Result<Vec<u8>> {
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

/// Charge and read one stable regular local file against `--max-input-bytes`.
///
/// Symlinks and non-regular entries are rejected. The metadata check happens
/// before opening and the opened length is compared before the bounded read;
/// this assumes the trusted local tree is not changed concurrently.
pub fn read_limited(path: &Path, display: &str, remaining: &mut u64) -> Result<Vec<u8>, String> {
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

/// Read and validate one chapter file under the shared input budget.
pub fn load_chapter_file(
    input: &Path,
    format: ChapterFormat,
    allow_content_newlines: bool,
    max_input_bytes: u64,
) -> Result<LoadedChapter, String> {
    let input_format = format.input_format(allow_content_newlines)?;
    let mut remaining = max_input_bytes;
    let display = format!("input {}", input.display());
    let bytes = read_limited(input, &display, &mut remaining)?;
    let decoded =
        decode(&bytes, input_format).map_err(|e| format!("content {}: {e}", input.display()))?;
    let warning = decoded.newline_warning();
    let document =
        parse_decoded_chapter(&decoded).map_err(|e| format!("content {}: {e}", input.display()))?;
    Ok(LoadedChapter {
        document,
        warning,
        source_bytes: bytes.len(),
        remaining_input_bytes: remaining,
        format,
        input_format,
    })
}

/// Result of laying out and compiling one validated chapter for print.
pub struct CompiledChapterPrint {
    /// Emitted Typst source and its logical anchor map before physical locations.
    pub edition: TypstEdition,
    /// Compiled Typst document; labels map to physical pages and top-left points.
    pub document: inkfacet_import_typst::Document,
}

impl CompiledChapterPrint {
    /// Return the chapter layout map with every label's physical page location attached.
    pub fn located_layout(&self) -> LayoutMap {
        let locations = self.document.label_positions().into_iter().map(|position| {
            (
                position.label,
                PageLocation {
                    page: position.page,
                    point_pt: position.point,
                },
            )
        });
        self.edition.layout.clone().with_page_locations(locations)
    }
}

struct ChapterStaging {
    root: PathBuf,
}

impl ChapterStaging {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir();
        for _ in 0..128 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!(
                "inkfacet-chapter-print-{}-{id}",
                std::process::id()
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Ok(Self { root }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("temporary build directory: {error}")),
            }
        }
        Err("could not create a temporary build directory".into())
    }
}

impl Drop for ChapterStaging {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.root)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("warning: cannot remove {}: {error}", self.root.display());
        }
    }
}

fn check_chapter_fonts(
    font_dir: &Path,
    family: &str,
    nodes: &[VisibleNode],
    limits: FontCoverageLimits,
) -> Result<(), String> {
    let report = check_font_coverage(font_dir, family, nodes, limits).map_err(|e| e.to_string())?;
    if let Some(missing) = report.missing.first() {
        return Err(format!(
            "font family {family:?} ({}) is missing glyph U+{:04X} {:?} owned by {} {:?} ({})",
            report.font_file,
            missing.codepoint,
            missing.character,
            missing.node_kind,
            missing.node_key,
            missing.node_id
        ));
    }
    Ok(())
}

/// Prepare, preflight and compile one chapter using the pinned Typst layout engine.
///
/// The chapter model supplies logical structure only; local validated assets
/// are loaded through [`AssetLoader`] under `limits`, image geometry comes
/// from those snapshots, and all layout is delegated to Typst. An explicit
/// static `font_dir` is required and every visible glyph is checked against
/// the theme font families before compilation; system fonts and silent glyph
/// fallback are never used. Captions stay atop and inseparable from first
/// parts, later parts may break only between blocks, and an unreadable part
/// fails with its table ID, part ordinal and path without writing any output.
pub fn compile_chapter_print(
    document: &ChapterDocument,
    input_root: &Path,
    font_dir: &Path,
    theme: &Theme,
    profile: &LayoutProfile,
    limits: AssetLimits,
) -> Result<CompiledChapterPrint, String> {
    let mut loader = AssetLoader::new(input_root, limits).map_err(|e| e.to_string())?;
    for reference in document.image_references() {
        loader
            .resolve_reference(reference.path())
            .map_err(|e| e.to_string())?;
    }
    let remaining_input_bytes = loader.remaining_input_bytes();
    let remaining_resource_bytes = loader.remaining_resource_bytes();
    let snapshots = loader.into_snapshots();
    compile_chapter_print_from_snapshots(
        document,
        &snapshots,
        remaining_input_bytes,
        remaining_resource_bytes,
        font_dir,
        theme,
        profile,
    )
}

/// Compile one chapter from an already checked shared snapshot map.
///
/// No input paths, image files or font files are read again here: geometry and
/// staged image bytes come only from `snapshots`, while the remaining input
/// and resource budgets account for font files and the staged compiler copy.
/// The caller must pass the snapshot map produced by one [`AssetLoader`] with
/// the remaining budgets observed after all references were resolved.
pub fn compile_chapter_print_from_snapshots(
    document: &ChapterDocument,
    snapshots: &HashMap<ImagePath, AssetSnapshot>,
    remaining_input_bytes: u64,
    remaining_resource_bytes: usize,
    font_dir: &Path,
    theme: &Theme,
    profile: &LayoutProfile,
) -> Result<CompiledChapterPrint, String> {
    let mut geometry = HashMap::new();
    for reference in document.image_references() {
        let snapshot = snapshots.get(reference.path()).ok_or_else(|| {
            format!(
                "chapter print: missing checked image snapshot for {:?}",
                reference.path().as_str()
            )
        })?;
        geometry.insert(
            reference.path().clone(),
            ChapterImageGeometry {
                width_px: snapshot.metadata().width,
                height_px: snapshot.metadata().height,
            },
        );
    }
    if let Some(extra) = snapshots.keys().find(|path| !geometry.contains_key(*path)) {
        return Err(format!(
            "chapter print: unexpected image snapshot {:?}",
            extra.as_str()
        ));
    }
    let edition = emit_chapter_typst(document, theme, profile, &geometry)
        .map_err(|error| format!("chapter print: {error}"))?;

    let visible = collect_visible_nodes(document);
    let font_limits = FontCoverageLimits {
        max_input_bytes: remaining_input_bytes,
        max_resource_bytes: remaining_resource_bytes,
        ..FontCoverageLimits::default()
    };
    if theme.heading_family == theme.body_family {
        check_chapter_fonts(font_dir, &theme.body_family, &visible, font_limits)?;
    } else {
        let heading_nodes: Vec<VisibleNode> = visible
            .iter()
            .filter(|node| node.kind == "section")
            .cloned()
            .collect();
        let body_nodes: Vec<VisibleNode> = visible
            .iter()
            .filter(|node| node.kind != "section")
            .cloned()
            .collect();
        check_chapter_fonts(font_dir, &theme.heading_family, &heading_nodes, font_limits)?;
        check_chapter_fonts(font_dir, &theme.body_family, &body_nodes, font_limits)?;
    }

    let staging = ChapterStaging::new()?;
    let entry = staging.root.join(STAGING_ENTRY);
    fs::write(&entry, edition.source.as_bytes())
        .map_err(|error| format!("temporary build: {error}"))?;
    let mut staged_bytes = edition.source.len() as u64;
    for snapshot in snapshots.values() {
        let target = staging.root.join(snapshot.path().as_str());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("temporary build: {error}"))?;
        }
        fs::File::create_new(&target)
            .and_then(|mut file| file.write_all(snapshot.bytes()))
            .map_err(|error| format!("temporary build: {error}"))?;
        staged_bytes = staged_bytes
            .checked_add(snapshot.bytes().len() as u64)
            .ok_or("temporary build: byte count overflow")?;
    }

    // The source read and each unique image already consumed their input
    // budget. Let the compiler charge the staged copies while leaving exactly
    // the remaining input budget for added static font files.
    let max_input_bytes = staged_bytes
        .checked_add(remaining_input_bytes)
        .ok_or("compiler input budget overflow")?;
    let options = inkfacet_import_typst::Options {
        max_input_bytes,
        font_dir: Some(font_dir.to_path_buf()),
    };
    let document = inkfacet_import_typst::compile(&entry, &options).map_err(|e| e.to_string())?;
    drop(staging);
    if !document.warnings.is_empty() {
        return Err(format!("chapter print warnings: {:?}", document.warnings));
    }
    Ok(CompiledChapterPrint { edition, document })
}
