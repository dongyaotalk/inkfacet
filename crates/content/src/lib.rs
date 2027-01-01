//! A small, owned content model for a restricted Chinese Markdown subset.
//!
//! The parser keeps the original UTF-8 source byte spans and requires every
//! semantic object to carry an explicit, author-supplied [`ContentId`]. It
//! never invents an identity from paragraph order or a text hash, so two
//! identical sentences in different paragraphs stay distinct and can be
//! located independently.
//!
//! The accepted subset is intentionally narrow:
//!
//! - A section heading is `## Title {#section-id}`.
//! - A paragraph is one or more nonblank lines ending in ` {#paragraph-id}`.
//! - A note is `:::note {#note-id}`, followed by inline body text and `:::`.
//! - A figure is `![alt text](relative/path.png) {#figure-id}`. Paths are
//!   controlled relative paths with ASCII letters, digits, `_`, `-`, `.` and
//!   `/`; absolute paths, `.`/`..` segments, backslashes, schemes and empty
//!   segments are rejected.
//! - A formula is `$$ expression $$ {#formula-id alt="accessible text"}`.
//!   The expression is parsed into an owned [`FormulaExpr`] AST with numbers,
//!   identifiers, unary `+/-`, binary `+ - * /`, relations `= < > <= >=`
//!   (including controlled same-operator chains), combined
//!   superscripts/subscripts, parenthesized/braced groups, `sqrt(expr)`,
//!   `frac(num, den)`, an explicit allowlist of safe single-argument
//!   functions, `apply(name, expr)`, `sum(index, lower, upper, body)` and
//!   `points(A, B, ...)`; the accessible alternative is required and non-empty.
//! - An inline reference is `[label](#section-id)` and must target a section
//!   in the same document. It is recognized before inline math, so `$` inside
//!   a label stays part of that label.
//! - Inline math is an unescaped single-dollar `$ expression $` inside a
//!   paragraph or note. It is lowered to an owned, bounded [`FormulaExpr`] and
//!   has no separate global ID. A backslash directly before `$` writes a
//!   literal dollar sign. A single unescaped `$` followed by a decimal amount
//!   without a valid closing delimiter is retained as ordinary monetary text.
//!   Double-dollar math is accepted only as a standalone block formula.
//!
//! A paragraph or note may contain references and inline math; a formula and
//! figure are single-line blocks. IDs must be ASCII-letter-prefixed and may
//! contain ASCII letters, digits, `-` and `_`.
//!
//! Beside the Markdown document tree, [`ChapterDocument`] is a validated,
//! immutable shared model for the hierarchical chapter HTML profile in
//! decision 0022. It keeps one to three heading levels, explicit parent
//! pointers, raw external keys mapped to lowercase-hex `s`/`p`/`t` content
//! IDs, ordered paragraph blocks and image tables with one caption and ordered
//! image parts. It reuses [`ContentId`], [`ImagePath`], [`SourceSpan`],
//! [`LayoutMap`], [`Bookmark`] and the existing paragraph semantics without
//! changing the legacy document types or emitters.

#![forbid(unsafe_code)]

mod chapter;
mod epub_emit;
mod epub_zip;
mod formula;
mod html_emit;
mod locator;
pub mod recipe;
mod typst_emit;

pub use chapter::{
    ChapterBlock, ChapterDocument, ChapterError, ChapterErrorKind, ChapterImagePart,
    ChapterImageRef, ChapterImageTable, ChapterKeyError, ChapterLimits, ChapterNodeKind,
    ChapterNodeRef, ChapterParagraph, ChapterSection, DEFAULT_MAX_CHAPTER_BLOCKS,
    DEFAULT_MAX_CHAPTER_SECTIONS, MAX_CHAPTER_KEY_BYTES, MAX_CHAPTER_LEVEL, chapter_content_id,
    chapter_external_key,
};
pub use epub_emit::{EpubEdition, EpubMetadata, EpubResource, emit_chapter_epub, emit_epub};
pub use formula::{
    BinaryOp, FormulaExpr, GroupDelimiter, MAX_FORMULA_BYTES, MAX_FORMULA_DEPTH, MAX_FORMULA_NODES,
    MAX_POINT_LABELS, MathFunction, UnaryOp,
};
pub use html_emit::{
    EmbeddedImage, EmbeddedJpeg, EmbeddedPng, HtmlEdition, emit_chapter_html,
    emit_chapter_recipe_html, emit_html, emit_html_with_images, emit_html_with_pngs,
    emit_recipe_html, emit_recipe_html_with_images, emit_recipe_html_with_pngs,
};
pub use locator::{
    Bookmark, EditionKind, LayoutMap, LayoutNode, LocateError, Located, LogicalPart, LogicalText,
    NodeKind, PageLocation, PartKind, RangeError, TextRange, resolve,
};
pub use recipe::*;
pub use typst_emit::{
    TypstEdition, emit_chapter_recipe_typst, emit_chapter_typst, emit_recipe_typst, emit_typst,
    emit_typst_indexed,
};

use std::{
    collections::{HashMap, HashSet},
    fmt,
    str::FromStr,
};

/// An explicit, stable content identifier supplied by the author.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentId(String);

impl ContentId {
    /// Validate and construct an explicit identifier.
    ///
    /// The first byte must be an ASCII letter; the remaining bytes may be
    /// ASCII letters, digits, `-` or `_`.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidContentId> {
        let value = value.into();
        let mut bytes = value.bytes();
        let valid = match bytes.next() {
            Some(first) if first.is_ascii_alphabetic() => {
                bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            }
            _ => false,
        };
        if valid {
            Ok(Self(value))
        } else {
            Err(InvalidContentId { value })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for ContentId {
    type Err = InvalidContentId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl AsRef<str> for ContentId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Error returned when an explicit [`ContentId`] does not follow the restricted grammar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidContentId {
    value: String,
}

impl fmt::Display for InvalidContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid content ID {:?}: expected an ASCII letter followed by ASCII letters, digits, '-' or '_'",
            self.value
        )
    }
}

