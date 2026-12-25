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
//!   The expression uses a small ASCII grammar of identifiers, numbers,
//!   `+ - * / = < > <= >=`, parentheses, braces, function calls, `^` and `_`;
//!   the accessible alternative is required and non-empty.
//! - An inline reference is `[label](#section-id)` and must target a section
//!   in the same document. Text outside references is retained verbatim.
//!
//! A paragraph or note may contain references; a formula and figure are
//! single-line blocks. IDs must be ASCII-letter-prefixed and may contain ASCII
//! letters, digits, `-` and `_`.

#![forbid(unsafe_code)]

mod html_emit;
mod locator;
mod typst_emit;

pub use html_emit::{HtmlEdition, emit_html};
pub use locator::{
    Bookmark, EditionKind, LayoutMap, LayoutNode, LocateError, Located, NodeKind, TextRange,
    resolve,
};
pub use typst_emit::{TypstEdition, emit_typst};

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

/// Concrete typography, colour and type-size configuration shared by both editions.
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

/// Configuration or profile failure while emitting an edition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditionError {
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
            if expression.is_empty() || !valid_formula(expression) {
                return Err(Error {
                    span: line_span,
                    kind: ErrorKind::InvalidFormula,
                });
            }
            register_id(&mut seen_ids, &id, line_span)?;
            let section = sections.last_mut().expect("a section exists");
            section.span.end = line_end;
            section.blocks.push(Block::Formula(Formula {
                id,
                span: line_span,
                source: expression.to_string(),
                alt,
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
    let mut inlines = Vec::new();
    let mut cursor = 0;

    while let Some(offset) = text[cursor..].find('[') {
        let open = cursor + offset;
        if open > cursor {
            inlines.push(Inline::Text {
                text: text[cursor..open].to_string(),
                span: SourceSpan {
                    start: start + cursor,
                    end: start + open,
                },
            });
        }
        let Some(label_separator) = text[open + 1..].find("](").map(|at| open + 1 + at) else {
            return Err(syntax(
                SourceSpan {
                    start: start + open,
                    end,
                },
                "reference must look like `[label](#section-id)`",
            ));
        };
        let label = &text[open + 1..label_separator];
        if label.trim().is_empty() {
            return Err(syntax(
                SourceSpan {
                    start: start + open,
                    end: start + label_separator + 2,
                },
                "reference label must not be empty",
            ));
        }
        let target_start = label_separator + 2;
        let Some(close_offset) = text[target_start..].find(')') else {
            return Err(syntax(
                SourceSpan {
                    start: start + open,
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
                    start: start + open,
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
            start: start + open,
            end: start + target_end + 1,
        };
        pending_references.push((span, target.clone()));
        inlines.push(Inline::Reference {
            label: label.to_string(),
            target,
            span,
        });
        cursor = target_end + 1;
    }

    if cursor < text.len() {
        inlines.push(Inline::Text {
            text: text[cursor..].to_string(),
            span: SourceSpan {
                start: start + cursor,
                end,
            },
        });
    }
    Ok(inlines)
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

fn valid_formula(source: &str) -> bool {
    if source.is_empty() || !source.is_ascii() {
        return false;
    }
    let mut parser = FormulaParser {
        input: source.as_bytes(),
        position: 0,
    };
    parser.skip_whitespace();
    if !parser.parse_expression() {
        return false;
    }
    parser.skip_whitespace();
    parser.position == parser.input.len()
}

struct FormulaParser<'a> {
    input: &'a [u8],
    position: usize,
}

impl FormulaParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.input.get(self.position).copied()
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.position += 1;
        }
    }

    fn consume(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn parse_expression(&mut self) -> bool {
        self.parse_relation()
    }

    fn parse_relation(&mut self) -> bool {
        if !self.parse_additive() {
            return false;
        }
        self.skip_whitespace();
        if matches!(self.peek(), Some(b'=' | b'<' | b'>')) {
            self.position += 1;
            let _ = self.consume(b'=');
            self.skip_whitespace();
            return self.parse_additive();
        }
        true
    }

    fn parse_additive(&mut self) -> bool {
        if !self.parse_multiplicative() {
            return false;
        }
        loop {
            self.skip_whitespace();
            if !matches!(self.peek(), Some(b'+' | b'-')) {
                return true;
            }
            self.position += 1;
            if !self.parse_multiplicative() {
                return false;
            }
        }
    }

    fn parse_multiplicative(&mut self) -> bool {
        if !self.parse_unary() {
            return false;
        }
        loop {
            self.skip_whitespace();
            if !matches!(self.peek(), Some(b'*' | b'/')) {
                return true;
            }
            self.position += 1;
            if !self.parse_unary() {
                return false;
            }
        }
    }

    fn parse_unary(&mut self) -> bool {
        self.skip_whitespace();
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.position += 1;
            return self.parse_unary();
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> bool {
        if !self.parse_primary() {
            return false;
        }
        self.skip_whitespace();
        if matches!(self.peek(), Some(b'^' | b'_')) {
            self.position += 1;
            return self.parse_unary();
        }
        true
    }

    fn parse_primary(&mut self) -> bool {
        self.skip_whitespace();
        match self.peek() {
            Some(byte) if byte.is_ascii_alphabetic() => {
                self.position += 1;
                while self.peek().is_some_and(|next| next.is_ascii_alphanumeric()) {
                    self.position += 1;
                }
                self.skip_whitespace();
                if self.consume(b'(') {
                    loop {
                        self.skip_whitespace();
                        if !self.parse_expression() {
                            return false;
                        }
                        self.skip_whitespace();
                        if self.consume(b')') {
                            return true;
                        }
                        if !self.consume(b',') {
                            return false;
                        }
                    }
                }
                true
            }
            Some(byte) if byte.is_ascii_digit() => {
                while self.peek().is_some_and(|next| next.is_ascii_digit()) {
                    self.position += 1;
                }
                if self.peek() == Some(b'.') {
                    self.position += 1;
                    if !self.peek().is_some_and(|next| next.is_ascii_digit()) {
                        return false;
                    }
                    while self.peek().is_some_and(|next| next.is_ascii_digit()) {
                        self.position += 1;
                    }
                }
                true
            }
            Some(b'(') => {
                self.position += 1;
                if !self.parse_expression() {
                    return false;
                }
                self.skip_whitespace();
                self.consume(b')')
            }
            Some(b'{') => {
                self.position += 1;
                if !self.parse_expression() {
                    return false;
                }
                self.skip_whitespace();
                self.consume(b'}')
            }
            _ => false,
        }
    }
}
