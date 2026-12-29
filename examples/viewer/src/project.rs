//! Local chapter and Markdown editions prepared through the shared edition host.
//!
//! Only the desktop feature compiles this module. The source is parsed once,
//! image references are checked into one shared snapshot map, Web HTML for
//! each scale is cached independently, and print layouts reuse the same
//! snapshots through `inkfacet-edition-input` (chapters) or the same emitter
//! and controlled staging policy as the CLI (Markdown).

use crate::{
    edition::{Columns, HTML_BUDGET_BYTES, WEB_VIEWPORT_PX, WebScale, write_html_export},
    host::{CACHE_BYTES, Project},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use inkfacet_content::{
    Block, ChapterDocument, Document, EmbeddedImage, EmbeddedPng, HtmlEdition, ImagePath,
    LayoutMap, LayoutProfile, PageLocation, Theme, TypstEdition, emit_chapter_html,
    emit_html_with_images, emit_typst, parse,
};
use inkfacet_edition_input::{
    AssetLimits, AssetLoader, AssetSnapshot, ChapterFormat, DEFAULT_MAX_INPUT_BYTES,
    DEFAULT_MAX_RESOURCE_BYTES, FontCoverageLimits, Media, STAGING_ENTRY, VisibleNode,
    check_font_coverage, compile_chapter_print_from_snapshots, load_chapter_file, read_limited,
};
use inkfacet_import_typst::{Document as CompiledDocument, LabelPosition, Options, compile};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// The renderer's documented per-page glyph mask cache hard bound.
pub const GLYPH_CACHE_BOUND_BYTES: u64 = 8 << 20;
/// Three offline Web snapshots may coexist (100%, 150% and 200%).
pub const HTML_CACHE_LIMIT_BYTES: usize = HTML_BUDGET_BYTES * 3;

static NEXT_RESOURCE: AtomicU64 = AtomicU64::new(1);
static NEXT_STAGING: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalInputFormat {
    Markdown,
    ChapterHtml,
    ChapterJson,
}

impl LocalInputFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "markdown" => Ok(Self::Markdown),
            "chapter-html" => Ok(Self::ChapterHtml),
            "chapter-json" => Ok(Self::ChapterJson),
            _ => Err(format!(
                "--input-format must be markdown, chapter-html or chapter-json, got {value:?}"
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::ChapterHtml => "chapter-html",
            Self::ChapterJson => "chapter-json",
        }
    }

    const fn chapter_format(self) -> Option<ChapterFormat> {
        match self {
            Self::Markdown => None,
            Self::ChapterHtml => Some(ChapterFormat::ChapterHtml),
            Self::ChapterJson => Some(ChapterFormat::ChapterJson),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalEditionOptions {
    pub input: PathBuf,
    pub format: LocalInputFormat,
    pub font_dir: PathBuf,
    pub body_font: String,
    pub assets_dir: Option<PathBuf>,
    pub allow_content_newlines: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentsEntry {
    pub id: String,
    pub title: String,
    pub level: usize,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryReport {
    pub active_project_bytes: usize,
    pub active_project_limit: usize,
    pub html_snapshot_bytes: usize,
    pub html_snapshot_limit: usize,
    pub glyph_cache_bound_bytes: u64,
    pub tile_cache_bytes: u64,
    pub tile_cache_limit: u64,
}

impl MemoryReport {
    pub fn summary(&self) -> String {
        format!(
            "project {} / {} B; HTML {} / {} B; glyph cap {} B; tiles {} / {} B",
            self.active_project_bytes,
            self.active_project_limit,
            self.html_snapshot_bytes,
            self.html_snapshot_limit,
            self.glyph_cache_bound_bytes,
            self.tile_cache_bytes,
            self.tile_cache_limit,
        )
    }
}

enum LocalDocument {
    Markdown(Document),
    Chapter(ChapterDocument),
}

impl LocalDocument {
    fn title(&self) -> &str {
        match self {
            Self::Markdown(document) => document
                .sections
                .first()
                .map_or("InkFacet", |section| section.title.as_str()),
            Self::Chapter(document) => document
                .sections()
                .first()
                .map_or("InkFacet", |section| section.title()),
        }
    }

    fn contents(&self) -> Vec<ContentsEntry> {
        match self {
            Self::Markdown(document) => document
                .sections
                .iter()
                .map(|section| ContentsEntry {
                    id: section.id.as_str().to_string(),
                    title: section.title.clone(),
                    level: 1,
                    parent: None,
                })
                .collect(),
            Self::Chapter(document) => document
                .sections()
                .iter()
                .map(|section| ContentsEntry {
                    id: section.id().as_str().to_string(),
                    title: section.title().to_string(),
                    level: section.level() as usize,
                    parent: section.parent(),
                })
                .collect(),
        }
    }
}

pub struct LocalSource {
    options: LocalEditionOptions,
    document: LocalDocument,
    snapshots: HashMap<ImagePath, AssetSnapshot>,
    remaining_input_bytes: u64,
    remaining_resource_bytes: usize,
    source_bytes: usize,
    asset_bytes: usize,
    warning: Option<String>,
    resource_id: u64,
    contents: Vec<ContentsEntry>,
    theme: Theme,
}

impl LocalSource {
    pub fn load(options: LocalEditionOptions) -> Result<Self, String> {
        let input_display = format!("input {}", options.input.display());
        let remaining_input_bytes;
        let remaining_resource_bytes;
        let source_bytes;
        let (document, snapshots, warning) = match options.format.chapter_format() {
            Some(format) => {
                let loaded = load_chapter_file(
                    &options.input,
                    format,
                    options.allow_content_newlines,
                    DEFAULT_MAX_INPUT_BYTES,
                )?;
                let warning = loaded.warning.map(|warning| {
                    format!(
                        "chapter-json accepted {} raw newline(s) in Content compatibility mode (first at bytes {}..{})",
                        warning.count,
                        warning.first.start(),
                        warning.first.end()
                    )
                });
                let root = options.assets_dir.clone().unwrap_or_else(|| {
                    options
                        .input
                        .parent()
                        .filter(|path| !path.as_os_str().is_empty())
                        .unwrap_or(Path::new("."))
                        .to_path_buf()
                });
                let mut loader = AssetLoader::new(
                    &root,
                    AssetLimits {
                        max_input_bytes: loaded.remaining_input_bytes,
                        max_resource_bytes: DEFAULT_MAX_RESOURCE_BYTES,
                        max_html_bytes: inkfacet_edition_input::MAX_HTML_BYTES,
                    },
                )
                .map_err(|error| error.to_string())?;
                for reference in loaded.document.image_references() {
                    loader
                        .resolve_reference(reference.path())
                        .map_err(|error| error.to_string())?;
                }
                remaining_input_bytes = loader.remaining_input_bytes();
                remaining_resource_bytes = loader.remaining_resource_bytes();
                let snapshots = loader.into_snapshots();
                source_bytes = loaded.source_bytes;
                (LocalDocument::Chapter(loaded.document), snapshots, warning)
            }
            None => {
                let mut remaining = DEFAULT_MAX_INPUT_BYTES;
                let bytes = read_limited(&options.input, &input_display, &mut remaining)?;
                let source_text = String::from_utf8(bytes)
                    .map_err(|error| format!("{input_display}: {error}"))?;
                let document = parse(&source_text)
                    .map_err(|error| format!("content {input_display}: {error}"))?;
                let root = options
                    .input
                    .parent()
                    .filter(|path| !path.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                let mut loader = AssetLoader::new(
                    root,
                    AssetLimits {
                        max_input_bytes: remaining,
                        max_resource_bytes: DEFAULT_MAX_RESOURCE_BYTES,
                        max_html_bytes: inkfacet_edition_input::MAX_HTML_BYTES,
                    },
                )
                .map_err(|error| error.to_string())?;
                for section in &document.sections {
                    for block in &section.blocks {
                        if let Block::Figure(figure) = block {
                            loader
                                .resolve_reference(&figure.path)
                                .map_err(|error| error.to_string())?;
                        }
                    }
                }
                remaining_input_bytes = loader.remaining_input_bytes();
                remaining_resource_bytes = loader.remaining_resource_bytes();
                let snapshots = loader.into_snapshots();
                source_bytes = source_text.len();
                (LocalDocument::Markdown(document), snapshots, None)
            }
        };
        let asset_bytes = snapshots
            .values()
            .map(|snapshot| snapshot.bytes().len())
            .try_fold(0usize, |sum, bytes| sum.checked_add(bytes))
            .ok_or("asset byte count overflow")?;
        let theme = Theme {
            body_family: options.body_font.clone(),
            heading_family: options.body_font.clone(),
            ..Default::default()
        };
        let contents = document.contents();
        Ok(Self {
            options,
            document,
            snapshots,
            remaining_input_bytes,
            remaining_resource_bytes,
            source_bytes,
            asset_bytes,
            warning,
            resource_id: NEXT_RESOURCE.fetch_add(1, Ordering::Relaxed),
            contents,
            theme,
        })
    }

    pub fn format(&self) -> LocalInputFormat {
        self.options.format
    }

    pub fn title(&self) -> &str {
        self.document.title()
    }

    pub fn outline(&self) -> &[ContentsEntry] {
        &self.contents
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn source_bytes(&self) -> usize {
        self.source_bytes
    }

    pub fn asset_bytes(&self) -> usize {
        self.asset_bytes
    }

    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }

    pub const fn parse_count(&self) -> u64 {
        1
    }

    pub fn emit_web(&self, scale: WebScale) -> Result<HtmlEdition, String> {
        let theme = self
            .theme
            .scaled(scale.factor())
            .map_err(|error| format!("Web {}% theme failed: {error}", scale.label()))?;
        let profile = LayoutProfile::web(WEB_VIEWPORT_PX);
        let images = encode_snapshots(&self.snapshots)?;
        let result = match &self.document {
            LocalDocument::Chapter(document) => {
                emit_chapter_html(document, &theme, &profile, &images, HTML_BUDGET_BYTES)
            }
            LocalDocument::Markdown(document) => {
                emit_html_with_images(document, &theme, &profile, &images, HTML_BUDGET_BYTES)
            }
        };
        result.map_err(|error| format!("Web {}% HTML failed: {error}", scale.label()))
    }

    pub fn compile_print(
        &self,
        columns: Columns,
        revision: (u64, u64),
    ) -> Result<PreparedLocalLayout, String> {
        let profile = columns.profile();
        match &self.document {
            LocalDocument::Chapter(document) => {
                let compiled = compile_chapter_print_from_snapshots(
                    document,
                    &self.snapshots,
                    self.remaining_input_bytes,
                    self.remaining_resource_bytes,
                    &self.options.font_dir,
                    &self.theme,
                    &profile,
                )?;
                let labels = compiled.document.label_positions();
                let pages = compiled.document.pages();
                let warnings: Arc<[String]> = compiled.document.warnings.clone().into();
                let typst_source_bytes = compiled.edition.source.len();
                let layout = compiled
                    .edition
                    .layout
                    .with_page_locations(label_locations(&labels));
                let document = compiled.document.with_revision(revision);
                Ok(PreparedLocalLayout {
                    input_path: self.options.input.clone(),
                    font_dir: self.options.font_dir.clone(),
                    columns,
                    revision,
                    pages,
                    labels,
                    layout,
                    typst_source_bytes,
                    warnings,
                    document,
                })
            }
            LocalDocument::Markdown(document) => {
                let TypstEdition { source, layout } =
                    emit_typst(document, &self.theme, &profile)
                        .map_err(|error| format!("print edition: {error}"))?;
                let staging = Staging::new()?;
                let entry = staging.root.join(STAGING_ENTRY);
                fs::write(&entry, source.as_bytes())
                    .map_err(|error| format!("temporary build: {error}"))?;
                let mut staged_bytes = source.len() as u64;
                let mut entries: Vec<_> = self.snapshots.iter().collect();
                entries.sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
                for (_, snapshot) in entries {
                    let target = staging.root.join(snapshot.path().as_str());
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| format!("temporary build: {error}"))?;
                    }
                    File::create_new(&target)
                        .and_then(|mut file| file.write_all(snapshot.bytes()))
                        .map_err(|error| format!("temporary build: {error}"))?;
                    staged_bytes = staged_bytes
                        .checked_add(snapshot.bytes().len() as u64)
                        .ok_or("staged input length overflow")?;
                }
                let options = Options {
                    max_input_bytes: staged_bytes
                        .checked_add(self.remaining_input_bytes)
                        .ok_or("compiler input budget overflow")?,
                    font_dir: Some(self.options.font_dir.clone()),
                };
                let compiled = compile(&entry, &options).map_err(|error| error.to_string())?;
                drop(staging);
                let labels = compiled.label_positions();
                let pages = compiled.pages();
                let warnings: Arc<[String]> = compiled.warnings.clone().into();
                let layout = layout.with_page_locations(label_locations(&labels));
                let document = compiled.with_revision(revision);
                Ok(PreparedLocalLayout {
                    input_path: self.options.input.clone(),
                    font_dir: self.options.font_dir.clone(),
                    columns,
                    revision,
                    pages,
                    labels,
                    layout,
                    typst_source_bytes: source.len(),
                    warnings,
                    document,
                })
            }
        }
    }
}

pub struct PreparedLocalLayout {
    input_path: PathBuf,
    font_dir: PathBuf,
    pub columns: Columns,
    pub revision: (u64, u64),
    pub pages: usize,
    pub labels: Vec<LabelPosition>,
    pub layout: LayoutMap,
    pub typst_source_bytes: usize,
    pub warnings: Arc<[String]>,
    pub document: CompiledDocument,
}

impl std::fmt::Debug for PreparedLocalLayout {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedLocalLayout")
            .field("input_path", &self.input_path)
            .field("font_dir", &self.font_dir)
            .field("columns", &self.columns)
            .field("revision", &self.revision)
            .field("pages", &self.pages)
            .field("labels", &self.labels.len())
            .finish_non_exhaustive()
    }
}

impl PreparedLocalLayout {
    pub fn path_buf(&self) -> &PathBuf {
        &self.input_path
    }

    pub fn font_dir(&self) -> &Path {
        &self.font_dir
    }

    pub fn label_location(&self, id: &str) -> Option<(usize, (f32, f32))> {
        self.labels
            .iter()
            .find(|position| position.label == id)
            .map(|position| (position.page, position.point))
    }
}

pub struct LocalEdition {
    source: Arc<LocalSource>,
    layout: Arc<PreparedLocalLayout>,
    columns: Columns,
    layout_generation: u64,
    print_compiles: u64,
    web_scale: WebScale,
    web: [Option<HtmlEdition>; 3],
    export: Option<crate::edition::ExportedHtml>,
}

impl LocalEdition {
    pub fn new(options: LocalEditionOptions) -> Result<Self, String> {
        let source = Arc::new(LocalSource::load(options)?);
        let revision = (source.resource_id, 1);
        let layout = Arc::new(source.compile_print(Columns::One, revision)?);
        let web = source.emit_web(WebScale::Percent100)?;
        let mut cache: [Option<HtmlEdition>; 3] = std::array::from_fn(|_| None);
        cache[WebScale::Percent100.index()] = Some(web);
        Ok(Self {
            source,
            layout,
            columns: Columns::One,
            layout_generation: 1,
            print_compiles: 1,
            web_scale: WebScale::Percent100,
            web: cache,
            export: None,
        })
    }

    pub fn title(&self) -> &str {
        self.source.title()
    }

    pub fn format(&self) -> LocalInputFormat {
        self.source.format()
    }

    pub fn warning(&self) -> Option<&str> {
        self.source.warning()
    }

    pub fn outline(&self) -> &[ContentsEntry] {
        self.source.outline()
    }

    pub fn columns(&self) -> Columns {
        self.columns
    }

    pub fn web_scale(&self) -> WebScale {
        self.web_scale
    }

    pub fn layout_generation(&self) -> u64 {
        self.layout_generation
    }

    pub fn print_compiles(&self) -> u64 {
        self.print_compiles
    }

    pub fn pages(&self) -> usize {
        self.layout.pages
    }

    pub fn prepared(&self) -> &Arc<PreparedLocalLayout> {
        &self.layout
    }

    pub fn source(&self) -> &Arc<LocalSource> {
        &self.source
    }

    pub fn project(&self) -> Project {
        Project::local(self.layout.clone())
    }

    pub fn current_web_bytes(&self) -> usize {
        self.web[self.web_scale.index()]
            .as_ref()
            .map_or(0, |edition| edition.source.len())
    }

    #[cfg(test)]
    pub fn current_web_html(&self) -> Option<&HtmlEdition> {
        self.web[self.web_scale.index()].as_ref()
    }

    pub fn layout_nodes(&self) -> usize {
        self.layout.layout.nodes.len()
    }

    pub fn set_web_scale(&mut self, scale: WebScale) -> Result<bool, String> {
        if self.web_scale == scale {
            return Ok(false);
        }
        if self.web[scale.index()].is_none() {
            let edition = self.source.emit_web(scale)?;
            self.web[scale.index()] = Some(edition);
        }
        self.web_scale = scale;
        self.export = None;
        Ok(true)
    }

    pub fn switch_columns(&mut self, columns: Columns) -> Result<bool, String> {
        if self.columns == columns {
            return Ok(false);
        }
        let next_generation = self
            .layout_generation
            .checked_add(1)
            .ok_or("layout generation overflow")?;
        let revision = (self.source.resource_id, next_generation);
        let layout = Arc::new(self.source.compile_print(columns, revision)?);
        self.columns = columns;
        self.layout_generation = next_generation;
        self.print_compiles += 1;
        self.layout = layout;
        self.export = None;
        Ok(true)
    }

    pub fn clear_export(&mut self) {
        self.export = None;
    }

    pub fn export(&self) -> Option<&crate::edition::ExportedHtml> {
        self.export.as_ref()
    }

    pub fn export_html(
        &mut self,
        path: &Path,
    ) -> Result<crate::edition::ExportedHtml, crate::edition::ExportError> {
        let source = self.web[self.web_scale.index()]
            .as_ref()
            .ok_or(crate::edition::ExportError::SourceChanged)?
            .source
            .as_bytes()
            .to_vec();
        let scale = self.web_scale;
        let generation = self.layout_generation;
        let revision = self.layout.revision;
        let export = write_html_export(path, &source, HTML_BUDGET_BYTES, scale, revision, || {
            self.layout_generation == generation && self.web_scale == scale
        })?;
        self.export = Some(export.clone());
        Ok(export)
    }

    pub fn memory_report(&self, tile_cache_bytes: u64) -> MemoryReport {
        let active_project_bytes = self
            .source
            .source_bytes
            .saturating_add(self.source.asset_bytes)
            .saturating_add(self.layout.typst_source_bytes);
        let html_snapshot_bytes = self
            .web
            .iter()
            .flatten()
            .map(|edition| edition.source.len())
            .sum();
        MemoryReport {
            active_project_bytes,
            active_project_limit: (DEFAULT_MAX_INPUT_BYTES as usize)
                .saturating_add(DEFAULT_MAX_RESOURCE_BYTES),
            html_snapshot_bytes,
            html_snapshot_limit: HTML_CACHE_LIMIT_BYTES,
            glyph_cache_bound_bytes: GLYPH_CACHE_BOUND_BYTES,
            tile_cache_bytes,
            tile_cache_limit: CACHE_BYTES,
        }
    }
}

pub fn check_ui_font_coverage_at(font_dir: &Path, extra: &str) -> Result<(), String> {
    let text = format!("从一段旧拱桥量出半径 圆与弦 {extra}");
    let node = VisibleNode {
        id: "viewer-ui".into(),
        key: "viewer-ui".into(),
        kind: "ui".into(),
        text,
    };
    let report = check_font_coverage(
        font_dir,
        "InkFacet Chapter",
        &[node],
        FontCoverageLimits::default(),
    )
    .map_err(|error| format!("Chinese UI font unavailable: {error}"))?;
    if let Some(missing) = report.missing.first() {
        return Err(format!(
            "Chinese UI font {} is missing glyph U+{:04X} {:?}",
            report.font_file, missing.codepoint, missing.character
        ));
    }
    Ok(())
}

fn label_locations(labels: &[LabelPosition]) -> impl Iterator<Item = (&str, PageLocation)> + '_ {
    labels.iter().map(|position| {
        (
            position.label.as_str(),
            PageLocation {
                page: position.page,
                point_pt: position.point,
            },
        )
    })
}

fn encode_snapshots(
    snapshots: &HashMap<ImagePath, AssetSnapshot>,
) -> Result<HashMap<ImagePath, EmbeddedImage>, String> {
    let mut images = HashMap::new();
    for (path, snapshot) in snapshots {
        let payload = STANDARD.encode(snapshot.bytes());
        let image = match snapshot.metadata().media {
            Media::Png => EmbeddedPng::from_base64(payload).map(EmbeddedImage::Png),
            Media::Jpeg => EmbeddedImage::jpeg_from_base64(payload),
        }
        .map_err(|error| error.to_string())?;
        images.insert(path.clone(), image);
    }
    Ok(images)
}

struct Staging {
    root: PathBuf,
}

impl Staging {
    fn new() -> Result<Self, String> {
        let base = std::env::temp_dir();
        for _ in 0..128 {
            let id = NEXT_STAGING.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!(
                "inkfacet-viewer-edition-{}-{id}",
                std::process::id()
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Ok(Self { root }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("temporary build directory: {error}")),
            }
        }
        Err("could not create a temporary build directory".into())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.root)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("warning: cannot remove {}: {error}", self.root.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewport::Viewport;
    use inkfacet_render_cpu::{PreparedPage, Session};
    use inkfacet_scene::Request;
    use std::sync::atomic::AtomicUsize;

    static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "inkfacet-viewer-t41-{}-{}",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn workspace() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap()
    }

    fn edition_dir() -> PathBuf {
        workspace().join("examples/edition")
    }

    fn font_dir() -> PathBuf {
        workspace().join("examples/chapter")
    }

    fn chapter_json() -> PathBuf {
        edition_dir().join("chapter-html/chapter.json")
    }

    fn chapter_html() -> PathBuf {
        edition_dir().join("chapter-html/chapter.html")
    }

    fn markdown() -> PathBuf {
        edition_dir().join("chord-note.md")
    }

    fn options(input: PathBuf, format: LocalInputFormat) -> LocalEditionOptions {
        LocalEditionOptions {
            input,
            format,
            font_dir: font_dir(),
            body_font: "InkFacet Chapter".into(),
            assets_dir: None,
            allow_content_newlines: false,
        }
    }

    fn copy_tree(source: &Path, target: &Path) {
        fs::create_dir_all(target).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
            }
        }
    }

    fn copy_chapter_fixture(target: &Path) -> PathBuf {
        fs::create_dir_all(target.join("tables")).unwrap();
        for name in [
            "chapter.json",
            "chapter.html",
            "multiline.txt",
            "tables/a.png",
            "tables/b1.jpg",
            "tables/b2.jpg",
            "tables/c.png",
        ] {
            fs::copy(
                edition_dir().join("chapter-html").join(name),
                target.join(name),
            )
            .unwrap();
        }
        target.join("chapter.json")
    }

    fn full_raster(
        document: &CompiledDocument,
        physical: usize,
        scale: f32,
    ) -> inkfacet_render_cpu::Raster {
        let scene = document.import(physical, Default::default()).unwrap().scene;
        let page = PreparedPage::new(&scene).unwrap();
        let mut session = Session::new(&page, Default::default(), 0);
        let ticket = session.next_ticket();
        let frame = session
            .render(
                &ticket,
                Request {
                    scale,
                    ..Default::default()
                },
            )
            .unwrap();
        session.commit(&ticket, frame).unwrap().into_raster()
    }

    #[test]
    fn loads_three_sources_with_real_titles_outlines_and_pages() {
        let json =
            LocalEdition::new(options(chapter_json(), LocalInputFormat::ChapterJson)).unwrap();
        assert_eq!(json.title(), "1 量一块圆石板上的弦");
        assert_eq!(json.pages(), 5);
        assert_eq!(json.outline().len(), 7);
        assert_eq!(json.outline()[0].level, 1);
        assert_eq!(json.outline()[3].level, 3);
        assert_eq!(json.outline()[3].parent, Some(2));
        assert_eq!(json.source().snapshot_count(), 4);
        assert_eq!(json.source().parse_count(), 1);
        let html = &json.current_web_html().unwrap().source;
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("data:image/jpeg;base64,"));
        assert!(!html.contains("src=\"tables/"));
        assert!(
            json.prepared()
                .label_location(&json.outline()[3].id)
                .is_some()
        );

        let html_doc =
            LocalEdition::new(options(chapter_html(), LocalInputFormat::ChapterHtml)).unwrap();
        assert_eq!(html_doc.title(), json.title());
        assert_eq!(html_doc.pages(), json.pages());
        assert_eq!(
            html_doc.current_web_html().unwrap().source,
            json.current_web_html().unwrap().source
        );

        let md = LocalEdition::new(options(markdown(), LocalInputFormat::Markdown)).unwrap();
        assert_eq!(md.title(), "第一节 弦的中点");
        assert_eq!(md.outline().len(), 2);
        assert!(md.pages() >= 1);
        let md_html = &md.current_web_html().unwrap().source;
        assert!(md_html.contains("data:image/png;base64,"));
        assert!(!md_html.contains("src=\"mark.png\""));
        assert!(md.prepared().label_location(&md.outline()[0].id).is_some());
    }

    #[test]
    fn strict_and_compatibility_json_newlines_are_explicit() {
        let temp = Temp::new();
        copy_chapter_fixture(&temp.0);
        let mut strict = options(temp.path("multiline.txt"), LocalInputFormat::ChapterJson);
        let error = match LocalEdition::new(strict.clone()) {
            Ok(_) => panic!("strict JSON must reject raw newlines"),
            Err(error) => error,
        };
        assert!(error.contains("raw line break"), "{error}");
        strict.allow_content_newlines = true;
        let compatible = LocalEdition::new(strict).unwrap();
        assert!(compatible.warning().unwrap().contains("raw newline"));
        assert_eq!(compatible.title(), "1 量一块圆石板上的弦");
        assert_eq!(
            compatible.current_web_html().unwrap().source,
            LocalEdition::new(options(
                temp.path("chapter.json"),
                LocalInputFormat::ChapterJson
            ))
            .unwrap()
            .current_web_html()
            .unwrap()
            .source
        );
    }

    #[test]
    fn missing_assets_bad_newline_flags_and_font_failures_are_explicit() {
        let temp = Temp::new();
        let json = copy_chapter_fixture(&temp.path("fixture"));
        fs::remove_file(temp.path("fixture/tables/b2.jpg")).unwrap();
        let error = match LocalEdition::new(options(json, LocalInputFormat::ChapterJson)) {
            Ok(_) => panic!("missing later image must fail"),
            Err(error) => error,
        };
        assert!(error.contains("tables/b2.jpg"), "{error}");

        let bad_fonts = temp.path("empty-fonts");
        fs::create_dir_all(&bad_fonts).unwrap();
        let mut bad = options(
            copy_chapter_fixture(&temp.path("ok")),
            LocalInputFormat::ChapterJson,
        );
        bad.font_dir = bad_fonts.clone();
        let error = match LocalEdition::new(bad) {
            Ok(_) => panic!("missing font directory contents must fail"),
            Err(error) => error,
        };
        assert!(error.to_lowercase().contains("font"), "{error}");

        let mut unknown = options(
            copy_chapter_fixture(&temp.path("unknown")),
            LocalInputFormat::ChapterJson,
        );
        unknown.body_font = "Missing Viewer Font".into();
        let error = match LocalEdition::new(unknown) {
            Ok(_) => panic!("unknown font family must fail"),
            Err(error) => error,
        };
        assert!(error.to_lowercase().contains("font"), "{error}");
    }

    #[test]
    fn column_switch_reuses_snapshots_and_preserves_previous_layout_on_failure() {
        let temp = Temp::new();
        let fixture = temp.path("fixture");
        let json = copy_chapter_fixture(&fixture);
        let fonts = temp.path("fonts");
        copy_tree(&font_dir(), &fonts);
        let mut opts = options(json, LocalInputFormat::ChapterJson);
        opts.font_dir = fonts.clone();
        let mut edition = LocalEdition::new(opts).unwrap();
        assert_eq!(edition.columns(), Columns::One);
        assert_eq!(edition.pages(), 5);
        let old_project = edition.project();
        fs::remove_file(fixture.join("tables/b2.jpg")).unwrap();
        assert!(edition.switch_columns(Columns::Two).unwrap());
        assert_eq!(edition.columns(), Columns::Two);
        assert_eq!(edition.print_compiles(), 2);
        assert_eq!(edition.layout_generation(), 2);
        let new_project = edition.project();
        assert!(old_project != new_project);
        let two_pages = edition.pages();
        assert!((1..=5).contains(&two_pages));

        for entry in fs::read_dir(&fonts).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|ext| ext == "otf" || ext == "ttf")
            {
                fs::remove_file(path).unwrap();
            }
        }
        let before_failure = edition.prepared().clone();
        let error = match edition.switch_columns(Columns::One) {
            Ok(_) => panic!("font removal must fail the next layout"),
            Err(error) => error,
        };
        assert!(error.to_lowercase().contains("font"), "{error}");
        assert_eq!(edition.columns(), Columns::Two);
        assert_eq!(edition.layout_generation(), 2);
        assert_eq!(edition.print_compiles(), 2);
        assert!(Arc::ptr_eq(&before_failure, edition.prepared()));
        assert_eq!(edition.pages(), two_pages);
        assert!(edition.set_web_scale(WebScale::Percent150).unwrap());
        assert_eq!(
            edition.current_web_html().unwrap().source.len(),
            edition.current_web_bytes()
        );
    }

    #[test]
    fn web_scale_switches_without_print_compile_and_invalidates_export() {
        let temp = Temp::new();
        let md = temp.path("chord-note.md");
        fs::copy(markdown(), &md).unwrap();
        fs::copy(edition_dir().join("mark.png"), temp.path("mark.png")).unwrap();
        let mut edition = LocalEdition::new(options(md, LocalInputFormat::Markdown)).unwrap();
        let generation = edition.layout_generation();
        let layout = edition.prepared().clone();
        let compiles = edition.print_compiles();
        let path = temp.path("export-100.html");
        let first = edition.export_html(&path).unwrap();
        assert_eq!(first.web_scale(), WebScale::Percent100);
        assert!(first.still_owned());
        assert_eq!(fs::read(&path).unwrap().len(), edition.current_web_bytes());
        let html_100 = edition.current_web_html().unwrap().source.clone();
        assert!(edition.set_web_scale(WebScale::Percent150).unwrap());
        assert_eq!(edition.print_compiles(), compiles);
        assert_eq!(edition.layout_generation(), generation);
        assert!(Arc::ptr_eq(&layout, edition.prepared()));
        assert!(edition.export().is_none());
        let html_150 = edition.current_web_html().unwrap().source.clone();
        assert_ne!(html_150, html_100);
        assert!(!edition.set_web_scale(WebScale::Percent150).unwrap());
        assert!(edition.set_web_scale(WebScale::Percent200).unwrap());
        let html_200 = edition.current_web_html().unwrap().source.clone();
        assert_ne!(html_200, html_150);
        assert_ne!(html_200, html_100);
        let path = temp.path("export-200.html");
        let export = edition.export_html(&path).unwrap();
        assert_eq!(export.web_scale(), WebScale::Percent200);
        fs::write(&path, b"changed").unwrap();
        assert!(!export.still_owned());
        assert!(export.browser_handoff().is_err());
        let report = edition.memory_report(4096);
        assert!(report.active_project_bytes > 0);
        assert!(report.active_project_bytes <= report.active_project_limit);
        assert!(report.html_snapshot_bytes > 0);
        assert!(report.html_snapshot_bytes <= report.html_snapshot_limit);
        assert_eq!(report.glyph_cache_bound_bytes, GLYPH_CACHE_BOUND_BYTES);
        assert_eq!(report.tile_cache_bytes, 4096);
        assert_eq!(report.tile_cache_limit, CACHE_BYTES);
        assert!(report.summary().contains("HTML"));
    }

    #[test]
    fn measured_regions_match_same_document_at_two_scales() {
        let mut edition =
            LocalEdition::new(options(chapter_json(), LocalInputFormat::ChapterJson)).unwrap();
        let mut host = crate::host::Host::new();
        let mut compared = 0usize;
        for columns in Columns::ALL {
            if columns == Columns::Two {
                edition.switch_columns(columns).unwrap();
            }
            let project = edition.project();
            let document = &edition.prepared().document;
            let pages = edition.pages();
            for physical in 1..=pages {
                for (scale, first, visible) in [
                    (1.25f32, [0., 0., 256., 256.], [112., 152., 368., 408.]),
                    (2.0f32, [0., 0., 512., 512.], [112., 152., 624., 664.]),
                ] {
                    let full = full_raster(document, physical, scale);
                    let (fw, fh) = full.size();
                    for (kind, bounds) in [("first-screen", first), ("visible", visible)] {
                        let pixels =
                            (bounds[2] - bounds[0]) as u64 * (bounds[3] - bounds[1]) as u64;
                        let view =
                            Viewport::new(f64::from(scale), 1., bounds.map(f64::from)).unwrap();
                        let key = host
                            .submit(&project, physical as i64 - 1, view, pixels)
                            .unwrap();
                        let frame = host.receive(&key).unwrap();
                        assert_eq!(frame.pages, pages);
                        let region = frame.region;
                        assert!(region.x + region.width <= fw);
                        assert!(region.y + region.height <= fh);
                        let stride = region.width as usize * 4;
                        for row in 0..region.height as usize {
                            let actual = &frame.raster.pixels()[row * stride..(row + 1) * stride];
                            let start =
                                ((region.y as usize + row) * fw as usize + region.x as usize) * 4;
                            assert!(
                                actual == &full.pixels()[start..start + stride],
                                "{} cols {} page {} scale {} {} region {:?}",
                                kind,
                                columns.label(),
                                physical,
                                scale,
                                kind,
                                region
                            );
                        }
                        println!(
                            "compare {:?} page_index={} page={}/{} scale={}x {}={:?} pixels={}x{}",
                            columns,
                            physical - 1,
                            physical,
                            pages,
                            scale,
                            kind,
                            (region.x, region.y, region.width, region.height),
                            region.width,
                            region.height
                        );
                        compared += 1;
                    }
                }
            }
        }
        assert!(compared >= 8);
        let stats = host.shutdown();
        assert_eq!(stats.cancellations, 0);
    }

    #[test]
    fn chinese_ui_font_missing_is_an_explicit_diagnostic() {
        check_ui_font_coverage_at(&font_dir(), "1 量一块圆石板上的弦 第一节 弦的中点").unwrap();
        let temp = Temp::new();
        let error = check_ui_font_coverage_at(&temp.0, "").unwrap_err();
        assert!(error.contains("Chinese UI font"), "{error}");
        let missing = check_ui_font_coverage_at(&font_dir(), "打").unwrap_err();
        assert!(missing.contains("missing glyph"), "{missing}");
    }
}