impl std::error::Error for InvalidContentId {}

/// A half-open UTF-8 byte range in the original source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceSpan {
    pub start: usize,
    pub end: usize,
}

impl SourceSpan {
    /// Construct a span when `start <= end`; UTF-8 slicing is checked by [`Self::slice`].
    pub const fn new(start: usize, end: usize) -> Option<Self> {
        if start <= end {
            Some(Self { start, end })
        } else {
            None
        }
    }

    pub const fn len(&self) -> usize {
        self.end - self.start
    }

    pub const fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// Borrow the exact source slice when both endpoints are valid UTF-8 boundaries.
    pub fn slice<'a>(&self, source: &'a str) -> Option<&'a str> {
        source.get(self.start..self.end)
    }
}

/// Error returned when an image path is not a controlled relative path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidImagePath {
    value: String,
}

impl fmt::Display for InvalidImagePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unsafe image path {:?}: expected a relative path with ASCII letters, digits, '_', '-', '.' and '/' and no '.' or '..' segments",
            self.value
        )
    }
}

impl std::error::Error for InvalidImagePath {}

/// A validated relative image path such as `images/plate.png`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImagePath(String);

impl ImagePath {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidImagePath> {
        let value = value.into();
        if is_controlled_relative_path(&value) {
            Ok(Self(value))
        } else {
            Err(InvalidImagePath { value })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_controlled_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.ends_with('/') {
        return false;
    }
    if !path
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/'))
    {
        return false;
    }
    path.split('/')
        .all(|segment| !segment.is_empty() && !segment.starts_with('.') && !segment.ends_with('.'))
}

/// A parsed document with one or more explicitly identified sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub sections: Vec<Section>,
}

impl Document {
    /// Find a section by its stable identifier.
    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections
            .iter()
            .find(|section| section.id.as_str() == id)
    }

    // Public fields can be edited after parsing. Check the current document
    // before either emitter writes output or constructs its layout map.
    fn validate(&self) -> Result<(), Error> {
        if self.sections.is_empty() {
            return Err(syntax(SourceSpan { start: 0, end: 0 }, "empty document"));
        }
        let mut sections = HashSet::new();
        for section in &self.sections {
            if !sections.insert(&section.id) {
                return Err(Error {
                    span: section.span,
                    kind: ErrorKind::DuplicateId {
                        id: section.id.clone(),
                    },
                });
            }
            if section.title.trim().is_empty() {
                return Err(syntax(section.span, "empty section title"));
            }
        }
        let mut blocks = HashSet::new();
        for block in self.sections.iter().flat_map(|section| &section.blocks) {
            if sections.contains(block.id()) || !blocks.insert(block.id()) {
                return Err(Error {
                    span: block.span(),
                    kind: ErrorKind::DuplicateId {
                        id: block.id().clone(),
                    },
                });
            }
            match block {
                Block::Formula(f) => {
                    if f.alt.trim().is_empty() {
                        return Err(Error {
                            span: f.span,
                            kind: ErrorKind::MissingFormulaAlt,
                        });
                    }
                    if f.source.len() > MAX_FORMULA_BYTES || f.expr.validate().is_err() {
                        return Err(Error {
                            span: f.span,
                            kind: ErrorKind::InvalidFormula,
                        });
                    }
                }
                Block::Figure(f) => {
                    if f.alt.trim().is_empty() {
                        return Err(syntax(f.span, "empty figure alt text"));
                    }
                }
                Block::Paragraph(Paragraph { content, span, .. })
                | Block::Note(Note { content, span, .. }) => {
                    validate_inlines(content, *span, &sections)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn validate_inlines(
    content: &[Inline],
    span: SourceSpan,
    sections: &HashSet<&ContentId>,
) -> Result<(), Error> {
    let mut nonempty = false;
    for inline in content {
        match inline {
            Inline::Text { text, .. } => nonempty |= !text.trim().is_empty(),
            Inline::Reference {
                label,
                target,
                span,
            } => {
                if label.trim().is_empty() {
                    return Err(syntax(*span, "empty reference label"));
                }
                if !sections.contains(target) {
                    return Err(Error {
                        span: *span,
                        kind: ErrorKind::DanglingReference {
                            target: target.clone(),
                        },
                    });
                }
                nonempty = true;
            }
            Inline::Math {
                source,
                alt,
                expr,
                span,
            } => {
                if alt.trim().is_empty() {
                    return Err(Error {
                        span: *span,
                        kind: ErrorKind::MissingFormulaAlt,
                    });
                }
                if source.trim().is_empty()
                    || source.len() > MAX_FORMULA_BYTES
                    || expr.validate().is_err()
                {
                    return Err(Error {
                        span: *span,
                        kind: ErrorKind::InvalidFormula,
                    });
                }
                nonempty = true;
            }
        }
    }
    if !nonempty {
        return Err(syntax(span, "empty block"));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: ContentId,
    pub title: String,
    pub span: SourceSpan,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Paragraph),
    Note(Note),
    Figure(Figure),
    Formula(Formula),
}

impl Block {
    pub fn id(&self) -> &ContentId {
        match self {
            Self::Paragraph(block) => &block.id,
            Self::Note(block) => &block.id,
            Self::Figure(block) => &block.id,
            Self::Formula(block) => &block.id,
        }
    }

    pub fn span(&self) -> SourceSpan {
        match self {
            Self::Paragraph(block) => block.span,
            Self::Note(block) => block.span,
            Self::Figure(block) => block.span,
            Self::Formula(block) => block.span,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub id: ContentId,
    pub span: SourceSpan,
    pub content: Vec<Inline>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: ContentId,
    pub span: SourceSpan,
    pub content: Vec<Inline>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Figure {
    pub id: ContentId,
    pub span: SourceSpan,
    pub alt: String,
    pub path: ImagePath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    pub id: ContentId,
    pub span: SourceSpan,
    /// The original restricted formula expression, with outer whitespace trimmed.
    pub source: String,
    /// Required accessible text alternative.
    pub alt: String,
    /// Typed, owned AST lowered by both edition emitters.
    pub expr: FormulaExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    Text {
        text: String,
        span: SourceSpan,
    },
    Reference {
        label: String,
        target: ContentId,
        span: SourceSpan,
    },
    Math {
        /// The restricted expression with outer whitespace trimmed.
        source: String,
        /// Accessible alternative generated from the AST by the parser, or
        /// supplied explicitly by a caller constructing the public model.
        alt: String,
        /// Typed, owned AST lowered by both edition emitters.
        expr: FormulaExpr,
        /// Exact UTF-8 byte span including both `$` delimiters.
        span: SourceSpan,
    },
}

/// A parse or validation failure tied to a byte span in the original source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub span: SourceSpan,
    pub kind: ErrorKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    MissingId { element: &'static str },
    InvalidId { value: String },
    DuplicateId { id: ContentId },
    UnsafeImagePath { path: String },
    InvalidFormula,
    MissingFormulaAlt,
    DanglingReference { target: ContentId },
    Syntax { message: String },
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingId { element } => write!(f, "missing explicit ID for {element}"),
            Self::InvalidId { value } => write!(f, "invalid explicit ID {value:?}"),
            Self::DuplicateId { id } => write!(f, "duplicate content ID {id}"),
            Self::UnsafeImagePath { path } => write!(f, "unsafe image path {path:?}"),
            Self::InvalidFormula => write!(f, "invalid restricted formula"),
            Self::MissingFormulaAlt => write!(f, "formula requires a non-empty accessible alt"),
            Self::DanglingReference { target } => {
                write!(f, "reference target {target} does not identify a section")
            }
            Self::Syntax { message } => write!(f, "{message}"),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "bytes {}..{}: {}",
            self.span.start, self.span.end, self.kind
        )
    }
}

impl std::error::Error for Error {}

/// An sRGB colour used by an edition theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl RgbColor {
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    pub(crate) fn css_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.red, self.green, self.blue)
    }

    pub(crate) fn typst_rgb(self) -> String {
        format!("rgb({}, {}, {})", self.red, self.green, self.blue)
    }
}

/// Concrete typography, colour and type-size configuration shared by the emitters.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub body_family: String,
    pub heading_family: String,
    pub formula_family: String,
    pub body_size_pt: f32,
    pub heading_size_pt: f32,
    pub note_size_pt: f32,
    pub text_color: RgbColor,
    pub muted_color: RgbColor,
    pub accent_color: RgbColor,
    pub background: RgbColor,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            body_family: "Libertinus Serif".to_string(),
            heading_family: "Libertinus Serif".to_string(),
            formula_family: "New Computer Modern Math".to_string(),
            body_size_pt: 12.0,
            heading_size_pt: 20.0,
            note_size_pt: 10.0,
            text_color: RgbColor::new(23, 45, 56),
            muted_color: RgbColor::new(76, 95, 105),
            accent_color: RgbColor::new(155, 67, 45),
            background: RgbColor::new(255, 255, 255),
        }
    }
}

