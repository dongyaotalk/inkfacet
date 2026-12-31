use crate::{
    AssetLimits, AssetLoader, AssetSnapshot, FontCoverageLimits, FontSnapshot, STAGING_ENTRY,
    StagedFonts, VisibleNode, check_font_coverage, collect_document_visible_nodes,
    collect_visible_nodes, decode,
    envelope::{DEFAULT_MAX_SOURCE_BYTES, InputFormat, NewlineWarning},
    parse_decoded_chapter,
};
use inkfacet_content::{
    Block, ChapterDocument, ChapterImageGeometry, Document as ContentDocument, ImagePath,
    LayoutMap, LayoutProfile, PageLocation, ResolvedRecipe, Theme, TypstEdition,
    emit_chapter_recipe_typst, emit_chapter_typst, emit_recipe_typst,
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
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&root) {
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

/// Accounted preparation budgets for one recipe-driven print compilation.
///
/// Input bytes count original image and font files read once. Copied resource
/// bytes charge decoded RGBA image extents and the retained font files. Compressed
/// image bytes are used for temporary storage, the sum of the staged entry source,
/// staged images and staged font copies. Peak working memory is the accounted
/// live bytes while preparing and staging (font snapshot buffer, emitted
/// source and checked image snapshots); it excludes allocator overhead and the
/// pinned Typst compiler's own transient working set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrintBudgetReport {
    pub input_bytes: u64,
    pub copied_resource_bytes: usize,
    pub temp_storage_bytes: u64,
    pub peak_working_bytes: usize,
}

/// Result of compiling one recipe-driven print edition for either model.
pub struct CompiledRecipePrint {
    /// Emitted Typst source and its stable semantic layout map.
    pub edition: TypstEdition,
    /// Pinned Typst document with physical labels and text index.
    pub document: inkfacet_import_typst::Document,
    /// Accounted input, copied-resource, temporary-storage and working bytes.
    pub budgets: PrintBudgetReport,
}

