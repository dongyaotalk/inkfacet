//! Fixed bridge-lesson edition showcase for the desktop viewer.
//!
//! The showcase is deliberately limited to the bundled, image-free
//! `examples/edition/bridge.md`. It parses that source once, keeps a
//! content-level bookmark, compiles one or two print columns on demand, and
//! caches three offline Web editions. No arbitrary Markdown path, image policy
//! or network resource is accepted by this module.

use crate::host::Project;
use inkfacet_content::{
    Block, Bookmark, Document, EmbeddedPng, HtmlEdition, ImagePath, Inline, LayoutMap,
    LayoutProfile, PageLocation, PartKind, RangeError, TextRange, Theme, TypstEdition,
    emit_html_with_pngs, emit_typst_indexed, parse,
};
use inkfacet_import_typst::{
    Document as CompiledDocument, LabelPosition, Options, PageText, compile,
    text_index::SelectionQuad,
    text_query::{PageFragment, Part, Passage, Precision, QueryError, QueryLimits},
};
use std::{
    collections::{BTreeSet, HashMap},
    fmt,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// The only restricted Markdown source compiled by this example.
pub const BRIDGE_SOURCE: &str = include_str!("../../edition/bridge.md");
pub const DEFAULT_NODE: &str = "p-triangle";
pub const DEFAULT_QUOTE: &str = "把半径记成 r";
pub const WEB_VIEWPORT_PX: u32 = 720;
pub const HTML_BUDGET_BYTES: usize = 4 << 20;
pub const SHOWCASE_REVISION: (u64, u64) = (1, 1);
pub const EXPECTED_CONTENT_IDS: usize = 35;
pub const EXPECTED_SECTIONS: usize = 6;
pub const EXPECTED_INLINE_MATH: usize = 18;
pub const EXPECTED_DISPLAY_MATH: usize = 5;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Columns {
    One,
    Two,
}

impl Columns {
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    pub fn profile(self) -> LayoutProfile {
        match self {
            Self::One => LayoutProfile::print_one_column(),
            Self::Two => LayoutProfile::print_two_columns(),
        }
    }

    pub fn expected_bridge_pages(self) -> usize {
        match self {
            Self::One => 5,
            Self::Two => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1 column",
            Self::Two => "2 columns",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebScale {
    Percent100,
    Percent150,
    Percent200,
}

impl WebScale {
    pub const ALL: [Self; 3] = [Self::Percent100, Self::Percent150, Self::Percent200];

    pub fn factor(self) -> f32 {
        match self {
            Self::Percent100 => 1.0,
            Self::Percent150 => 1.5,
            Self::Percent200 => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Percent100 => "100%",
            Self::Percent150 => "150%",
            Self::Percent200 => "200%",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Percent100 => 0,
            Self::Percent150 => 1,
            Self::Percent200 => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureSummary {
    pub content_ids: usize,
    pub sections: usize,
    pub inline_math: usize,
    pub display_math: usize,
    pub figures: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnchorError {
    NoLayout,
    NoBookmark,
    UnknownNode(String),
    InvalidRange,
    Stale,
    Ambiguous,
    Missing,
    Unavailable,
    Limit,
    Cancelled,
    InvalidGeometry,
}

impl fmt::Display for AnchorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLayout => f.write_str("no print layout is loaded"),
            Self::NoBookmark => f.write_str("no bookmark is recorded"),
            Self::UnknownNode(id) => write!(f, "unknown content node {id:?}"),
            Self::InvalidRange => f.write_str("invalid bookmark range or context"),
            Self::Stale => f.write_str("bookmark revision or layout is stale"),
            Self::Ambiguous => f.write_str("equally supported occurrences; no automatic jump"),
            Self::Missing => f.write_str("bookmark node or quote is missing"),
            Self::Unavailable => f.write_str("no reliable text geometry for this range"),
            Self::Limit => f.write_str("text query limit exceeded"),
            Self::Cancelled => f.write_str("text query cancelled"),
            Self::InvalidGeometry => f.write_str("projected page geometry is invalid"),
        }
    }
}

impl std::error::Error for AnchorError {}

impl From<RangeError> for AnchorError {
    fn from(value: RangeError) -> Self {
        match value {
            RangeError::InvalidRange => Self::InvalidRange,
            RangeError::Stale => Self::Stale,
            RangeError::Ambiguous => Self::Ambiguous,
            RangeError::Missing => Self::Missing,
        }
    }
}

impl From<QueryError> for AnchorError {
    fn from(value: QueryError) -> Self {
        match value {
            QueryError::InvalidRange => Self::InvalidRange,
            QueryError::Stale => Self::Stale,
            QueryError::Ambiguous => Self::Ambiguous,
            QueryError::Missing => Self::Missing,
            QueryError::Unavailable => Self::Unavailable,
            QueryError::Limit => Self::Limit,
            QueryError::Cancelled => Self::Cancelled,
            QueryError::InvalidGeometry => Self::InvalidGeometry,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedAnchor {
    pub node_id: String,
    pub quote: String,
    pub range: TextRange,
    pub anchor: String,
    pub page: usize,
    pub point: (f32, f32),
    pub geometry: RangeGeometry,
    pub layout_generation: u64,
    pub columns: Columns,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RangeGeometry {
    pub precision: Precision,
    pub fragments: Vec<FragmentGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FragmentGeometry {
    pub physical: usize,
    pub quad: SelectionQuad,
    pub page_bytes: std::ops::Range<usize>,
    pub clusters: std::ops::Range<usize>,
}

pub struct PreparedEdition {
    file: Arc<GeneratedTypst>,
    pub columns: Columns,
    pub revision: (u64, u64),
    pub generation: u64,
    pub layout: LayoutMap,
    pub pages: usize,
    pub labels: Vec<LabelPosition>,
    page_texts: Vec<PageText>,
    pub typst_source_bytes: usize,
    font_dir: PathBuf,
}

impl PreparedEdition {
    pub(crate) fn page_texts(&self) -> &[PageText] {
        &self.page_texts
    }

    pub fn project(&self) -> Project {
        Project::generated(self.file.clone(), Some(self.font_dir.clone()))
    }

    #[cfg(test)]
    pub fn temp_path(&self) -> &Path {
        self.file.path()
    }

    #[cfg(test)]
    pub fn page_text_count(&self) -> usize {
        self.page_texts.len()
    }
}

pub struct EditionShowcase {
    document: Document,
    summary: FixtureSummary,
    theme: Theme,
    font_dir: PathBuf,
    chapter_font: Vec<u8>,
    revision: (u64, u64),
    parse_count: u64,
    columns: Columns,
    prepared: Option<PreparedEdition>,
    layout_generation: u64,
    print_compiles: u64,
    bookmark: Option<Bookmark>,
    verified: Option<ResolvedAnchor>,
    locate_error: Option<AnchorError>,
    web: [HtmlEdition; 3],
    web_scale: WebScale,
    export: Option<ExportedHtml>,
}

impl EditionShowcase {
    /// Parse and validate the fixed bridge fixture once and build the three
    /// offline Web editions. No print document is compiled yet.
    pub fn new() -> Result<Self, String> {
        let document = parse(BRIDGE_SOURCE)
            .map_err(|error| format!("bundled bridge lesson does not parse: {error}"))?;
        let summary = summarize(&document)?;
        validate_bridge_source(&document, &summary)?;
        let theme = bridge_theme();
        let font_dir = bridge_font_dir();
        let chapter_font = fs::read(font_dir.join("InkFacetChapter.otf"))
            .map_err(|error| format!("could not read InkFacet Chapter font: {error}"))?;
        let web = [
            emit_web(&document, &theme, WebScale::Percent100)?,
            emit_web(&document, &theme, WebScale::Percent150)?,
            emit_web(&document, &theme, WebScale::Percent200)?,
        ];
        for (scale, edition) in WebScale::ALL.into_iter().zip(&web) {
            validate_web_html(&document, edition, scale)?;
        }
        Ok(Self {
            document,
            summary,
            theme,
            font_dir,
            chapter_font,
            revision: SHOWCASE_REVISION,
            parse_count: 1,
            columns: Columns::One,
            prepared: None,
            layout_generation: 0,
            print_compiles: 0,
            bookmark: None,
            verified: None,
            locate_error: None,
            web,
            web_scale: WebScale::Percent100,
            export: None,
        })
    }

    pub fn summary(&self) -> &FixtureSummary {
        &self.summary
    }

    pub fn parse_count(&self) -> u64 {
        self.parse_count
    }

    pub fn columns(&self) -> Columns {
        self.columns
    }

    pub fn layout_generation(&self) -> u64 {
        self.layout_generation
    }

    pub fn print_compiles(&self) -> u64 {
        self.print_compiles
    }

    pub fn prepared(&self) -> Option<&PreparedEdition> {
        self.prepared.as_ref()
    }

    pub fn bookmark(&self) -> Option<&Bookmark> {
        self.bookmark.as_ref()
    }

    pub fn verified(&self) -> Option<&ResolvedAnchor> {
        self.verified.as_ref()
    }

    pub fn locate_error(&self) -> Option<&AnchorError> {
        self.locate_error.as_ref()
    }

    pub fn web_scale(&self) -> WebScale {
        self.web_scale
    }

    pub fn web_html(&self, scale: WebScale) -> &HtmlEdition {
        &self.web[scale.index()]
    }

    pub fn current_web_html(&self) -> &HtmlEdition {
        self.web_html(self.web_scale)
    }

    pub fn web_bytes(&self, scale: WebScale) -> usize {
        self.web_html(scale).source.len()
    }

    pub fn export(&self) -> Option<&ExportedHtml> {
        self.export.as_ref()
    }

    /// Clear any previous export handle before a new attempt so a failed
    /// overwrite refusal cannot leave an active path from an earlier target.
    pub fn clear_export(&mut self) {
        self.export = None;
    }

    /// Stable outline rows (id, title, level) derived from the parsed fixed
    /// bridge document. Page numbers are resolved from the active layout only.
    pub fn outline(&self) -> Vec<(String, String, usize)> {
        self.document
            .sections
            .iter()
            .map(|section| {
                (
                    section.id.as_str().to_string(),
                    section.title.clone(),
                    1usize,
                )
            })
            .collect()
    }

    pub fn label_location(&self, label: &str) -> Option<(usize, (f32, f32))> {
        self.prepared.as_ref().and_then(|prepared| {
            prepared
                .labels
                .iter()
                .find(|position| position.label == label)
                .map(|position| (position.page, position.point))
        })
    }

    /// Compile the initial one-column print layout once. Repeated activation
    /// without `deactivate` reuses the loaded layout.
    pub fn ensure_initial_layout(&mut self) -> Result<Option<ResolvedAnchor>, String> {
        if self.prepared.is_none() {
            let prepared = self.build_layout(Columns::One, self.layout_generation + 1)?;
            self.layout_generation = prepared.generation;
            self.print_compiles += 1;
            self.columns = Columns::One;
            self.prepared = Some(prepared);
            self.verified = None;
            self.locate_error = None;
            if let Err(error) = self.record_default_quote() {
                return Err(error.to_string());
            }
        }
        Ok(self.verified.clone())
    }

    /// Drop every layout-dependent object, its page coordinates and the last
    /// export handle while keeping the parsed document and Web previews.
    pub fn deactivate(&mut self) {
        self.prepared = None;
        self.verified = None;
        self.locate_error = None;
        self.bookmark = None;
        self.export = None;
        self.columns = Columns::One;
        self.web_scale = WebScale::Percent100;
    }

    /// Recompute only when the paper layout really changes. On failure the
    /// previous layout stays intact; on success all old layout data is dropped
    /// before resolving the content-level bookmark against the new map.
    pub fn switch_columns(&mut self, columns: Columns) -> Result<Option<ResolvedAnchor>, String> {
        if self.columns == columns && self.prepared.is_some() {
            return Ok(self.verified.clone());
        }
        let prepared = self.build_layout(columns, self.layout_generation + 1)?;
        self.columns = columns;
        self.layout_generation = prepared.generation;
        self.print_compiles += 1;
        self.prepared = Some(prepared);
        // An export from the old paper layout must never look current.
        self.export = None;
        // These values belong to the old layout. Clear them before resolving.
        self.verified = None;
        self.locate_error = None;
        if self.bookmark.is_none() {
            return match self.record_default_quote() {
                Ok(anchor) => Ok(Some(anchor)),
                Err(_) => Ok(None),
            };
        }
        match self.resolve_with_optional_bookmark(None) {
            Ok(anchor) => Ok(Some(anchor)),
            Err(_) => Ok(None),
        }
    }

    /// Select one of the precomputed Web editions. This never touches the
    /// print layout, its project or the host renderer.
    pub fn set_web_scale(&mut self, scale: WebScale) -> bool {
        if self.web_scale == scale {
            return false;
        }
        self.web_scale = scale;
        // The previous handoff described another Web selection.
        self.export = None;
        true
    }

    pub fn record_default_quote(&mut self) -> Result<ResolvedAnchor, AnchorError> {
        self.record_quote(DEFAULT_NODE, DEFAULT_QUOTE)
    }

    pub fn record_quote(
        &mut self,
        node_id: &str,
        quote: &str,
    ) -> Result<ResolvedAnchor, AnchorError> {
        let bookmark = Bookmark::from_document(&self.document, node_id, quote).map_err(
            |error| match error {
                inkfacet_content::LocateError::UnknownNode { id } => AnchorError::UnknownNode(id),
                inkfacet_content::LocateError::QuoteNotFound { .. }
                | inkfacet_content::LocateError::Missing { .. } => AnchorError::Missing,
                inkfacet_content::LocateError::Ambiguous { .. } => AnchorError::Ambiguous,
            },
        )?;
        self.resolve_with_optional_bookmark(Some(bookmark))
    }

    pub fn resolve_current(&mut self) -> Result<ResolvedAnchor, AnchorError> {
        self.resolve_with_optional_bookmark(None)
    }

    fn resolve_with_optional_bookmark(
        &mut self,
        new_bookmark: Option<Bookmark>,
    ) -> Result<ResolvedAnchor, AnchorError> {
        let outcome = {
            let Some(bookmark) = new_bookmark.as_ref().or(self.bookmark.as_ref()) else {
                return Err(self.record_error(AnchorError::NoBookmark));
            };
            let Some(prepared) = self.prepared.as_ref() else {
                return Err(self.record_error(AnchorError::NoLayout));
            };
            resolve_bookmark_on_with_revision(&self.document, prepared, bookmark, self.revision)
        };
        if let Some(bookmark) = new_bookmark {
            self.bookmark = Some(bookmark);
        }
        match outcome {
            Ok(anchor) => {
                self.verified = Some(anchor.clone());
                self.locate_error = None;
                Ok(anchor)
            }
            Err(error) => Err(self.record_error(error)),
        }
    }

    fn record_error(&mut self, error: AnchorError) -> AnchorError {
        self.verified = None;
        self.locate_error = Some(error.clone());
        error
    }

    fn build_layout(&self, columns: Columns, generation: u64) -> Result<PreparedEdition, String> {
        prepare_document(
            &self.document,
            &self.theme,
            &self.font_dir,
            &self.chapter_font,
            columns,
            self.revision,
            generation,
            Some(columns.expected_bridge_pages()),
            true,
        )
    }

    /// Export exactly the currently selected Web edition to a new file.
    /// Refuses any existing path, directory or symlink and never overwrites.
    pub fn export_html(&mut self, path: &Path) -> Result<ExportedHtml, ExportError> {
        let source = self.current_web_html().source.as_bytes().to_vec();
        let scale = self.web_scale;
        let revision = self.revision;
        let export = write_html_export(path, &source, HTML_BUDGET_BYTES, scale, revision, || {
            self.revision == revision && self.web_scale == scale
        })?;
        self.export = Some(export.clone());
        Ok(export)
    }

    #[cfg(test)]
    fn resolve_bookmark_for_test(
        &mut self,
        bookmark: Bookmark,
        saved: (u64, u64),
    ) -> Result<ResolvedAnchor, AnchorError> {
        let outcome = match self.prepared.as_ref() {
            Some(prepared) => {
                resolve_bookmark_on_with_revision(&self.document, prepared, &bookmark, saved)
            }
            None => Err(AnchorError::NoLayout),
        };
        self.bookmark = Some(bookmark);
        match outcome {
            Ok(anchor) => {
                self.verified = Some(anchor.clone());
                self.locate_error = None;
                Ok(anchor)
            }
            Err(error) => Err(self.record_error(error)),
        }
    }
}

fn bridge_theme() -> Theme {
    Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Chapter".to_string(),
        ..Theme::default()
    }
}

fn bridge_font_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../chapter")
}

fn summarize(document: &Document) -> Result<FixtureSummary, String> {
    let mut summary = FixtureSummary {
        content_ids: 0,
        sections: 0,
        inline_math: 0,
        display_math: 0,
        figures: 0,
    };
    for section in &document.sections {
        summary.sections += 1;
        summary.content_ids += 1;
        for block in &section.blocks {
            summary.content_ids += 1;
            match block {
                Block::Paragraph(paragraph) => {
                    summary.inline_math += inline_math_count(&paragraph.content);
                }
                Block::Note(note) => {
                    summary.inline_math += inline_math_count(&note.content);
                }
                Block::Formula(_) => summary.display_math += 1,
                Block::Figure(_) => summary.figures += 1,
            }
        }
    }
    Ok(summary)
}

fn inline_math_count(content: &[Inline]) -> usize {
    content
        .iter()
        .filter(|inline| matches!(inline, Inline::Math { .. }))
        .count()
}

fn validate_bridge_source(document: &Document, summary: &FixtureSummary) -> Result<(), String> {
    if summary.figures != 0 {
        return Err("bundled bridge lesson contains a Figure; the edition showcase only accepts the image-free bridge lesson".into());
    }
    if summary.sections != EXPECTED_SECTIONS
        || summary.content_ids != EXPECTED_CONTENT_IDS
        || summary.inline_math != EXPECTED_INLINE_MATH
        || summary.display_math != EXPECTED_DISPLAY_MATH
    {
        return Err(format!(
            "bundled bridge lesson changed: {} sections, {} content IDs, {} inline formulas, {} display formulas",
            summary.sections, summary.content_ids, summary.inline_math, summary.display_math
        ));
    }
    let logical = document
        .logical_text(DEFAULT_NODE)
        .ok_or_else(|| format!("bundled bridge lesson lacks {DEFAULT_NODE}"))?;
    let occurrences = logical.text.matches(DEFAULT_QUOTE).count();
    if occurrences != 1 {
        return Err(format!(
            "default showcase quote must occur once in {DEFAULT_NODE}, found {occurrences}"
        ));
    }
    Ok(())
}

fn emit_web(document: &Document, theme: &Theme, scale: WebScale) -> Result<HtmlEdition, String> {
    let scaled = theme
        .scaled(scale.factor())
        .map_err(|error| format!("Web {}% theme failed: {error}", scale.label()))?;
    let images: HashMap<ImagePath, EmbeddedPng> = HashMap::new();
    emit_html_with_pngs(
        document,
        &scaled,
        &LayoutProfile::web(WEB_VIEWPORT_PX),
        &images,
        HTML_BUDGET_BYTES,
    )
    .map_err(|error| format!("Web {}% HTML failed: {error}", scale.label()))
}

fn validate_web_html(
    document: &Document,
    edition: &HtmlEdition,
    scale: WebScale,
) -> Result<(), String> {
    let html = &edition.source;
    if html.len() > HTML_BUDGET_BYTES {
        return Err(format!(
            "Web {}% HTML exceeds the {} byte budget: {} bytes",
            scale.label(),
            HTML_BUDGET_BYTES,
            html.len()
        ));
    }
    if !html.starts_with("<!doctype html>\n<html lang=\"zh-CN\">") {
        return Err("Web HTML lacks the expected document frame".into());
    }
    for forbidden in [
        "<img",
        "<script",
        "<svg",
        "data:image",
        "http://",
        "https://",
        "@font-face",
        "url(",
    ] {
        if html.contains(forbidden) {
            return Err(format!(
                "Web HTML contains forbidden remote or active content: {forbidden}"
            ));
        }
    }
    if !html.contains("max-width: 720px")
        || !html.contains("font-family: \"InkFacet Chapter\"")
        || !html.contains("#172d38")
        || !html.contains("#9b432d")
    {
        return Err(format!(
            "Web {}% HTML lacks the expected offline theme",
            scale.label()
        ));
    }
    let ids: BTreeSet<&str> = html
        .split(" id=\"")
        .skip(1)
        .filter_map(|tail| tail.split('"').next())
        .collect();
    if ids.len() != EXPECTED_CONTENT_IDS + EXPECTED_SECTIONS {
        return Err(format!(
            "Web {}% HTML has {} element IDs, expected {}",
            scale.label(),
            ids.len(),
            EXPECTED_CONTENT_IDS + EXPECTED_SECTIONS
        ));
    }
    for section in &document.sections {
        let section_id = section.id.as_str();
        let heading_id = format!("_if_heading_{section_id}");
        if !ids.contains(section_id) || !ids.contains(heading_id.as_str()) {
            return Err(format!("Web HTML lacks section IDs for {section_id}"));
        }
        if !html.contains(&format!("data-content-id=\"{section_id}\"")) {
            return Err(format!("Web HTML lacks section content ID {section_id}"));
        }
        for block in &section.blocks {
            let block_id = block.id().as_str();
            if !ids.contains(block_id) || !html.contains(&format!("data-content-id=\"{block_id}\""))
            {
                return Err(format!("Web HTML lacks content ID {block_id}"));
            }
        }
    }
    if html.matches("<section id=\"").count() != EXPECTED_SECTIONS
        || html.matches("data-content-id=\"").count() != EXPECTED_CONTENT_IDS
        || html.matches("<math display=\"inline\"").count() != EXPECTED_INLINE_MATH
        || html.matches("<math display=\"block\"").count() != EXPECTED_DISPLAY_MATH
        || html.matches("<span class=\"formula-alt\">").count() != EXPECTED_DISPLAY_MATH
    {
        return Err(format!(
            "Web {}% HTML counts do not match the bridge fixture",
            scale.label()
        ));
    }
    if edition.layout.nodes.len() != EXPECTED_CONTENT_IDS
        || edition
            .layout
            .nodes
            .iter()
            .any(|node| node.page_location.is_some())
    {
        return Err(format!(
            "Web {}% layout map is not semantic-only",
            scale.label()
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn prepare_document(
    document: &Document,
    theme: &Theme,
    font_dir: &Path,
    chapter_font: &[u8],
    columns: Columns,
    revision: (u64, u64),
    generation: u64,
    expected_pages: Option<usize>,
    require_bridge_fonts: bool,
) -> Result<PreparedEdition, String> {
    let summary = summarize(document)?;
    if summary.figures != 0 {
        return Err(
            "the edition showcase refuses Figure blocks; only the bundled image-free bridge lesson is supported"
                .into(),
        );
    }
    let edition: TypstEdition = emit_typst_indexed(document, theme, &columns.profile())
        .map_err(|error| format!("Typst emission failed: {error}"))?;
    let typst_source_bytes = edition.source.len();
    let generated = GeneratedTypst::create(&edition.source)?;
    let mut compiled = compile_generated(&generated, font_dir)?;
    if !compiled.warnings.is_empty() {
        return Err(format!(
            "bridge edition compile produced warnings: {:?}",
            compiled.warnings
        ));
    }
    let pages = compiled.pages();
    if let Some(expected) = expected_pages
        && pages != expected
    {
        return Err(format!(
            "bridge layout {} produced {pages} pages, expected {expected}",
            columns.label()
        ));
    }
    compiled = compiled.with_revision(revision);
    let labels = compiled.label_positions();
    let expected_ids: BTreeSet<String> = document
        .sections
        .iter()
        .flat_map(|section| {
            std::iter::once(section.id.as_str().to_string()).chain(
                section
                    .blocks
                    .iter()
                    .map(|block| block.id().as_str().to_string()),
            )
        })
        .collect();
    let label_ids: BTreeSet<String> = labels.iter().map(|label| label.label.clone()).collect();
    if label_ids != expected_ids || labels.len() != expected_ids.len() {
        return Err(format!(
            "bridge layout {} labels do not match the stable content IDs",
            columns.label()
        ));
    }
    for label in &labels {
        if label.page == 0
            || label.page > pages
            || !label.point.0.is_finite()
            || !label.point.1.is_finite()
            || label.point.0 < 0.0
            || label.point.0 > 420.0
            || label.point.1 < 0.0
            || label.point.1 > 595.0
        {
            return Err(format!("label {} has invalid page geometry", label.label));
        }
    }
    let layout = edition
        .layout
        .with_page_locations(labels.iter().map(|label| {
            (
                label.label.as_str(),
                PageLocation {
                    page: label.page,
                    point_pt: label.point,
                },
            )
        }));
    for label in &labels {
        let node = layout
            .node(&label.label)
            .ok_or_else(|| format!("layout map lacks {}", label.label))?;
        if node.page_location
            != Some(PageLocation {
                page: label.page,
                point_pt: label.point,
            })
        {
            return Err(format!(
                "layout map lost the page location for {}",
                label.label
            ));
        }
    }
    let mut page_texts = Vec::with_capacity(pages);
    for page in 1..=pages {
        let imported = compiled
            .import(page, Default::default())
            .map_err(|error| format!("page {page} import failed: {error}"))?;
        if imported.scene.size != (420.0, 595.0) {
            return Err(format!("page {page} size is not 420 x 595 pt"));
        }
        if !imported
            .scene
            .fonts
            .iter()
            .any(|font| font.bytes.as_slice() == chapter_font)
        {
            return Err(format!(
                "page {page} does not cover InkFacet Chapter font bytes"
            ));
        }
        if require_bridge_fonts {
            let has_math = columns == Columns::Two || page != pages;
            let expected_fonts = if has_math { 2 } else { 1 };
            if imported.scene.fonts.len() != expected_fonts {
                return Err(format!(
                    "page {page} has {} fonts, expected {expected_fonts}",
                    imported.scene.fonts.len()
                ));
            }
        }
        page_texts.push(
            compiled
                .page_text(page)
                .map_err(|error| format!("page {page} text index failed: {error}"))?,
        );
    }
    Ok(PreparedEdition {
        file: generated,
        columns,
        revision,
        generation,
        layout,
        pages,
        labels,
        page_texts,
        typst_source_bytes,
        font_dir: font_dir.to_path_buf(),
    })
}

fn compile_generated(
    generated: &GeneratedTypst,
    font_dir: &Path,
) -> Result<CompiledDocument, String> {
    compile(
        generated.path(),
        &Options {
            font_dir: Some(font_dir.to_path_buf()),
            ..Default::default()
        },
    )
    .map_err(|error| format!("bridge Typst compile failed: {error}"))
}

#[cfg(test)]
fn resolve_bookmark_on(
    document: &Document,
    prepared: &PreparedEdition,
    bookmark: &Bookmark,
) -> Result<ResolvedAnchor, AnchorError> {
    resolve_bookmark_on_with_revision(document, prepared, bookmark, prepared.revision)
}

fn resolve_bookmark_on_with_revision(
    document: &Document,
    prepared: &PreparedEdition,
    bookmark: &Bookmark,
    saved: (u64, u64),
) -> Result<ResolvedAnchor, AnchorError> {
    let located = bookmark
        .resolve_strict(&prepared.layout, saved, prepared.revision)
        .map_err(AnchorError::from)?;
    let logical = document
        .logical_text(located.node_id.as_str())
        .ok_or_else(|| AnchorError::UnknownNode(located.node_id.as_str().to_string()))?;
    if logical.text.get(located.range.start..located.range.end) != Some(bookmark.quote.as_str()) {
        return Err(AnchorError::Unavailable);
    }
    let geometry = project_range(document, prepared, located.node_id.as_str(), located.range)?;
    let first = geometry.fragments[0].quad.top_left;
    Ok(ResolvedAnchor {
        node_id: located.node_id.as_str().to_string(),
        quote: bookmark.quote.clone(),
        range: located.range,
        anchor: located.anchor,
        page: geometry.fragments[0].physical,
        point: first,
        geometry,
        layout_generation: prepared.generation,
        columns: prepared.columns,
    })
}

fn project_range(
    document: &Document,
    prepared: &PreparedEdition,
    node_id: &str,
    range: TextRange,
) -> Result<RangeGeometry, AnchorError> {
    if range.is_empty() {
        return Err(AnchorError::InvalidRange);
    }
    let logical = document
        .logical_text(node_id)
        .ok_or_else(|| AnchorError::UnknownNode(node_id.to_string()))?;
    if logical.text.get(range.start..range.end).is_none() {
        return Err(AnchorError::InvalidRange);
    }
    let parts: Vec<Part> = logical
        .parts
        .iter()
        .map(|part| {
            let range = part.range.start..part.range.end;
            match part.kind {
                PartKind::Math => Part::Atomic(range),
                PartKind::Text | PartKind::Link => Part::Plain(range),
            }
        })
        .collect();
    let passage = Passage {
        revision: prepared.revision,
        label: node_id,
        text: &logical.text,
        parts: &parts,
    };
    let projection = passage
        .project(
            &prepared.page_texts,
            range.start..range.end,
            QueryLimits::default(),
        )
        .map_err(AnchorError::from)?;
    if projection.fragments.is_empty() {
        return Err(AnchorError::InvalidGeometry);
    }
    let mut fragments = Vec::with_capacity(projection.fragments.len());
    for fragment in &projection.fragments {
        fragments.push(validate_fragment(&prepared.page_texts, fragment)?);
    }
    Ok(RangeGeometry {
        precision: projection.precision,
        fragments,
    })
}

fn validate_fragment(
    page_texts: &[PageText],
    fragment: &PageFragment,
) -> Result<FragmentGeometry, AnchorError> {
    let Some(page) = fragment
        .physical
        .checked_sub(1)
        .and_then(|index| page_texts.get(index))
    else {
        return Err(AnchorError::InvalidGeometry);
    };
    if !fragment.belongs_to(page) {
        return Err(AnchorError::Stale);
    }
    let bounds = fragment.quad.bounds();
    let (width, height) = page.size_pt();
    let finite = [bounds.min.0, bounds.min.1, bounds.max.0, bounds.max.1]
        .into_iter()
        .all(f32::is_finite);
    if !finite
        || bounds.min.0 < -0.01
        || bounds.min.1 < -0.01
        || bounds.max.0 > width + 0.01
        || bounds.max.1 > height + 0.01
        || bounds.max.0 <= bounds.min.0
        || bounds.max.1 <= bounds.min.1
    {
        return Err(AnchorError::InvalidGeometry);
    }
    Ok(FragmentGeometry {
        physical: fragment.physical,
        quad: fragment.quad,
        page_bytes: fragment.page_bytes.clone(),
        clusters: fragment.clusters.clone(),
    })
}

#[derive(Debug)]
pub struct GeneratedTypst {
    temp: TempSource,
}

impl GeneratedTypst {
    pub(crate) fn create(source: &str) -> Result<Arc<Self>, String> {
        let temp = TempSource::create(source)?;
        Ok(Arc::new(Self { temp }))
    }

    pub fn path(&self) -> &Path {
        &self.temp.file
    }

    pub(crate) fn path_buf(&self) -> &PathBuf {
        &self.temp.file
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileIdentity {
    #[cfg(unix)]
    Unix {
        device: u64,
        inode: u64,
        length: u64,
        modified: i64,
        modified_nanos: i64,
        changed: i64,
        changed_nanos: i64,
    },
    #[cfg(not(unix))]
    Other {
        length: u64,
        modified: Option<(u64, u32)>,
        created: Option<(u64, u32)>,
    },
}

fn file_identity(metadata: &fs::Metadata) -> FileIdentity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        FileIdentity::Unix {
            device: metadata.dev(),
            inode: metadata.ino(),
            length: metadata.len(),
            modified: metadata.mtime(),
            modified_nanos: metadata.mtime_nsec(),
            changed: metadata.ctime(),
            changed_nanos: metadata.ctime_nsec(),
        }
    }
    #[cfg(not(unix))]
    {
        let timestamp = |value: std::io::Result<std::time::SystemTime>| {
            value
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| (duration.as_secs(), duration.subsec_nanos()))
        };
        FileIdentity::Other {
            length: metadata.len(),
            modified: timestamp(metadata.modified()),
            created: timestamp(metadata.created()),
        }
    }
}

struct TempSource {
    root: PathBuf,
    file: PathBuf,
    identity: FileIdentity,
}

impl fmt::Debug for TempSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TempSource")
            .field("root", &self.root)
            .field("file", &self.file)
            .finish()
    }
}

impl TempSource {
    fn create(source: &str) -> Result<Self, String> {
        Self::create_in(&std::env::temp_dir(), source)
    }

    fn create_in(base: &Path, source: &str) -> Result<Self, String> {
        let pid = std::process::id();
        let mut last = None;
        for _ in 0..64 {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("inkfacet-viewer-{pid}-{sequence}"));
            match Self::create_with_root(&root, source) {
                Ok(temp) => return Ok(temp),
                Err(CreateTempError::AlreadyExists) => {
                    last = Some("temporary directory collision".to_string());
                }
                Err(CreateTempError::Io(error)) => return Err(error),
            }
        }
        Err(format!(
            "could not allocate an exclusive temporary Typst directory: {}",
            last.unwrap_or_else(|| "collision".into())
        ))
    }

    fn create_with_root(root: &Path, source: &str) -> Result<Self, CreateTempError> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(root) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(CreateTempError::AlreadyExists);
            }
            Err(error) => {
                return Err(CreateTempError::Io(format!(
                    "could not create temporary Typst directory: {error}"
                )));
            }
        }
        let file = root.join("edition.typ");
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut handle = match options.open(&file) {
            Ok(handle) => handle,
            Err(error) => {
                let _ = fs::remove_dir(root);
                return Err(CreateTempError::Io(format!(
                    "could not create the exclusive generated Typst source: {error}"
                )));
            }
        };
        let metadata = match handle.metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                drop(handle);
                let _ = fs::remove_file(&file);
                let _ = fs::remove_dir(root);
                return Err(CreateTempError::Io(format!(
                    "could not inspect generated Typst source: {error}"
                )));
            }
        };
        let opened_identity = file_identity(&metadata);
        if let Err(error) = handle
            .write_all(source.as_bytes())
            .and_then(|_| handle.sync_all())
        {
            let current_identity = handle
                .metadata()
                .map(|metadata| file_identity(&metadata))
                .unwrap_or(opened_identity);
            drop(handle);
            let _ = remove_owned_file(&file, current_identity);
            let _ = fs::remove_dir(root);
            return Err(CreateTempError::Io(format!(
                "could not write generated Typst source: {error}"
            )));
        }
        let identity = match handle.metadata() {
            Ok(metadata) => file_identity(&metadata),
            Err(error) => {
                let current_identity = opened_identity;
                drop(handle);
                let _ = remove_owned_file(&file, current_identity);
                let _ = fs::remove_dir(root);
                return Err(CreateTempError::Io(format!(
                    "could not recheck generated Typst source: {error}"
                )));
            }
        };
        drop(handle);
        Ok(Self {
            root: root.to_path_buf(),
            file,
            identity,
        })
    }
}

#[derive(Debug)]
enum CreateTempError {
    AlreadyExists,
    Io(String),
}

impl Drop for TempSource {
    fn drop(&mut self) {
        let _ = remove_owned_file(&self.file, self.identity);
        // Never recursive: a foreign file added to the directory survives.
        let _ = fs::remove_dir(&self.root);
    }
}

fn remove_owned_file(path: &Path, identity: FileIdentity) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() || file_identity(&metadata) != identity {
                return Ok(false);
            }
            match fs::remove_file(path) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error.to_string()),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportError {
    EmptyPath,
    AlreadyExists,
    Budget { bytes: usize, limit: usize },
    SourceChanged,
    OwnershipChanged,
    Io(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPath => f.write_str("export path is empty"),
            Self::AlreadyExists => f.write_str("export path already exists or is a symlink"),
            Self::Budget { bytes, limit } => {
                write!(
                    f,
                    "HTML export is {bytes} bytes, over the {limit} byte budget"
                )
            }
            Self::SourceChanged => f.write_str("the Web edition changed during export"),
            Self::OwnershipChanged => {
                f.write_str("the exported file was moved or replaced before handoff")
            }
            Self::Io(error) => write!(f, "HTML export failed: {error}"),
        }
    }
}

impl std::error::Error for ExportError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedHtml {
    path: PathBuf,
    bytes: usize,
    web_scale: WebScale,
    revision: (u64, u64),
    identity: FileIdentity,
    content: u64,
}

pub(crate) fn write_html_export(
    path: &Path,
    source: &[u8],
    max_bytes: usize,
    web_scale: WebScale,
    revision: (u64, u64),
    before_finish: impl FnOnce() -> bool,
) -> Result<ExportedHtml, ExportError> {
    if path.file_name().is_none() {
        return Err(ExportError::EmptyPath);
    }
    if source.len() > max_bytes {
        return Err(ExportError::Budget {
            bytes: source.len(),
            limit: max_bytes,
        });
    }
    let content = content_digest(source);
    let identity = write_export_file_with(path, source, max_bytes, before_finish)?;
    Ok(ExportedHtml {
        path: path.to_path_buf(),
        bytes: source.len(),
        web_scale,
        revision,
        identity,
        content,
    })
}

fn content_digest(bytes: &[u8]) -> u64 {
    let mut digest = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        digest ^= u64::from(*byte);
        digest = digest.wrapping_mul(0x0000_0100_0000_01b3);
    }
    digest
}