impl Theme {
    /// Return a copy with every type size multiplied by `factor`, for example `1.5`.
    pub fn scaled(&self, factor: f32) -> Result<Self, EditionError> {
        if !factor.is_finite() || factor <= 0.0 {
            return Err(EditionError::InvalidConfig {
                field: "font_scale",
                message: "must be positive and finite",
            });
        }
        let mut scaled = self.clone();
        scaled.body_size_pt *= factor;
        scaled.heading_size_pt *= factor;
        scaled.note_size_pt *= factor;
        scaled.validate()?;
        Ok(scaled)
    }

    pub(crate) fn validate(&self) -> Result<(), EditionError> {
        for (field, value) in [
            ("body_size_pt", self.body_size_pt),
            ("heading_size_pt", self.heading_size_pt),
            ("note_size_pt", self.note_size_pt),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(EditionError::InvalidConfig {
                    field,
                    message: "must be positive and finite",
                });
            }
        }
        for (field, family) in [
            ("body_family", &self.body_family),
            ("heading_family", &self.heading_family),
            ("formula_family", &self.formula_family),
        ] {
            if family.trim().is_empty() || family.chars().any(char::is_control) {
                return Err(EditionError::InvalidConfig {
                    field,
                    message: "must be non-empty and contain no control characters",
                });
            }
        }
        Ok(())
    }
}

/// Layout settings for a print sheet or a Web viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayoutProfile {
    Print {
        paper_width_pt: f32,
        paper_height_pt: f32,
        margin_pt: f32,
        columns: u8,
    },
    Web {
        viewport_width_px: u32,
    },
    /// Reflowable EPUB edition with no fixed page geometry.
    Epub,
}

impl LayoutProfile {
    pub const fn print_one_column() -> Self {
        Self::Print {
            paper_width_pt: 420.0,
            paper_height_pt: 595.0,
            margin_pt: 36.0,
            columns: 1,
        }
    }

    pub const fn print_two_columns() -> Self {
        Self::Print {
            paper_width_pt: 420.0,
            paper_height_pt: 595.0,
            margin_pt: 36.0,
            columns: 2,
        }
    }

    pub const fn web(viewport_width_px: u32) -> Self {
        Self::Web { viewport_width_px }
    }

    pub const fn epub() -> Self {
        Self::Epub
    }