impl CompiledRecipePrint {
    /// Return the layout map with every label's physical page location attached.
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

/// Compile a recipe-driven print edition for a restricted Markdown document.
///
/// The source is laid out by the pinned Typst engine with the recipe's exact
/// page and column geometry, after checked image snapshots and one bounded
/// static-font snapshot are staged. Coverage preflight and compilation consume
/// the same staged font copies; all temporary directories are removed on every
/// exit. Caption and text overflow are rejected with node diagnostics instead
/// of scaling the page.
pub fn compile_document_recipe_print(
    document: &ContentDocument,
    input_root: &Path,
    font_dir: &Path,
    theme: &Theme,
    recipe: &ResolvedRecipe,
    limits: AssetLimits,
) -> Result<CompiledRecipePrint, String> {
    let mut loader = AssetLoader::new(input_root, limits).map_err(|error| error.to_string())?;
    for block in document.sections.iter().flat_map(|section| &section.blocks) {
        if let Block::Figure(figure) = block {
            loader
                .resolve_reference(&figure.path)
                .map_err(|error| error.to_string())?;
        }
    }
    let remaining_input_bytes = loader.remaining_input_bytes();
    let remaining_resource_bytes = loader.remaining_resource_bytes();
    let snapshots = loader.into_snapshots();
    let font_snapshot = FontSnapshot::from_directory(
        font_dir,
        FontCoverageLimits {
            max_input_bytes: remaining_input_bytes,
            max_resource_bytes: remaining_resource_bytes,
            ..FontCoverageLimits::default()
        },
    )
    .map_err(|error| error.to_string())?;
    compile_document_recipe_print_from_snapshots(
        document,
        &snapshots,
        &font_snapshot,
        theme,
        recipe,
        limits,
    )
}

/// Compile a Markdown recipe edition from already checked snapshots.
///
/// No original image or font directory is read here: only `snapshots` and the
/// immutable `font_snapshot` bytes are staged. Budgets are derived from actual
/// snapshot bytes and decoded geometry, not a caller-supplied remainder.
pub fn compile_document_recipe_print_from_snapshots(
    document: &ContentDocument,
    snapshots: &HashMap<ImagePath, AssetSnapshot>,
    font_snapshot: &FontSnapshot,
    theme: &Theme,
    recipe: &ResolvedRecipe,
    limits: AssetLimits,
) -> Result<CompiledRecipePrint, String> {
    let mut expected = std::collections::HashSet::new();
    for block in document.sections.iter().flat_map(|section| &section.blocks) {
        if let Block::Figure(figure) = block {
            if !snapshots.contains_key(&figure.path) {
                return Err(format!(
                    "document recipe print: missing checked image snapshot for {:?}",
                    figure.path.as_str()
                ));
            }
            expected.insert(&figure.path);
        }
    }
    if expected.len() != snapshots.len() {
        return Err("document recipe print: unexpected image snapshot".into());
    }
    let edition = emit_recipe_typst(document, theme, recipe)
        .map_err(|error| format!("document recipe print: {error}"))?;
    let visible = collect_document_visible_nodes(document);
    compile_recipe_staged(
        edition,
        theme,
        recipe,
        snapshots,
        font_snapshot,
        visible,
        limits,
    )
}

/// Compile a recipe-driven print edition for a validated chapter.
///
/// Image geometry comes from the checked snapshots; every part is sized from
/// the recipe's exact column geometry, and the caption stays with its first
/// part. Font coverage and Typst consume one bounded staged font snapshot.
pub fn compile_chapter_recipe_print(
    document: &ChapterDocument,
    input_root: &Path,
    font_dir: &Path,
    theme: &Theme,
    recipe: &ResolvedRecipe,
    limits: AssetLimits,
) -> Result<CompiledRecipePrint, String> {
    let mut loader = AssetLoader::new(input_root, limits).map_err(|error| error.to_string())?;
    for reference in document.image_references() {
        loader
            .resolve_reference(reference.path())
            .map_err(|error| error.to_string())?;
    }
    let remaining_input_bytes = loader.remaining_input_bytes();
    let remaining_resource_bytes = loader.remaining_resource_bytes();
    let snapshots = loader.into_snapshots();
    let font_snapshot = FontSnapshot::from_directory(
        font_dir,
        FontCoverageLimits {
            max_input_bytes: remaining_input_bytes,
            max_resource_bytes: remaining_resource_bytes,
            ..FontCoverageLimits::default()
        },
    )
    .map_err(|error| error.to_string())?;
    compile_chapter_recipe_print_from_snapshots(
        document,
        &snapshots,
        &font_snapshot,
        theme,
        recipe,
        limits,
    )
}

/// Compile a chapter recipe edition from already checked snapshots.
pub fn compile_chapter_recipe_print_from_snapshots(
    document: &ChapterDocument,
    snapshots: &HashMap<ImagePath, AssetSnapshot>,
    font_snapshot: &FontSnapshot,
    theme: &Theme,
    recipe: &ResolvedRecipe,
    limits: AssetLimits,
) -> Result<CompiledRecipePrint, String> {
    let mut geometry = HashMap::new();
    for reference in document.image_references() {
        let snapshot = snapshots.get(reference.path()).ok_or_else(|| {
            format!(
                "chapter recipe print: missing checked image snapshot for {:?}",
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
            "chapter recipe print: unexpected image snapshot {:?}",
            extra.as_str()
        ));
    }
    let edition = emit_chapter_recipe_typst(document, theme, recipe, &geometry)
        .map_err(|error| format!("chapter recipe print: {error}"))?;
    let visible = crate::fonts::collect_recipe_chapter_visible_nodes(document);
    compile_recipe_staged(
        edition,
        theme,
        recipe,
        snapshots,
        font_snapshot,
        visible,
        limits,
    )
}

fn compile_recipe_staged(
    edition: TypstEdition,
    theme: &Theme,
    recipe: &ResolvedRecipe,
    snapshots: &HashMap<ImagePath, AssetSnapshot>,
    font_snapshot: &FontSnapshot,
    visible: Vec<VisibleNode>,
    limits: AssetLimits,
) -> Result<CompiledRecipePrint, String> {
    let font_input = font_snapshot.input_bytes();
    let font_copied = font_snapshot.copied_bytes();
    let mut input_bytes = font_input;
    let mut copied_resource_bytes = font_copied;
    for (path, snapshot) in snapshots {
        if path != snapshot.path() {
            return Err("recipe print: checked image key does not match its snapshot".into());
        }
        input_bytes = input_bytes
            .checked_add(snapshot.bytes().len() as u64)
            .ok_or("snapshot input bytes overflow")?;
        let meta = snapshot.metadata();
        let rgba = (meta.width as usize)
            .checked_mul(meta.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("snapshot image resource bytes overflow")?;
        copied_resource_bytes = copied_resource_bytes
            .checked_add(rgba)
            .ok_or("snapshot resource bytes overflow")?;
    }
    if input_bytes > limits.max_input_bytes {
        return Err(format!(
            "recipe print: {input_bytes} snapshot bytes exceed --max-input-bytes ({})",
            limits.max_input_bytes
        ));
    }
    if copied_resource_bytes > limits.max_resource_bytes {
        return Err(format!(
            "recipe print: {copied_resource_bytes} bytes exceed --max-resource-bytes ({})",
            limits.max_resource_bytes
        ));
    }
    let staged_fonts = font_snapshot.stage().map_err(|error| error.to_string())?;
    if theme.heading_family == theme.body_family {
        check_recipe_fonts(&staged_fonts, &theme.body_family, &visible)?;
    } else {
        let (headings, body): (Vec<_>, Vec<_>) =
            visible.into_iter().partition(|node| node.kind == "section");
        check_recipe_fonts(&staged_fonts, &theme.heading_family, &headings)?;
        check_recipe_fonts(&staged_fonts, &theme.body_family, &body)?;
    }
    let staging = ChapterStaging::new()?;
    let entry = staging.root.join(STAGING_ENTRY);
    fs::write(&entry, edition.source.as_bytes())
        .map_err(|error| format!("temporary build: {error}"))?;
    let mut staged_bytes = edition.source.len() as u64;
    let mut image_bytes = 0_usize;
    let mut paths: Vec<&ImagePath> = snapshots.keys().collect();
    paths.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for path in paths {
        let snapshot = snapshots
            .get(path)
            .expect("snapshot key came from the snapshot map");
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
        image_bytes = image_bytes
            .checked_add(snapshot.bytes().len())
            .ok_or("temporary build: byte count overflow")?;
    }

    let importer_input = staged_bytes
        .checked_add(font_copied as u64)
        .ok_or("compiler input budget overflow")?;
    let options = inkfacet_import_typst::Options {
        max_input_bytes: importer_input,
        font_dir: Some(staged_fonts.dir().to_path_buf()),
    };
    let document = inkfacet_import_typst::compile(&entry, &options).map_err(|e| e.to_string())?;
    drop(staging);
    if !document.warnings.is_empty() {
        return Err(format!("recipe print warnings: {:?}", document.warnings));
    }
    verify_recipe_layout(&edition, &document, recipe)?;
    let temp_storage_bytes = staged_bytes
        .checked_add(font_copied as u64)
        .ok_or("temporary storage byte count overflow")?;
    let peak_working_bytes = usize::try_from(font_input)
        .ok()
        .and_then(|font| font.checked_add(edition.source.len()))
        .and_then(|value| value.checked_add(image_bytes))
        .ok_or("peak working byte count overflow")?;
    let budgets = PrintBudgetReport {
        input_bytes,
        copied_resource_bytes,
        temp_storage_bytes,
        peak_working_bytes,
    };
    drop(staged_fonts);
    Ok(CompiledRecipePrint {
        edition,
        document,
        budgets,
    })
}

fn check_recipe_fonts(
    staged: &StagedFonts<'_>,
    family: &str,
    nodes: &[VisibleNode],
) -> Result<(), String> {
    if nodes.is_empty() {
        return Ok(());
    }
    let report = staged
        .check_coverage(family, nodes)
        .map_err(|error| error.to_string())?;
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

fn verify_recipe_layout(
    edition: &TypstEdition,
    document: &inkfacet_import_typst::Document,
    recipe: &ResolvedRecipe,
) -> Result<(), String> {
    let plan = recipe.print_plan();
    let page_width = plan.page_width_cpt() as f32 / 100.0;
    let page_height = plan.page_height_cpt() as f32 / 100.0;
    let margin = plan.margin_cpt() as f32 / 100.0;
    let column_width = (plan.column_width_cpt().numerator() as f64
        / plan.column_width_cpt().denominator() as f64
        / 100.0) as f32;
    let gutter = (plan.gutter_cpt().numerator() as f64
        / plan.gutter_cpt().denominator() as f64
        / 100.0) as f32;
    let columns = plan.columns();
    if document.pages() == 0 {
        return Err("recipe print layout has no pages".into());
    }
    for page in 1..=document.pages() {
        let size = document
            .page_size_pt(page)
            .map_err(|error| format!("recipe print page size: {error}"))?;
        if (size.0 - page_width).abs() > 0.01 || (size.1 - page_height).abs() > 0.01 {
            return Err(format!(
                "recipe print page {page} is {:.2}pt x {:.2}pt, expected {:.2}pt x {:.2}pt",
                size.0, size.1, page_width, page_height
            ));
        }
    }

    let labels = document.label_positions();
    if labels.len() != edition.layout.nodes.len() {
        return Err("recipe print has missing or duplicate physical labels".into());
    }
    let positions: HashMap<String, (usize, (f32, f32))> = labels
        .into_iter()
        .map(|position| (position.label, (position.page, position.point)))
        .collect();
    if positions.len() != edition.layout.nodes.len() {
        return Err(format!(
            "recipe print layout has {} labels for {} semantic nodes",
            positions.len(),
            edition.layout.nodes.len()
        ));
    }
    for node in &edition.layout.nodes {
        let Some((page, point)) = positions.get(&node.anchor) else {
            return Err(format!(
                "recipe print layout is missing semantic label {}",
                node.anchor
            ));
        };
        if *page == 0
            || *page > document.pages()
            || !point.0.is_finite()
            || !point.1.is_finite()
            || point.0 < 0.0
            || point.0 > page_width
            || point.1 < 0.0
            || point.1 > page_height
        {
            return Err(format!(
                "recipe print label {} has an invalid physical location",
                node.anchor
            ));
        }
    }

    let column_spans: Vec<(f32, f32)> = if columns == 2 {
        vec![
            (margin, margin + column_width),
            (margin + column_width + gutter, page_width - margin),
        ]
    } else {
        vec![(margin, page_width - margin)]
    };
    for page in 1..=document.pages() {
        let text = document
            .page_text(page)
            .map_err(|error| format!("recipe print text index: {error}"))?;
        for cluster in text.clusters() {
            if text.glyphs()[cluster.glyphs.clone()]
                .iter()
                .any(|glyph| glyph.id == 0)
                && text.text()[cluster.page_bytes.clone()]
                    .chars()
                    .any(|c| !c.is_whitespace() && !c.is_control())
            {
                let owner = text
                    .scopes()
                    .iter()
                    .find(|s| {
                        s.page_bytes.as_ref().is_some_and(|r| {
                            r.start <= cluster.page_bytes.start && r.end >= cluster.page_bytes.end
                        })
                    })
                    .map_or("unlabelled continuation", |s| s.label.as_str());
                return Err(format!(
                    "recipe print page {page}, node {owner}: shaped text contains a missing glyph; supply a covering static font"
                ));
            }
            // Selection bands include stretchable glue/trailing advances. A band
            // can extend outside the measure even though nothing was painted there.
            let Some(bounds) = cluster.ink else { continue };
            let (x0, y0, x1, y1) = (bounds.min.0, bounds.min.1, bounds.max.0, bounds.max.1);
            let epsilon = 0.75; // points; allow sub-point side bearings
            let within = column_spans
                .iter()
                .any(|(left, right)| x0 >= left - epsilon && x1 <= right + epsilon);
            // Native ascenders may extend past Typst's cap-height edge. The
            // flow baseline belongs to the printable area; visible ink must
            // still fit the physical page and may never be clipped off it.
            let within_y = cluster.baseline_start.1 >= margin - epsilon
                && cluster.baseline_start.1 <= page_height - margin + epsilon
                && y0 >= -epsilon
                && y1 <= page_height + epsilon;
            if within && within_y {
                continue;
            }
            let owner = text
                .scopes()
                .iter()
                .find(|scope| {
                    positions.contains_key(&scope.label)
                        && scope.page_bytes.as_ref().is_some_and(|r| {
                            r.start <= cluster.page_bytes.start && r.end >= cluster.page_bytes.end
                        })
                })
                .map(|scope| scope.label.as_str());
            // Labels that go across pages may have no complete byte span. Use
            // the last anchor in this column (never a similarly placed opposite column).
            let (left, right) = column_spans
                .iter()
                .copied()
                .min_by(|a, b| {
                    (cluster.baseline_start.0 - a.0)
                        .abs()
                        .min((cluster.baseline_start.0 - a.1).abs())
                        .total_cmp(
                            &(cluster.baseline_start.0 - b.0)
                                .abs()
                                .min((cluster.baseline_start.0 - b.1).abs()),
                        )
                })
                .unwrap();
            let owner = owner
                .or_else(|| {
                    edition
                        .layout
                        .nodes
                        .iter()
                        .filter_map(|node| {
                            let (p, (x, y)) = positions.get(&node.anchor)?;
                            (*p == page
                                && *x >= left - epsilon
                                && *x <= right + epsilon
                                && *y <= y1 + epsilon)
                                .then_some((*y, node.anchor.as_str()))
                        })
                        .max_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, id)| id)
                })
                .unwrap_or("unlabelled continuation");
            return Err(format!(
                "recipe print overflow, node {owner}, page {page}: glyph ink x {x0:.2}..{x1:.2}, y {y0:.2}..{y1:.2} pt; available column x {left:.2}..{right:.2}, y {margin:.2}..{bottom:.2} pt. Use a wider column or shorten the unbreakable object.",
                bottom = page_height - margin
            ));
        }
    }
    Ok(())
}