impl ExportedHtml {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn web_scale(&self) -> WebScale {
        self.web_scale
    }

    pub fn revision(&self) -> (u64, u64) {
        self.revision
    }

    pub fn copy_text(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    pub fn still_owned(&self) -> bool {
        match fs::symlink_metadata(&self.path) {
            Ok(metadata)
                if metadata.file_type().is_file() && metadata.len() == self.bytes as u64 =>
            {
                if file_identity(&metadata) != self.identity {
                    return false;
                }
            }
            _ => return false,
        }
        fs::read(&self.path)
            .map(|bytes| bytes.len() == self.bytes && content_digest(&bytes) == self.content)
            .unwrap_or(false)
    }

    pub fn browser_handoff(&self) -> Result<BrowserHandoff, HandoffError> {
        if !self.still_owned() {
            return Err(HandoffError::NotOwned);
        }
        Ok(BrowserHandoff {
            program: browser_program().to_string(),
            argument: self.path.clone(),
        })
    }

    pub fn open_in_browser(&self) -> Result<(), HandoffError> {
        let handoff = self.browser_handoff()?;
        Command::new(handoff.program())
            .arg(handoff.argument())
            .spawn()
            .map(|_| ())
            .map_err(|error| HandoffError::Spawn(error.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserHandoff {
    program: String,
    argument: PathBuf,
}

impl BrowserHandoff {
    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn argument(&self) -> &Path {
        &self.argument
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandoffError {
    NotOwned,
    Spawn(String),
}

impl fmt::Display for HandoffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOwned => {
                f.write_str("export file is missing, moved or replaced; export again")
            }
            Self::Spawn(error) => write!(f, "could not open the default browser: {error}"),
        }
    }
}

impl std::error::Error for HandoffError {}

#[cfg(target_os = "macos")]
pub(crate) fn browser_program() -> &'static str {
    "open"
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn browser_program() -> &'static str {
    "xdg-open"
}

#[cfg(windows)]
pub(crate) fn browser_program() -> &'static str {
    "explorer.exe"
}

fn write_export_file_with(
    path: &Path,
    bytes: &[u8],
    max_bytes: usize,
    before_finish: impl FnOnce() -> bool,
) -> Result<FileIdentity, ExportError> {
    if bytes.len() > max_bytes {
        return Err(ExportError::Budget {
            bytes: bytes.len(),
            limit: max_bytes,
        });
    }
    match fs::symlink_metadata(path) {
        Ok(_) => return Err(ExportError::AlreadyExists),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(ExportError::Io(format!(
                "could not inspect {}: {error}",
                path.display()
            )));
        }
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut handle = match options.open(path) {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(ExportError::AlreadyExists);
        }
        Err(error) => {
            return Err(ExportError::Io(format!(
                "could not create {}: {error}",
                path.display()
            )));
        }
    };
    let opened_identity = match handle.metadata() {
        Ok(metadata) if metadata.file_type().is_file() => file_identity(&metadata),
        Ok(_) => {
            drop(handle);
            return Err(ExportError::Io(
                "export target is not a regular file".into(),
            ));
        }
        Err(error) => {
            drop(handle);
            return Err(ExportError::Io(format!(
                "could not inspect exported file: {error}"
            )));
        }
    };
    let result = (|| -> Result<(), ExportError> {
        handle
            .write_all(bytes)
            .map_err(|error| ExportError::Io(format!("write failed: {error}")))?;
        handle
            .sync_all()
            .map_err(|error| ExportError::Io(format!("sync failed: {error}")))?;
        if !before_finish() {
            return Err(ExportError::SourceChanged);
        }
        Ok(())
    })();
    if let Err(error) = result {
        let current_identity = handle
            .metadata()
            .map(|metadata| file_identity(&metadata))
            .unwrap_or(opened_identity);
        drop(handle);
        return Err(cleanup_failed_export(path, current_identity, error));
    }
    let identity = match handle.metadata() {
        Ok(metadata) if metadata.file_type().is_file() => file_identity(&metadata),
        Ok(_) => {
            drop(handle);
            return Err(ExportError::OwnershipChanged);
        }
        Err(error) => {
            drop(handle);
            return Err(ExportError::Io(format!(
                "could not recheck exported file: {error}"
            )));
        }
    };
    drop(handle);
    let current = fs::symlink_metadata(path)
        .map_err(|error| ExportError::Io(format!("could not recheck exported file: {error}")))?;
    if !current.file_type().is_file() || file_identity(&current) != identity {
        return Err(ExportError::OwnershipChanged);
    }
    Ok(identity)
}

fn cleanup_failed_export(path: &Path, identity: FileIdentity, error: ExportError) -> ExportError {
    match remove_owned_file(path, identity) {
        Ok(_) => error,
        Err(cleanup) => ExportError::Io(format!("{error}; cleanup failed: {cleanup}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Host;
    use crate::viewport::Viewport;
    use inkfacet_content::{ContentId, TextRange};

    const REPEATED: &str =
        "## 第一节 弦长 {#sec}\n\n圆心先求半弦长，半径先求半弦长，再求弦长。 {#p-close}";
    const QUOTE: &str = "先求半弦长";
    static TEST_DIR: AtomicU64 = AtomicU64::new(0);

    fn temp_test_dir(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "inkfacet-edition-{label}-{}-{}",
            std::process::id(),
            TEST_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    fn cleanup_dir(path: &Path) {
        let _ = fs::remove_dir_all(path);
    }

    fn font_bytes() -> Vec<u8> {
        fs::read(bridge_font_dir().join("InkFacetChapter.otf")).unwrap()
    }

    fn synthetic_prepared(
        source: &str,
        columns: Columns,
        revision: (u64, u64),
        generation: u64,
    ) -> (Document, PreparedEdition) {
        let document = parse(source).unwrap();
        let font = font_bytes();
        let prepared = prepare_document(
            &document,
            &bridge_theme(),
            &bridge_font_dir(),
            &font,
            columns,
            revision,
            generation,
            None,
            false,
        )
        .unwrap();
        (document, prepared)
    }

    #[test]
    fn bridge_fixture_counts_and_web_scales_are_stable() {
        let showcase = EditionShowcase::new().unwrap();
        assert_eq!(showcase.parse_count(), 1);
        assert_eq!(
            showcase.summary(),
            &FixtureSummary {
                content_ids: 35,
                sections: 6,
                inline_math: 18,
                display_math: 5,
                figures: 0,
            }
        );
        let mut ids = None;
        for (scale, body_size, heading_size) in [
            (WebScale::Percent100, "12pt", "20pt"),
            (WebScale::Percent150, "18pt", "30pt"),
            (WebScale::Percent200, "24pt", "40pt"),
        ] {
            let html = showcase.web_html(scale);
            assert!(html.source.len() <= HTML_BUDGET_BYTES);
            validate_web_html(&showcase.document, html, scale).unwrap();
            assert!(html.source.contains(&format!("font-size: {body_size}")));
            assert!(html.source.contains(&format!("font-size: {heading_size}")));
            let current: std::collections::BTreeSet<&str> = html
                .source
                .split(" id=\"")
                .skip(1)
                .filter_map(|tail| tail.split('"').next())
                .collect();
            if let Some(first) = &ids {
                assert_eq!(first, &current);
            } else {
                ids = Some(current);
            }
        }
        assert_ne!(
            showcase.web_html(WebScale::Percent100).source,
            showcase.web_html(WebScale::Percent150).source
        );
        assert_ne!(
            showcase.web_html(WebScale::Percent150).source,
            showcase.web_html(WebScale::Percent200).source
        );
    }

    #[test]
    fn bridge_layout_switches_resolve_geometry_and_discard_old_state() {
        let mut showcase = EditionShowcase::new().unwrap();
        let first = showcase.ensure_initial_layout().unwrap().unwrap();
        assert_eq!(showcase.parse_count(), 1);
        assert_eq!(showcase.columns(), Columns::One);
        assert_eq!(showcase.print_compiles(), 1);
        assert_eq!(showcase.layout_generation(), 1);
        assert_eq!(showcase.prepared().unwrap().pages, 5);
        assert_eq!(showcase.prepared().unwrap().labels.len(), 35);
        assert_eq!(showcase.prepared().unwrap().page_text_count(), 5);
        assert_eq!(first.node_id, DEFAULT_NODE);
        assert_eq!(first.quote, DEFAULT_QUOTE);
        assert_eq!(first.columns, Columns::One);
        assert_eq!(first.layout_generation, 1);
        assert_eq!(first.geometry.precision, Precision::Exact);
        assert!(!first.geometry.fragments.is_empty());
        assert_eq!(showcase.locate_error(), None);
        let old_temp = showcase.prepared().unwrap().temp_path().to_path_buf();
        let old_root = old_temp.parent().unwrap().to_path_buf();
        assert!(old_temp.is_file());
        let old_fragments = first.geometry.fragments.clone();
        let old_point = first.point;
        let old_generation = first.layout_generation;

        let second = showcase
            .switch_columns(Columns::Two)
            .unwrap()
            .unwrap_or_else(|| {
                panic!(
                    "two-column resolution failed: {:?}",
                    showcase.locate_error()
                )
            });
        assert_eq!(showcase.columns(), Columns::Two);
        assert_eq!(showcase.print_compiles(), 2);
        assert_eq!(showcase.layout_generation(), 2);
        assert_eq!(second.columns, Columns::Two);
        assert_eq!(second.node_id, DEFAULT_NODE);
        assert_eq!(second.quote, DEFAULT_QUOTE);
        assert_eq!(second.range, first.range);
        assert_eq!(second.layout_generation, 2);
        assert_ne!(second.layout_generation, old_generation);
        assert_ne!(second.geometry.fragments, old_fragments);
        assert_ne!(second.point, old_point);
        assert_eq!(showcase.verified().unwrap(), &second);
        assert_eq!(showcase.prepared().unwrap().pages, 4);
        assert_eq!(showcase.prepared().unwrap().labels.len(), 35);
        assert_eq!(showcase.prepared().unwrap().page_text_count(), 4);
        assert_eq!(showcase.locate_error(), None);
        assert!(!old_temp.exists(), "old generated source was not dropped");
        assert!(!old_root.exists(), "old temp directory was not dropped");
        let new_temp = showcase.prepared().unwrap().temp_path().to_path_buf();
        assert_ne!(new_temp, old_temp);
        assert!(new_temp.is_file());

        let back = showcase.switch_columns(Columns::One).unwrap().unwrap();
        assert_eq!(showcase.columns(), Columns::One);
        assert_eq!(showcase.print_compiles(), 3);
        assert_eq!(showcase.layout_generation(), 3);
        assert_eq!(back.geometry.fragments, old_fragments);
        assert_eq!(back.point, old_point);
        assert_eq!(showcase.prepared().unwrap().pages, 5);
        assert!(!new_temp.exists());
        assert!(showcase.prepared().unwrap().temp_path().is_file());
    }

    #[test]
    fn web_scale_selection_never_compiles_or_replaces_print_layout() {
        let mut showcase = EditionShowcase::new().unwrap();
        let anchor = showcase.ensure_initial_layout().unwrap().unwrap();
        let generation = showcase.layout_generation();
        let compiles = showcase.print_compiles();
        let prepared_temp = showcase.prepared().unwrap().temp_path().to_path_buf();
        let project = showcase.prepared().unwrap().project();
        for scale in [
            WebScale::Percent150,
            WebScale::Percent200,
            WebScale::Percent100,
        ] {
            assert!(showcase.set_web_scale(scale));
            assert_eq!(showcase.web_scale(), scale);
            assert_eq!(showcase.layout_generation(), generation);
            assert_eq!(showcase.print_compiles(), compiles);
            assert_eq!(showcase.prepared().unwrap().temp_path(), prepared_temp);
            assert_eq!(showcase.prepared().unwrap().project(), project);
            assert_eq!(showcase.verified(), Some(&anchor));
            assert_eq!(showcase.current_web_html().layout.nodes.len(), 35);
            assert!(!showcase.set_web_scale(scale));
        }
    }

    #[test]
    fn strict_bookmark_second_occurrence_insertion_and_stale_are_explicit() {
        let (document, prepared) = synthetic_prepared(REPEATED, Columns::One, SHOWCASE_REVISION, 1);
        let logical = document.logical_text("p-close").unwrap();
        let first = Bookmark::from_document(&document, "p-close", QUOTE).unwrap();
        let second_start = logical.text.rfind(QUOTE).unwrap();
        let second_range = TextRange::new(second_start, second_start + QUOTE.len());
        let second = Bookmark::from_range(&document, "p-close", second_range).unwrap();
        assert_ne!(second.range, first.range);
        let resolved_first = resolve_bookmark_on(&document, &prepared, &first).unwrap();
        let resolved_second = resolve_bookmark_on(&document, &prepared, &second).unwrap();
        assert_eq!(resolved_second.range, second_range);
        assert_eq!(resolved_second.quote, QUOTE);
        assert!(!resolved_second.geometry.fragments.is_empty());
        assert_ne!(
            resolved_first.geometry.fragments[0].quad,
            resolved_second.geometry.fragments[0].quad
        );

        let edited_source = REPEATED.replace("圆心", "弦长先求半弦长，圆心");
        let (edited_document, edited_prepared) =
            synthetic_prepared(&edited_source, Columns::One, (1, 2), 2);
        let edited_logical = edited_document.logical_text("p-close").unwrap();
        let expected_start = edited_logical.text.rfind(QUOTE).unwrap();
        let after_insert = resolve_bookmark_on_with_revision(
            &edited_document,
            &edited_prepared,
            &second,
            SHOWCASE_REVISION,
        )
        .unwrap();
        assert_eq!(
            after_insert.range,
            TextRange::new(expected_start, expected_start + QUOTE.len())
        );
        assert_ne!(after_insert.range, second_range);
        assert_ne!(
            after_insert.layout_generation,
            resolved_second.layout_generation
        );
        assert!(!after_insert.geometry.fragments.is_empty());
        assert_eq!(
            resolve_bookmark_on_with_revision(&edited_document, &edited_prepared, &second, (2, 1),),
            Err(AnchorError::Stale)
        );
        let missing_quote = "不存在的引文";
        let missing = Bookmark {
            node_id: second.node_id.clone(),
            quote: missing_quote.into(),
            range: TextRange::new(0, missing_quote.len()),
            prefix: String::new(),
            suffix: String::new(),
        };
        assert_eq!(
            resolve_bookmark_on_with_revision(
                &edited_document,
                &edited_prepared,
                &missing,
                SHOWCASE_REVISION,
            ),
            Err(AnchorError::Missing)
        );
    }

    #[test]
    fn tied_context_and_partial_formula_are_rejected_without_jumping() {
        let phrase = format!("{}{}{}", "弦".repeat(25), QUOTE, "长".repeat(25));
        let source = format!("## 弦 {{#sec}}\n\n{phrase}{phrase} {{#p}}");
        let (document, prepared) = synthetic_prepared(&source, Columns::One, (1, 2), 1);
        let bookmark = Bookmark::from_document(&document, "p", QUOTE).unwrap();
        assert_eq!(
            resolve_bookmark_on_with_revision(&document, &prepared, &bookmark, (1, 1),),
            Err(AnchorError::Ambiguous)
        );

        let mut showcase = EditionShowcase::new().unwrap();
        showcase.ensure_initial_layout().unwrap();
        let ambiguous = Bookmark {
            node_id: ContentId::new("p-triangle").unwrap(),
            quote: "r".into(),
            range: TextRange::new(0, 1),
            prefix: String::new(),
            suffix: String::new(),
        };
        let previous = showcase.verified().unwrap().clone();
        assert_eq!(
            showcase.resolve_bookmark_for_test(ambiguous, (1, 0)),
            Err(AnchorError::Ambiguous)
        );
        assert_eq!(showcase.verified(), None);
        assert_eq!(showcase.locate_error(), Some(&AnchorError::Ambiguous));
        assert_ne!(showcase.verified(), Some(&previous));

        let whole = showcase.record_quote("p-triangle", "r 减 h").unwrap();
        assert_eq!(whole.node_id, "p-triangle");
        assert_eq!(whole.quote, "r 减 h");
        assert!(!whole.geometry.fragments.is_empty());
        assert_eq!(whole.geometry.precision, Precision::Exact);

        assert_eq!(
            showcase.record_quote("p-triangle", "r 减"),
            Err(AnchorError::Unavailable)
        );
        assert_eq!(showcase.verified(), None);
        assert_eq!(showcase.locate_error(), Some(&AnchorError::Unavailable));
        assert_eq!(
            showcase.record_quote("p-triangle", "不存在的句子"),
            Err(AnchorError::Missing)
        );
        assert_eq!(
            showcase.record_quote("p-missing", QUOTE),
            Err(AnchorError::UnknownNode("p-missing".into()))
        );
        let restored = showcase.record_default_quote().unwrap();
        assert_eq!(restored.quote, DEFAULT_QUOTE);
        assert!(showcase.verified().is_some());
        assert_eq!(showcase.locate_error(), None);
    }

    #[test]
    fn bridge_formula_atomic_projection_uses_indexed_typst() {
        let mut showcase = EditionShowcase::new().unwrap();
        showcase.ensure_initial_layout().unwrap();
        let prepared = showcase.prepared().unwrap();
        let logical = showcase.document.logical_text("p-triangle").unwrap();
        let atom_start = logical.text.rfind("r 减 h").unwrap();
        let atom = TextRange::new(atom_start, atom_start + "r 减 h".len());
        let projection = project_range(&showcase.document, prepared, "p-triangle", atom).unwrap();
        assert_eq!(projection.precision, Precision::Exact);
        assert!(!projection.fragments.is_empty());
        let partial = TextRange::new(atom_start, atom_start + "r 减".len());
        assert_eq!(
            project_range(&showcase.document, prepared, "p-triangle", partial),
            Err(AnchorError::Unavailable)
        );
        let whole = showcase.record_quote("p-triangle", "r 减 h").unwrap();
        assert_eq!(whole.range, atom);
        assert_eq!(whole.geometry.precision, Precision::Exact);
    }

    #[test]
    fn export_refuses_existing_paths_symlinks_and_write_failures() {
        let root = temp_test_dir("export-refuse");
        let mut showcase = EditionShowcase::new().unwrap();
        showcase.ensure_initial_layout().unwrap();
        let existing = root.join("existing.html");
        fs::write(&existing, b"sentinel").unwrap();
        assert_eq!(
            showcase.export_html(&existing),
            Err(ExportError::AlreadyExists)
        );
        assert_eq!(fs::read(&existing).unwrap(), b"sentinel");
        assert!(showcase.export().is_none());

        let directory = root.join("directory");
        fs::create_dir(&directory).unwrap();
        assert_eq!(
            showcase.export_html(&directory),
            Err(ExportError::AlreadyExists)
        );
        assert!(directory.is_dir());

        #[cfg(unix)]
        {
            let link = root.join("link.html");
            std::os::unix::fs::symlink(&existing, &link).unwrap();
            assert_eq!(showcase.export_html(&link), Err(ExportError::AlreadyExists));
            assert_eq!(fs::read(&existing).unwrap(), b"sentinel");
            assert!(
                fs::symlink_metadata(&link)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
        }

        let not_dir = root.join("not-a-directory");
        fs::write(&not_dir, b"keep").unwrap();
        let impossible = not_dir.join("out.html");
        assert!(matches!(
            showcase.export_html(&impossible),
            Err(ExportError::Io(_))
        ));
        assert_eq!(fs::read(&not_dir).unwrap(), b"keep");
        assert!(showcase.export().is_none());
        assert_eq!(
            showcase.export_html(Path::new("")),
            Err(ExportError::EmptyPath)
        );

        let target = root.join("bridge edition;touch pwned.html");
        let export = showcase.export_html(&target).unwrap();
        assert_eq!(export.path(), target);
        assert_eq!(export.bytes(), showcase.current_web_html().source.len());
        assert_eq!(export.web_scale(), WebScale::Percent100);
        assert!(export.still_owned());
        assert_eq!(
            fs::read(&target).unwrap(),
            showcase.current_web_html().source.as_bytes()
        );
        assert_eq!(export.copy_text(), target.to_string_lossy());
        let handoff = export.browser_handoff().unwrap();
        assert_eq!(handoff.program(), browser_program());
        assert_eq!(handoff.argument(), target.as_path());
        assert!(!root.join("pwned.html").exists());
        let original = fs::read(&target).unwrap();
        assert_eq!(
            showcase.export_html(&target),
            Err(ExportError::AlreadyExists)
        );
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(showcase.set_web_scale(WebScale::Percent150));
        assert!(showcase.export().is_none());
        cleanup_dir(&root);
    }

    #[test]
    fn export_guards_mid_switch_and_preserves_replaced_paths() {
        let root = temp_test_dir("export-guard");
        let path = root.join("out.html");
        let identity = write_export_file_with(&path, b"first", 16, || true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert!(remove_owned_file(&path, identity).unwrap());
        assert!(!path.exists());

        let source_changed = write_export_file_with(&path, b"second", 16, || false).unwrap_err();
        assert_eq!(source_changed, ExportError::SourceChanged);
        assert!(
            !path.exists(),
            "failed export left its reserved file behind"
        );

        let budget = write_export_file_with(&path, b"too long", 4, || true).unwrap_err();
        assert_eq!(budget, ExportError::Budget { bytes: 8, limit: 4 });
        assert!(!path.exists());

        let sentinel = root.join("sentinel.html");
        fs::write(&sentinel, b"foreign").unwrap();
        let existed = write_export_file_with(&sentinel, b"new", 16, || true).unwrap_err();
        assert_eq!(existed, ExportError::AlreadyExists);
        assert_eq!(fs::read(&sentinel).unwrap(), b"foreign");

        let replaced = root.join("replaced.html");
        let swapped = write_export_file_with(&replaced, b"ours", 16, || {
            fs::remove_file(&replaced).unwrap();
            fs::write(&replaced, b"foreign replacement").unwrap();
            false
        })
        .unwrap_err();
        assert_eq!(swapped, ExportError::SourceChanged);
        assert_eq!(fs::read(&replaced).unwrap(), b"foreign replacement");

        let mut showcase = EditionShowcase::new().unwrap();
        showcase.ensure_initial_layout().unwrap();
        let owned = showcase.export_html(&path).unwrap();
        assert!(owned.still_owned());
        let mut rewritten = fs::read(&path).unwrap();
        rewritten[0] ^= 0xff;
        fs::write(&path, &rewritten).unwrap();
        assert!(!owned.still_owned());
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"replaced after export").unwrap();
        assert!(!owned.still_owned());
        assert_eq!(owned.browser_handoff(), Err(HandoffError::NotOwned));
        assert!(matches!(
            owned.open_in_browser(),
            Err(HandoffError::NotOwned)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"replaced after export");
        cleanup_dir(&root);
    }

    #[test]
    fn temp_source_collisions_compile_failure_and_cancellation_clean_owned_files() {
        let root = temp_test_dir("temp");
        let existing = root.join("existing");
        fs::create_dir(&existing).unwrap();
        fs::write(existing.join("keep.typ"), b"foreign").unwrap();
        assert!(matches!(
            TempSource::create_with_root(&existing, "created"),
            Err(CreateTempError::AlreadyExists)
        ));
        assert_eq!(fs::read(existing.join("keep.typ")).unwrap(), b"foreign");

        #[cfg(unix)]
        {
            let link = root.join("link");
            std::os::unix::fs::symlink(&existing, &link).unwrap();
            assert!(matches!(
                TempSource::create_with_root(&link, "created"),
                Err(CreateTempError::AlreadyExists)
            ));
            assert_eq!(fs::read(existing.join("keep.typ")).unwrap(), b"foreign");
        }

        let fresh = root.join("fresh");
        let temp = TempSource::create_with_root(&fresh, "// fresh").unwrap();
        assert_eq!(fs::read(&temp.file).unwrap(), b"// fresh");
        fs::write(fresh.join("foreign.txt"), b"keep").unwrap();
        drop(temp);
        assert!(!fresh.join("edition.typ").exists());
        assert_eq!(fs::read(fresh.join("foreign.txt")).unwrap(), b"keep");

        let invalid = GeneratedTypst::create("#let x = (").unwrap();
        let invalid_path = invalid.path().to_path_buf();
        let invalid_root = invalid_path.parent().unwrap().to_path_buf();
        assert!(invalid_path.is_file());
        assert!(compile_generated(&invalid, &bridge_font_dir()).is_err());
        drop(invalid);
        assert!(!invalid_path.exists());
        assert!(!invalid_root.exists());

        let document = parse(BRIDGE_SOURCE).unwrap();
        let theme = bridge_theme();
        let emitted =
            emit_typst_indexed(&document, &theme, &LayoutProfile::print_one_column()).unwrap();
        let generated = GeneratedTypst::create(&emitted.source).unwrap();
        let generated_path = generated.path().to_path_buf();
        let generated_root = generated_path.parent().unwrap().to_path_buf();
        let generated_project = Project::generated(generated.clone(), Some(bridge_font_dir()));
        drop(generated);
        assert!(generated_path.is_file());
        let mut host = Host::new();
        let view = Viewport::new(1.0, 2.0, [100.0, 100.0, 228.0, 228.0]).unwrap();
        let _ = host.submit(&generated_project, 0, view, 256 * 256);
        let lesson = Project::new(crate::chapter().join("chapter.typ"), Some(crate::chapter()));
        let next = host.submit(&lesson, 0, view, 256 * 256).unwrap();
        host.receive(&next).unwrap();
        drop(generated_project);
        assert!(!generated_path.exists());
        assert!(!generated_root.exists());
        host.shutdown();
        cleanup_dir(&root);
    }
}