    pub(crate) fn validate_print(&self) -> Result<(f32, f32, f32, u8), EditionError> {
        let Self::Print {
            paper_width_pt,
            paper_height_pt,
            margin_pt,
            columns,
        } = *self
        else {
            return Err(EditionError::WrongLayout { expected: "print" });
        };
        for (field, value) in [
            ("paper_width_pt", paper_width_pt),
            ("paper_height_pt", paper_height_pt),
            ("margin_pt", margin_pt),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(EditionError::InvalidConfig {
                    field,
                    message: "must be positive and finite",
                });
            }
        }
        if margin_pt * 2.0 >= paper_width_pt || margin_pt * 2.0 >= paper_height_pt {
            return Err(EditionError::InvalidConfig {
                field: "margin_pt",
                message: "must leave a positive printable area",
            });
        }
        if columns != 1 && columns != 2 {
            return Err(EditionError::InvalidConfig {
                field: "columns",
                message: "must be 1 or 2",
            });
        }
        Ok((paper_width_pt, paper_height_pt, margin_pt, columns))
    }

    pub(crate) fn validate_web(&self) -> Result<u32, EditionError> {
        let Self::Web { viewport_width_px } = *self else {
            return Err(EditionError::WrongLayout { expected: "web" });
        };
        if viewport_width_px == 0 {
            return Err(EditionError::InvalidConfig {
                field: "viewport_width_px",
                message: "must be positive",
            });
        }
        Ok(viewport_width_px)
    }
}

/// Typst default page-column gutter as a ratio of the printable width.
///
/// The chapter print emitter relies on this default instead of overriding it,
/// so its preflight geometry matches the pinned Typst layout engine.
pub const CHAPTER_PRINT_COLUMN_GUTTER_RATIO: f32 = 0.04;

/// Explicit readable lower bound for one rendered chapter table part (points).
pub const MIN_CHAPTER_TABLE_PART_WIDTH_PT: f32 = 48.0;

/// Explicit readable lower bound for one rendered chapter table part (points).
pub const MIN_CHAPTER_TABLE_PART_HEIGHT_PT: f32 = 32.0;

/// Intrinsic pixel geometry of one chapter table image.
///
/// The print emitter derives every placed size from these dimensions, the
/// chosen print profile and the fixed readability bounds. Zero dimensions are
/// rejected during emission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChapterImageGeometry {
    pub width_px: u32,
    pub height_px: u32,
}

/// Document, configuration or profile failure while emitting an edition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditionError {
    MissingImageGeometry(ImagePath),
    InvalidImageGeometry {
        path: ImagePath,
        message: &'static str,
    },
    ChapterPartTooSmall {
        table: ContentId,
        part: usize,
        path: ImagePath,
    },
    RecipeImageOverflow {
        table: ContentId,
        part: usize,
        path: ImagePath,
        required_width_cpt: i32,
        required_height_cpt: i32,
        available_width_cpt: i32,
        available_height_cpt: i32,
        suggestion: &'static str,
    },
    InvalidDocument(Error),
    MissingPng(ImagePath),
    MissingResource(ImagePath),
    UnexpectedResource(ImagePath),
    DuplicateResource(ImagePath),
    InvalidResource {
        path: ImagePath,
        message: &'static str,
    },
    InvalidMetadata {
        field: &'static str,
        message: &'static str,
    },
    InvalidXml {
        field: &'static str,
    },
    ArchiveTooLarge {
        limit: usize,
    },
    InvalidArchive {
        message: &'static str,
    },
    HtmlTooLarge {
        limit: usize,
    },
    InvalidConfig {
        field: &'static str,
        message: &'static str,
    },
    WrongLayout {
        expected: &'static str,
    },
}

impl fmt::Display for EditionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingImageGeometry(path) => {
                write!(f, "missing chapter image geometry for {:?}", path.as_str())
            }
            Self::InvalidImageGeometry { path, message } => write!(
                f,
                "invalid chapter image geometry for {:?}: {message}",
                path.as_str()
            ),
            Self::ChapterPartTooSmall { table, part, path } => write!(
                f,
                "chapter image table {table} part {part} ({:?}) falls below the readable minimum {}pt x {}pt",
                path.as_str(),
                MIN_CHAPTER_TABLE_PART_WIDTH_PT,
                MIN_CHAPTER_TABLE_PART_HEIGHT_PT
            ),
            Self::RecipeImageOverflow {
                table,
                part,
                path,
                required_width_cpt,
                required_height_cpt,
                available_width_cpt,
                available_height_cpt,
                suggestion,
            } => {
                write!(f, "chapter image table {table} part {part}")?;
                if let Some((_, key)) = chapter_external_key(table) {
                    write!(f, " (group key {key:?})")?;
                }
                write!(
                    f,
                    " ({:?}) requires {:.2}pt x {:.2}pt, but only {:.2}pt x {:.2}pt is available (minimum {}pt x {}pt); {suggestion}",
                    path.as_str(),
                    *required_width_cpt as f32 / 100.0,
                    *required_height_cpt as f32 / 100.0,
                    *available_width_cpt as f32 / 100.0,
                    *available_height_cpt as f32 / 100.0,
                    MIN_CHAPTER_TABLE_PART_WIDTH_PT,
                    MIN_CHAPTER_TABLE_PART_HEIGHT_PT
                )
            }
            Self::InvalidDocument(error) => error.fmt(f),
            Self::MissingPng(path) => write!(f, "missing embedded PNG for {:?}", path.as_str()),
            Self::MissingResource(path) => {
                write!(f, "missing EPUB resource for {:?}", path.as_str())
            }
            Self::UnexpectedResource(path) => {
                write!(f, "unreferenced EPUB resource {:?}", path.as_str())
            }
            Self::DuplicateResource(path) => {
                write!(f, "duplicate EPUB resource for {:?}", path.as_str())
            }
            Self::InvalidResource { path, message } => {
                write!(f, "invalid EPUB resource {:?}: {message}", path.as_str())
            }
            Self::InvalidMetadata { field, message } => {
                write!(f, "invalid EPUB metadata {field}: {message}")
            }
            Self::InvalidXml { field } => write!(f, "invalid XML characters in {field}"),
            Self::ArchiveTooLarge { limit } => write!(f, "EPUB archive exceeds {limit} bytes"),
            Self::InvalidArchive { message } => write!(f, "invalid EPUB archive: {message}"),
            Self::HtmlTooLarge { limit } => write!(f, "HTML exceeds {limit} bytes"),
            Self::InvalidConfig { field, message } => write!(f, "invalid {field}: {message}"),
            Self::WrongLayout { expected } => write!(f, "expected a {expected} layout profile"),
        }
    }
}

impl std::error::Error for EditionError {}

/// Parse the restricted Chinese Markdown subset into a [`Document`].
///
/// Every section, paragraph, note, figure and formula must carry a unique
/// explicit ID. References are resolved only against section IDs after the
/// complete document has been read, so declaration order does not matter.
pub fn parse(source: &str) -> Result<Document, Error> {
    let lines = line_ranges(source);
    let mut sections = Vec::new();
    let mut seen_ids: HashMap<ContentId, SourceSpan> = HashMap::new();
    let mut pending_references: Vec<(SourceSpan, ContentId)> = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let Some((line_start, line_end)) = trim_range(source, lines[index]) else {
            index += 1;
            continue;
        };
        let line = &source[line_start..line_end];
        let line_span = SourceSpan {
            start: line_start,
            end: line_end,
        };

        if line.starts_with("## ") {
            let attribute = split_attribute(source, line_start, line_end).ok_or(Error {
                span: line_span,
                kind: ErrorKind::MissingId { element: "section" },
            })?;
            let before = source[line_start..attribute.before_end].trim();
            let title = before.strip_prefix("##").unwrap_or(before).trim();
            if title.is_empty() {
                return Err(syntax(line_span, "section title must not be empty"));
            }
            let id = parse_id_attribute(source, &attribute)?;
            register_id(&mut seen_ids, &id, line_span)?;
            sections.push(Section {
                id,
                title: title.to_string(),
                span: line_span,
                blocks: Vec::new(),
            });
            index += 1;
            continue;
        }

        if sections.is_empty() {
            return Err(syntax(
                line_span,
                "document content must start with a `## Title {#id}` section",
            ));
        }

        if line == ":::" {
            return Err(syntax(line_span, "unexpected note terminator"));
        }

        if line.starts_with(":::note") {
            if line != ":::note" && !line.starts_with(":::note ") {
                return Err(syntax(line_span, "unsupported directive"));
            }
            let attribute = split_attribute(source, line_start, line_end).ok_or(Error {
                span: line_span,
                kind: ErrorKind::MissingId { element: "note" },
            })?;
            if source[line_start..attribute.before_end].trim() != ":::note" {
                return Err(syntax(line_span, "expected `:::note {#id}`"));
            }
            let id = parse_id_attribute(source, &attribute)?;

            let mut closing = None;
            let mut cursor = index + 1;
            while cursor < lines.len() {
                if let Some((candidate_start, candidate_end)) = trim_range(source, lines[cursor])
                    && &source[candidate_start..candidate_end] == ":::"
                {
                    closing = Some((candidate_start, candidate_end));
                    break;
                }
                cursor += 1;
            }
            let Some((_, closing_end)) = closing else {
                return Err(syntax(line_span, "note is missing its closing `:::`"));
            };

            let mut body_start = None;
            let mut body_end = None;
            for body_line in &lines[index + 1..cursor] {
                if let Some((candidate_start, candidate_end)) = trim_range(source, *body_line) {
                    if body_start.is_none() {
                        body_start = Some(candidate_start);
                    }
                    body_end = Some(candidate_end);
                }
            }
            let Some(body_start) = body_start else {
                return Err(syntax(
                    SourceSpan {
                        start: line_start,
                        end: closing_end,
                    },
                    "note body must not be empty",
                ));
            };
            let body_end = body_end.expect("a nonempty body has an end");
            let content = parse_inline(source, body_start, body_end, &mut pending_references)?;
            let span = SourceSpan {
                start: line_start,
                end: closing_end,
            };
            register_id(&mut seen_ids, &id, span)?;
            let section = sections.last_mut().expect("a section exists");
            section.span.end = closing_end;
            section.blocks.push(Block::Note(Note { id, span, content }));
            index = cursor + 1;
            continue;
        }

        if line.starts_with(":::") {
            return Err(syntax(line_span, "unsupported directive"));
        }

        if line.starts_with("![") {
            let attribute = split_attribute(source, line_start, line_end).ok_or(Error {
                span: line_span,
                kind: ErrorKind::MissingId { element: "figure" },
            })?;
            let body = source[line_start..attribute.before_end].trim();
            let Some(middle) = body.find("](") else {
                return Err(syntax(line_span, "expected `![alt](relative/path) {#id}`"));
            };
            let alt = &body[2..middle];
            if alt.trim().is_empty() {
                return Err(syntax(line_span, "figure alt text must not be empty"));
            }
            let Some(path) = body[middle + 2..].strip_suffix(')') else {
                return Err(syntax(line_span, "expected `![alt](relative/path) {#id}`"));
            };
            let image_path = ImagePath::new(path).map_err(|_| Error {
                span: line_span,
                kind: ErrorKind::UnsafeImagePath {
                    path: path.to_string(),
                },
            })?;
            let id = parse_id_attribute(source, &attribute)?;
            register_id(&mut seen_ids, &id, line_span)?;
            let section = sections.last_mut().expect("a section exists");
            section.span.end = line_end;
            section.blocks.push(Block::Figure(Figure {
                id,
                span: line_span,
                alt: alt.to_string(),
                path: image_path,
            }));
            index += 1;
            continue;
        }

        if line.starts_with("$$") {
            let attribute = split_attribute(source, line_start, line_end).ok_or(Error {
                span: line_span,
                kind: ErrorKind::MissingId { element: "formula" },
            })?;
            let body = source[line_start..attribute.before_end].trim();
            if !(body.starts_with("$$") && body.ends_with("$$")) || body.len() < 4 {
                return Err(syntax(
                    line_span,
                    "expected `$$ expression $$ {#id alt=\"...\"}`",
                ));
            }
            let expression = body[2..body.len() - 2].trim();
            let (id, alt) = parse_formula_attributes(source, &attribute)?;
            let Ok(expr) = formula::parse_formula(expression) else {
                return Err(Error {
                    span: line_span,
                    kind: ErrorKind::InvalidFormula,
                });
            };
            register_id(&mut seen_ids, &id, line_span)?;
            let section = sections.last_mut().expect("a section exists");
            section.span.end = line_end;
            section.blocks.push(Block::Formula(Formula {
                id,
                span: line_span,
                source: expression.to_string(),
                alt,
                expr,
            }));
            index += 1;
            continue;
        }

        // Paragraph: consume consecutive ordinary nonblank lines. Its trailing
        // `{#id}` attribute is extracted from the end of the final line.
        let paragraph_start = line_start;
        let mut paragraph_end = line_end;
        let mut next = index + 1;
        while next < lines.len() {
            let Some((candidate_start, candidate_end)) = trim_range(source, lines[next]) else {
                break;
            };
            if is_block_start(&source[candidate_start..candidate_end]) {
                break;
            }
            paragraph_end = candidate_end;
            next += 1;
        }
        let paragraph_span = SourceSpan {
            start: paragraph_start,
            end: paragraph_end,
        };
        let attribute = split_attribute(source, paragraph_start, paragraph_end).ok_or(Error {
            span: paragraph_span,
            kind: ErrorKind::MissingId {
                element: "paragraph",
            },
        })?;
        if attribute.before_end <= paragraph_start {
            return Err(syntax(paragraph_span, "paragraph body must not be empty"));
        }
        let content = parse_inline(
            source,
            paragraph_start,
            attribute.before_end,
            &mut pending_references,
        )?;
        let id = parse_id_attribute(source, &attribute)?;
        register_id(&mut seen_ids, &id, paragraph_span)?;
        let section = sections.last_mut().expect("a section exists");
        section.span.end = paragraph_end;
        section.blocks.push(Block::Paragraph(Paragraph {
            id,
            span: paragraph_span,
            content,
        }));
        index = next;
    }

    if sections.is_empty() {
        return Err(Error {
            span: SourceSpan { start: 0, end: 0 },
            kind: ErrorKind::Syntax {
                message: "document must contain at least one section".to_string(),
            },
        });
    }

    let section_ids: HashSet<&ContentId> = sections.iter().map(|section| &section.id).collect();
    for (span, target) in pending_references {
        if !section_ids.contains(&target) {
            return Err(Error {
                span,
                kind: ErrorKind::DanglingReference { target },
            });
        }
    }

    Ok(Document { sections })
}

fn line_ranges(source: &str) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < source.len() {
        let newline = source[start..].find('\n');
        let mut end = newline.map_or(source.len(), |offset| start + offset);
        if end > start && source.as_bytes()[end - 1] == b'\r' {
            end -= 1;
        }
        lines.push((start, end));
        match newline {
            Some(offset) => start += offset + 1,
            None => break,
        }
    }
    lines
}

fn trim_range(source: &str, (start, end): (usize, usize)) -> Option<(usize, usize)> {
    let slice = &source[start..end];
    let trimmed_start = slice.trim_start();
    let leading = slice.len() - trimmed_start.len();
    let trimmed = trimmed_start.trim_end();
    if trimmed.is_empty() {
        None
    } else {
        let start = start + leading;
        Some((start, start + trimmed.len()))
    }
}

#[derive(Clone, Copy)]
struct Attribute {
    before_end: usize,
    content_start: usize,
    content_end: usize,
    span: SourceSpan,
}

fn split_attribute(source: &str, start: usize, end: usize) -> Option<Attribute> {
    let slice = &source[start..end];
    if !slice.ends_with('}') {
        return None;
    }
    let open = slice.rfind('{')?;
    let before = &slice[..open];
    if !before.chars().next_back().is_some_and(char::is_whitespace) {
        return None;
    }
    let before_end = start + before.trim_end().len();
    Some(Attribute {
        before_end,
        content_start: start + open + 1,
        content_end: end - 1,
        span: SourceSpan {
            start: start + open,
            end,
        },
    })
}

fn parse_id_attribute(source: &str, attribute: &Attribute) -> Result<ContentId, Error> {
    let raw = source[attribute.content_start..attribute.content_end].trim();
    let Some(value) = raw.strip_prefix('#') else {
        return Err(Error {
            span: attribute.span,
            kind: ErrorKind::InvalidId {
                value: raw.to_string(),
            },
        });
    };
    ContentId::new(value).map_err(|_| Error {
        span: attribute.span,
        kind: ErrorKind::InvalidId {
            value: value.to_string(),
        },
    })
}

fn parse_formula_attributes(
    source: &str,
    attribute: &Attribute,
) -> Result<(ContentId, String), Error> {
    let raw = source[attribute.content_start..attribute.content_end].trim();
    let Some(rest) = raw.strip_prefix('#') else {
        return Err(Error {
            span: attribute.span,
            kind: ErrorKind::InvalidId {
                value: raw.to_string(),
            },
        });
    };
    let mut parts = rest.splitn(2, char::is_whitespace);
    let id_text = parts.next().unwrap_or_default();
    let id = ContentId::new(id_text).map_err(|_| Error {
        span: attribute.span,
        kind: ErrorKind::InvalidId {
            value: id_text.to_string(),
        },
    })?;
    let remainder = parts.next().map(str::trim).unwrap_or_default();
    if remainder.is_empty() {
        return Err(Error {
            span: attribute.span,
            kind: ErrorKind::MissingFormulaAlt,
        });
    }
    let Some(quoted) = remainder.strip_prefix("alt=") else {
        return Err(syntax(
            attribute.span,
            "formula attributes must be `#id alt=\"accessible text\"`",
        ));
    };
    let Some(alt) = quoted
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
    else {
        return Err(syntax(
            attribute.span,
            "formula alt must be a double-quoted string",
        ));
    };
    if alt.trim().is_empty() {
        return Err(Error {
            span: attribute.span,
            kind: ErrorKind::MissingFormulaAlt,
        });
    }
    if alt.contains('"') || alt.chars().any(|ch| ch.is_control()) {
        return Err(syntax(
            attribute.span,
            "formula alt must not contain quotes or control characters",
        ));
    }
    Ok((id, alt.to_string()))
}

fn register_id(
    seen: &mut HashMap<ContentId, SourceSpan>,
    id: &ContentId,
    span: SourceSpan,
) -> Result<(), Error> {
    if seen.insert(id.clone(), span).is_some() {
        return Err(Error {
            span,
            kind: ErrorKind::DuplicateId { id: id.clone() },
        });
    }
    Ok(())
}

fn parse_inline(
    source: &str,
    start: usize,
    end: usize,
    pending_references: &mut Vec<(SourceSpan, ContentId)>,
) -> Result<Vec<Inline>, Error> {
    let text = &source[start..end];
    let bytes = text.as_bytes();
    let mut inlines = Vec::new();
    let mut cursor = 0;
    let mut text_start = 0;
    let mut text_buffer = String::new();

    while cursor < text.len() {
        let Some(open) = find_inline_marker(text, cursor) else {
            text_buffer.push_str(&text[cursor..]);
            break;
        };
        if open > cursor {
            text_buffer.push_str(&text[cursor..open]);
            cursor = open;
        }

        if bytes[cursor] == b'\\' {
            // `find_inline_marker` only returns a backslash immediately before `$`.
            text_buffer.push('$');
            cursor += 2;
            continue;
        }

        if bytes[cursor] == b'[' {
            push_inline_text(
                &mut inlines,
                &mut text_buffer,
                SourceSpan {
                    start: start + text_start,
                    end: start + cursor,
                },
            );
            let Some(label_separator) = text[cursor + 1..].find("](").map(|at| cursor + 1 + at)
            else {
                return Err(syntax(
                    SourceSpan {
                        start: start + cursor,
                        end,
                    },
                    "reference must look like `[label](#section-id)`",
                ));
            };
            let label = &text[cursor + 1..label_separator];
            if label.trim().is_empty() {
                return Err(syntax(
                    SourceSpan {
                        start: start + cursor,
                        end: start + label_separator + 2,
                    },
                    "reference label must not be empty",
                ));
            }
            let target_start = label_separator + 2;
            let Some(close_offset) = text[target_start..].find(')') else {
                return Err(syntax(
                    SourceSpan {
                        start: start + cursor,
                        end,
                    },
                    "reference is missing its closing `)`",
                ));
            };
            let target_end = target_start + close_offset;
            let target_text = &text[target_start..target_end];
            let Some(target_id) = target_text.strip_prefix('#') else {
                return Err(syntax(
                    SourceSpan {
                        start: start + cursor,
                        end: start + target_end + 1,
                    },
                    "reference target must start with `#`",
                ));
            };
            let target = ContentId::new(target_id).map_err(|_| Error {
                span: SourceSpan {
                    start: start + target_start + 1,
                    end: start + target_end,
                },
                kind: ErrorKind::InvalidId {
                    value: target_id.to_string(),
                },
            })?;
            let span = SourceSpan {
                start: start + cursor,
                end: start + target_end + 1,
            };
            pending_references.push((span, target.clone()));
            inlines.push(Inline::Reference {
                label: label.to_string(),
                target,
                span,
            });
            cursor = target_end + 1;
            text_start = cursor;
            continue;
        }

        // A single unescaped dollar sign starts inline math unless it is a
        // double-dollar block delimiter or ordinary monetary text.
        if bytes.get(cursor + 1) == Some(&b'$') {
            return Err(syntax(
                SourceSpan {
                    start: start + cursor,
                    end: start + cursor + 2,
                },
                "double-dollar math is only supported as a standalone block",
            ));
        }
        match parse_inline_math(text, start, end, cursor)? {
            Some((inline, next)) => {
                push_inline_text(
                    &mut inlines,
                    &mut text_buffer,
                    SourceSpan {
                        start: start + text_start,
                        end: start + cursor,
                    },
                );
                inlines.push(inline);
                cursor = next;
                text_start = cursor;
            }
            None => {
                text_buffer.push('$');
                cursor += 1;
            }
        }
    }

    push_inline_text(
        &mut inlines,
        &mut text_buffer,
        SourceSpan {
            start: start + text_start,
            end,
        },
    );
    Ok(inlines)
}

fn find_inline_marker(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    for (offset, character) in text[from..].char_indices() {
        let at = from + offset;
        match character {
            '[' | '$' => return Some(at),
            '\\' if bytes.get(at + 1) == Some(&b'$') => return Some(at),
            _ => {}
        }
    }
    None
}

fn push_inline_text(inlines: &mut Vec<Inline>, buffer: &mut String, span: SourceSpan) {
    if !buffer.is_empty() {
        inlines.push(Inline::Text {
            text: std::mem::take(buffer),
            span,
        });
    }
}

fn parse_inline_math(
    text: &str,
    start: usize,
    end: usize,
    open: usize,
) -> Result<Option<(Inline, usize)>, Error> {
    let bytes = text.as_bytes();
    let mut cursor = open + 1;
    let close = loop {
        if cursor >= bytes.len() {
            break None;
        }
        if bytes[cursor] == b'\\' && bytes.get(cursor + 1) == Some(&b'$') {
            cursor += 2;
            continue;
        }
        if bytes[cursor] == b'$' {
            break Some(cursor);
        }
        cursor += 1;
    };
    let Some(close) = close else {
        if looks_like_currency(text, open) {
            return Ok(None);
        }
        return Err(syntax(
            SourceSpan {
                start: start + open,
                end,
            },
            "inline math is missing its closing `$`",
        ));
    };
    let span = SourceSpan {
        start: start + open,
        end: start + close + 1,
    };
    if bytes
        .get(close + 1)
        .is_some_and(|byte| byte.is_ascii_digit())
    {
        if looks_like_currency(text, open) {
            return Ok(None);
        }
        return Err(Error {
            span,
            kind: ErrorKind::InvalidFormula,
        });
    }
    let expression = text[open + 1..close].trim();
    match formula::parse_formula(expression) {
        Ok(expr) => {
            let alt = expr.accessible_name();
            Ok(Some((
                Inline::Math {
                    source: expression.to_string(),
                    alt,
                    expr,
                    span,
                },
                close + 1,
            )))
        }
        Err(()) => {
            if looks_like_currency(text, open) {
                Ok(None)
            } else {
                Err(Error {
                    span,
                    kind: ErrorKind::InvalidFormula,
                })
            }
        }
    }
}

fn looks_like_currency(text: &str, open: usize) -> bool {
    let bytes = text.as_bytes();
    let mut cursor = open + 1;
    if !bytes.get(cursor).is_some_and(|byte| byte.is_ascii_digit()) {
        return false;
    }
    while bytes
        .get(cursor)
        .is_some_and(|byte| byte.is_ascii_digit() || matches!(*byte, b',' | b'.'))
    {
        cursor += 1;
    }
    if bytes
        .get(cursor)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'\\'))
    {
        return false;
    }
    let mut next = cursor;
    while bytes
        .get(next)
        .is_some_and(|byte| byte.is_ascii_whitespace())
    {
        next += 1;
    }
    !bytes.get(next).is_some_and(|byte| {
        matches!(
            *byte,
            b'+' | b'-' | b'*' | b'/' | b'=' | b'<' | b'>' | b'^' | b'_' | b'(' | b'{'
        )
    })
}

fn is_block_start(line: &str) -> bool {
    line.starts_with("## ")
        || line.starts_with(":::")
        || line.starts_with("![")
        || line.starts_with("$$")
}

fn syntax(span: SourceSpan, message: &str) -> Error {
    Error {
        span,
        kind: ErrorKind::Syntax {
            message: message.to_string(),
        },
    }
}

impl Document {
    /// Roles actually present in this restricted Markdown document.
    ///
    /// The legacy model has one heading level (`h1` uses `H`), plus optional
    /// figure captions, note bodies and standalone formula descriptions. It
    /// never invents multi-level chapter heading roles.
    pub fn recipe_roles(&self) -> recipe::DocumentRoleSet {
        let mut roles = Vec::new();
        roles.push(recipe::StyleRole::Body);
        if !self.sections.is_empty() {
            roles.push(recipe::StyleRole::Heading1);
        }
        let mut has_caption = false;
        let mut has_note = false;
        let mut has_formula = false;
        for block in self.sections.iter().flat_map(|section| &section.blocks) {
            match block {
                Block::Figure(_) => has_caption = true,
                Block::Note(_) => has_note = true,
                Block::Formula(_) => has_formula = true,
                Block::Paragraph(_) => {}
            }
        }
        if has_caption {
            roles.push(recipe::StyleRole::Caption);
        }
        if has_note {
            roles.push(recipe::StyleRole::NoteBody);
        }
        if has_formula {
            roles.push(recipe::StyleRole::DisplayMathDescription);
        }
        recipe::DocumentRoleSet::new(recipe::DocumentKind::Markdown, roles)
    }
}

impl ChapterDocument {
    /// Roles actually present in this hierarchical chapter document.
    ///
    /// Chapter headings use `h1`/`h2`/`h3`, image tables use their group
    /// caption role, and the chapter carrier has no note or standalone formula
    /// block role. A recipe never fabricates those absent roles for a chapter.
    pub fn recipe_roles(&self) -> recipe::DocumentRoleSet {
        let mut roles = Vec::new();
        roles.push(recipe::StyleRole::Body);
        let mut has_heading1 = false;
        let mut has_heading2 = false;
        let mut has_heading3 = false;
        let mut has_caption = false;
        for section in self.sections() {
            match section.level() {
                1 => has_heading1 = true,
                2 => has_heading2 = true,
                3 => has_heading3 = true,
                _ => {}
            }
            for block in section.blocks() {
                if matches!(block, ChapterBlock::Paragraph(_)) {
                    // Body is already the base role.
                } else if matches!(block, ChapterBlock::ImageTable(_)) {
                    has_caption = true;
                }
            }
        }
        if has_heading1 {
            roles.push(recipe::StyleRole::Heading1);
        }
        if has_heading2 {
            roles.push(recipe::StyleRole::Heading2);
        }
        if has_heading3 {
            roles.push(recipe::StyleRole::Heading3);
        }
        if has_caption {
            roles.push(recipe::StyleRole::Caption);
        }
        recipe::DocumentRoleSet::new(recipe::DocumentKind::Chapter, roles)
    }
}
