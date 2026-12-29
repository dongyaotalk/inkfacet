//! Bounded tokenizer and structural reader for the restricted chapter HTML
//! input profile in decision 0022.
//!
//! This module never invokes a browser, a DOM implementation or a
//! regular-expression tag stripper. It scans a decoded UTF-8 fragment into
//! bounded tokens, builds a small restricted tree with an explicit depth
//! stack, then validates the exact wrapper, heading, paragraph, figure-group,
//! caption-marker and image-wrapper grammar before constructing the shared
//! `inkfacet-content` chapter model. Every rejection records both decoded HTML
//! byte offsets and the corresponding raw-input range through `SourceMap`.

use std::collections::HashSet;
use std::fmt;

use inkfacet_content::{
    ChapterBlock, ChapterDocument, ChapterError, ChapterErrorKind, ChapterImagePart,
    ChapterImageTable, ChapterLimits, ChapterParagraph, ChapterSection, ImagePath, Inline,
    SourceSpan as ContentSourceSpan,
};

use crate::normalize::{NormalizeErrorKind, NormalizedText, normalize_text};
use crate::source::{SourceMap, SourceSpan};
use crate::{DecodeError, DecodedChapter, InputFormat, Limits, decode, decode_with_limits};

/// Default maximum element nesting depth, counting top-level wrappers as one.
pub const DEFAULT_MAX_HTML_DEPTH: usize = 16;
/// Default maximum number of markup tokens, including text runs and rejected markup.
pub const DEFAULT_MAX_HTML_TOKENS: usize = 100_000;
/// Default maximum attributes on one element.
pub const DEFAULT_MAX_HTML_ATTRIBUTES_PER_ELEMENT: usize = 16;
/// Default maximum bytes in one attribute value.
pub const DEFAULT_MAX_HTML_ATTRIBUTE_BYTES: usize = 4_096;
/// Default cumulative decoded text byte ceiling.
pub const DEFAULT_MAX_HTML_TEXT_BYTES: usize = 16 * 1024 * 1024;
/// Default maximum image parts in one figure group.
pub const DEFAULT_MAX_CHAPTER_PARTS_PER_GROUP: usize = 32;
/// Default maximum image reference occurrences in one chapter.
pub const DEFAULT_MAX_CHAPTER_IMAGE_REFERENCES: usize = 4_096;
/// Default maximum raw UTF-8 key bytes.
pub const DEFAULT_MAX_CHAPTER_KEY_BYTES: usize = 128;

/// Caller-selected limits for restricted chapter HTML parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HtmlLimits {
    /// Maximum element nesting depth, counting top-level wrappers as one.
    pub max_depth: usize,
    /// Maximum markup tokens, including text runs and rejected markup.
    pub max_tokens: usize,
    /// Maximum attributes on one element.
    pub max_attributes_per_element: usize,
    /// Maximum bytes in one attribute value.
    pub max_attribute_bytes: usize,
    /// Maximum cumulative decoded text bytes across the document.
    pub max_text_bytes: usize,
    /// Maximum section count.
    pub max_sections: usize,
    /// Maximum block count (paragraphs plus figure groups).
    pub max_blocks: usize,
    /// Maximum raw key bytes, additionally capped by the shared model's 128-byte cap.
    pub max_key_bytes: usize,
    /// Maximum image parts in one figure group.
    pub max_parts_per_group: usize,
    /// Maximum image reference occurrences in one chapter.
    pub max_image_references: usize,
}

impl Default for HtmlLimits {
    fn default() -> Self {
        Self {
            max_depth: DEFAULT_MAX_HTML_DEPTH,
            max_tokens: DEFAULT_MAX_HTML_TOKENS,
            max_attributes_per_element: DEFAULT_MAX_HTML_ATTRIBUTES_PER_ELEMENT,
            max_attribute_bytes: DEFAULT_MAX_HTML_ATTRIBUTE_BYTES,
            max_text_bytes: DEFAULT_MAX_HTML_TEXT_BYTES,
            max_sections: inkfacet_content::DEFAULT_MAX_CHAPTER_SECTIONS,
            max_blocks: inkfacet_content::DEFAULT_MAX_CHAPTER_BLOCKS,
            max_key_bytes: DEFAULT_MAX_CHAPTER_KEY_BYTES,
            max_parts_per_group: DEFAULT_MAX_CHAPTER_PARTS_PER_GROUP,
            max_image_references: DEFAULT_MAX_CHAPTER_IMAGE_REFERENCES,
        }
    }
}

/// Which parsing budget was exceeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HtmlLimitKind {
    /// Element nesting depth.
    Depth,
    /// Markup token count.
    Tokens,
    /// Attributes per element.
    AttributesPerElement,
    /// Bytes in one attribute value.
    AttributeBytes,
    /// Cumulative decoded text bytes.
    TextBytes,
    /// Section count.
    Sections,
    /// Block count.
    Blocks,
    /// Raw key bytes.
    KeyBytes,
    /// Image parts per figure group.
    PartsPerGroup,
    /// Image reference occurrences per chapter.
    ImageReferences,
}

impl fmt::Display for HtmlLimitKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Depth => "markup nesting depth limit exceeded",
            Self::Tokens => "markup token limit exceeded",
            Self::AttributesPerElement => "attributes-per-element limit exceeded",
            Self::AttributeBytes => "attribute value byte limit exceeded",
            Self::TextBytes => "decoded text byte limit exceeded",
            Self::Sections => "section limit exceeded",
            Self::Blocks => "block limit exceeded",
            Self::KeyBytes => "raw key byte limit exceeded",
            Self::PartsPerGroup => "image parts-per-group limit exceeded",
            Self::ImageReferences => "image reference limit exceeded",
        })
    }
}

/// Typed reason for rejecting a restricted chapter HTML fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HtmlErrorKind {
    /// A configured construction budget was exceeded.
    Limit(HtmlLimitKind),
    /// A disallowed raw control character appeared outside UTF-8 whitespace.
    ControlCharacter,
    /// A tag or attribute is not a recognized restricted token.
    InvalidToken,
    /// Input ended before the current token or element was complete.
    UnexpectedEnd,
    /// A comment, declaration or processing instruction appeared.
    UnsupportedMarkup,
    /// A script, style, frame, embedded or active element appeared.
    ActiveMarkup,
    /// An element outside the restricted token set appeared.
    UnknownElement,
    /// A known restricted element appeared in the wrong structural position.
    UnexpectedElement,
    /// An attribute outside the restricted attribute set appeared.
    UnknownAttribute,
    /// A known restricted attribute appeared on the wrong element.
    UnexpectedAttribute,
    /// An event-handler attribute such as `onclick` appeared.
    EventAttribute,
    /// A `style` attribute appeared.
    StyleAttribute,
    /// An external-link attribute such as `href` appeared.
    ExternalLinkAttribute,
    /// The same attribute name appeared twice on one element.
    DuplicateAttribute,
    /// A required attribute was absent.
    MissingAttribute,
    /// An attribute value did not match the restricted grammar.
    InvalidAttributeValue,
    /// A display or placement attribute was present with non-empty text.
    NonEmptyOptionalAttribute,
    /// Both image source attributes were empty.
    EmptyImageSource,
    /// Non-empty `src` and `data-src` values differed.
    ConflictingImageSource,
    /// The resolved image path is not a controlled relative path.
    InvalidImagePath,
    /// No section wrapper was present.
    EmptyDocument,
    /// A section, paragraph or caption key was empty.
    InvalidKey,
    /// A section title was empty or whitespace-only.
    EmptyTitle,
    /// A paragraph had no visible text.
    EmptyParagraph,
    /// A figure caption was empty or whitespace-only.
    EmptyCaption,
    /// A figure group had no caption heading.
    MissingCaption,
    /// A figure group had no empty placeholder heading.
    MissingPlaceholder,
    /// An empty heading placeholder contained text or elements.
    NonEmptyPlaceholder,
    /// A figure group had no image parts.
    EmptyImageTable,
    /// An image wrapper contained no image.
    MissingImage,
    /// An image appeared outside an image wrapper in a figure group.
    OrphanImage,
    /// A section or block key repeated in its domain.
    DuplicateKey,
    /// The first section heading was not level one.
    FirstSectionNotLevelOne,
    /// A second level-one root heading appeared.
    MultipleMainHeadings,
    /// A heading level jumped by more than one.
    SkippedHeadingLevel,
    /// A wrapper did not start with exactly one heading.
    MissingSectionHeading,
    /// A closing tag did not match the currently open element.
    MismatchedClosingTag,
    /// A closing tag had no matching open element.
    UnexpectedClosingTag,
    /// An element remained open at end of input.
    UnclosedElement,
    /// A non-void element used self-closing syntax or a void element was malformed.
    InvalidSelfClosing,
    /// Non-whitespace text appeared outside a paragraph, heading, caption or root whitespace.
    UnexpectedText,
    /// A text character reference was invalid.
    Entity(NormalizeErrorKind),
    /// The shared chapter model rejected the validated tree.
    Chapter(ChapterErrorKind),
}

impl fmt::Display for HtmlErrorKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(kind) => write!(formatter, "{kind}"),
            Self::Entity(kind) => write!(formatter, "invalid text reference: {kind}"),
            Self::Chapter(kind) => write!(formatter, "shared chapter model rejected input: {kind}"),
            Self::ControlCharacter => formatter.write_str("disallowed raw control character"),
            Self::InvalidToken => formatter.write_str("invalid restricted HTML token"),
            Self::UnexpectedEnd => formatter.write_str("unexpected end of restricted HTML"),
            Self::UnsupportedMarkup => {
                formatter.write_str("unsupported markup declaration or comment")
            }
            Self::ActiveMarkup => formatter.write_str("active or embedded markup is forbidden"),
            Self::UnknownElement => formatter.write_str("unknown element in restricted HTML"),
            Self::UnexpectedElement => {
                formatter.write_str("element is not allowed in this position")
            }
            Self::UnknownAttribute => formatter.write_str("unknown attribute in restricted HTML"),
            Self::UnexpectedAttribute => {
                formatter.write_str("attribute is not allowed on this element")
            }
            Self::EventAttribute => formatter.write_str("event-handler attribute is forbidden"),
            Self::StyleAttribute => formatter.write_str("style attribute is forbidden"),
            Self::ExternalLinkAttribute => {
                formatter.write_str("external-link attribute is forbidden")
            }
            Self::DuplicateAttribute => formatter.write_str("duplicate attribute on one element"),
            Self::MissingAttribute => formatter.write_str("required attribute is missing"),
            Self::InvalidAttributeValue => {
                formatter.write_str("invalid restricted attribute value")
            }
            Self::NonEmptyOptionalAttribute => {
                formatter.write_str("optional attribute must be omitted or empty")
            }
            Self::EmptyImageSource => formatter.write_str("both src and data-src are empty"),
            Self::ConflictingImageSource => formatter.write_str("src and data-src conflict"),
            Self::InvalidImagePath => {
                formatter.write_str("image path is not a controlled relative path")
            }
            Self::EmptyDocument => formatter.write_str("chapter fragment has no section wrapper"),
            Self::InvalidKey => formatter.write_str("section or block key is empty"),
            Self::EmptyTitle => formatter.write_str("section title is empty"),
            Self::EmptyParagraph => formatter.write_str("paragraph has no visible text"),
            Self::EmptyCaption => formatter.write_str("figure caption is empty"),
            Self::MissingCaption => formatter.write_str("figure group has no caption heading"),
            Self::MissingPlaceholder => {
                formatter.write_str("figure group has no empty heading placeholder")
            }
            Self::NonEmptyPlaceholder => {
                formatter.write_str("empty heading placeholder is not empty")
            }
            Self::EmptyImageTable => formatter.write_str("figure group has no image parts"),
            Self::MissingImage => formatter.write_str("image wrapper has no image"),
            Self::OrphanImage => formatter.write_str("image is outside an image wrapper"),
            Self::DuplicateKey => formatter.write_str("duplicate section or block key"),
            Self::FirstSectionNotLevelOne => {
                formatter.write_str("first section heading must be h1")
            }
            Self::MultipleMainHeadings => formatter.write_str("multiple level-one root headings"),
            Self::SkippedHeadingLevel => {
                formatter.write_str("heading level jumps by more than one")
            }
            Self::MissingSectionHeading => {
                formatter.write_str("section wrapper lacks its single leading heading")
            }
            Self::MismatchedClosingTag => formatter.write_str("misnested closing tag"),
            Self::UnexpectedClosingTag => formatter.write_str("closing tag has no open element"),
            Self::UnclosedElement => {
                formatter.write_str("element is not closed before end of input")
            }
            Self::InvalidSelfClosing => {
                formatter.write_str("self-closing syntax is not allowed for this element")
            }
            Self::UnexpectedText => formatter.write_str("non-whitespace text is not allowed here"),
        }
    }
}

/// A rejected chapter HTML fragment with both decoded and original spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlError {
    kind: HtmlErrorKind,
    html_span: SourceSpan,
    input_span: SourceSpan,
}

impl HtmlError {
    /// Typed rejection reason.
    pub fn kind(&self) -> &HtmlErrorKind {
        &self.kind
    }

    /// Exact byte range in the decoded HTML fragment.
    pub const fn html_span(&self) -> SourceSpan {
        self.html_span
    }

    /// Exact byte range in the original raw input carrier.
    pub const fn input_span(&self) -> SourceSpan {
        self.input_span
    }
}

impl fmt::Display for HtmlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} (HTML bytes {}..{}, input bytes {}..{})",
            self.kind,
            self.html_span.start(),
            self.html_span.end(),
            self.input_span.start(),
            self.input_span.end()
        )
    }
}

impl std::error::Error for HtmlError {}

/// Failure decoding, parsing or validating one chapter input carrier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChapterImportError {
    /// Raw input decoding, UTF-8 or envelope validation failed.
    Decode(DecodeError),
    /// Restricted HTML parsing or shared-model validation failed.
    Html(HtmlError),
}

impl fmt::Display for ChapterImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => error.fmt(formatter),
            Self::Html(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ChapterImportError {}

impl From<DecodeError> for ChapterImportError {
    fn from(error: DecodeError) -> Self {
        Self::Decode(error)
    }
}

impl From<HtmlError> for ChapterImportError {
    fn from(error: HtmlError) -> Self {
        Self::Html(error)
    }
}

#[derive(Clone, Debug)]
struct RawError {
    kind: HtmlErrorKind,
    span: SourceSpan,
}

impl RawError {
    fn new(kind: HtmlErrorKind, span: SourceSpan) -> Self {
        Self { kind, span }
    }
}

fn span(start: usize, end: usize) -> SourceSpan {
    SourceSpan::new(start, end).expect("ordered span")
}

fn content_span(span: SourceSpan) -> ContentSourceSpan {
    ContentSourceSpan::new(span.start(), span.end()).expect("valid content span")
}

fn map_span(map: &SourceMap, span: SourceSpan) -> SourceSpan {
    map.source_span_or_point(span).unwrap_or_else(|_| {
        let point = map.source_point(span.start()).unwrap_or(0);
        self::span(point, point)
    })
}

fn finish_error(map: &SourceMap, error: RawError) -> HtmlError {
    HtmlError {
        kind: error.kind,
        html_span: error.span,
        input_span: map_span(map, error.span),
    }
}

fn chapter_error(error: ChapterError) -> RawError {
    RawError::new(
        HtmlErrorKind::Chapter(error.kind),
        span(error.span.start, error.span.end),
    )
}

fn disallowed_control(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
}

fn validate_raw_characters(html: &str) -> Result<(), RawError> {
    for (index, character) in html.char_indices() {
        if disallowed_control(character) {
            return Err(RawError::new(
                HtmlErrorKind::ControlCharacter,
                span(index, index + character.len_utf8()),
            ));
        }
    }
    Ok(())
}

fn is_html_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r')
}

fn is_all_html_whitespace(text: &str) -> bool {
    text.chars().all(is_html_whitespace)
}

fn is_ascii_name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic()
}

fn is_tag_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

fn is_attr_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b':')
}

fn is_known_attribute(name: &str) -> bool {
    matches!(
        name,
        "class"
            | "data-id"
            | "id"
            | "anchor"
            | "role"
            | "data-image"
            | "src"
            | "data-src"
            | "type"
            | "display"
            | "placement"
    )
}

#[derive(Clone, Debug)]
struct Attribute<'a> {
    name: &'a str,
    value: &'a str,
    span: SourceSpan,
    value_span: SourceSpan,
}

#[derive(Clone, Debug)]
struct StartTag<'a> {
    name: &'a str,
    attrs: Vec<Attribute<'a>>,
    span: SourceSpan,
    self_closing: bool,
}

#[derive(Clone, Debug)]
enum Token<'a> {
    Text { span: SourceSpan },
    Start(StartTag<'a>),
    End { name: &'a str, span: SourceSpan },
}

struct Tokenizer<'a> {
    html: &'a str,
    pos: usize,
    limits: HtmlLimits,
    tokens: usize,
}

impl<'a> Tokenizer<'a> {
    fn new(html: &'a str, limits: &HtmlLimits) -> Self {
        Self {
            html,
            pos: 0,
            limits: *limits,
            tokens: 0,
        }
    }

    fn bytes(&self) -> &'a [u8] {
        self.html.as_bytes()
    }

    fn charge_token(&mut self, start: usize) -> Result<(), RawError> {
        let next = self.tokens.checked_add(1).ok_or_else(|| {
            RawError::new(
                HtmlErrorKind::Limit(HtmlLimitKind::Tokens),
                span(start, start + 1),
            )
        })?;
        if next > self.limits.max_tokens {
            return Err(RawError::new(
                HtmlErrorKind::Limit(HtmlLimitKind::Tokens),
                span(start, start + 1),
            ));
        }
        self.tokens = next;
        Ok(())
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.bytes().get(self.pos).copied() {
            if matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_name(&mut self) -> Option<&'a str> {
        let start = self.pos;
        let first = *self.bytes().get(self.pos)?;
        if !is_ascii_name_start(first) {
            return None;
        }
        self.pos += 1;
        while let Some(byte) = self.bytes().get(self.pos).copied() {
            if is_tag_name_byte(byte) {
                self.pos += 1;
            } else {
                break;
            }
        }
        Some(&self.html[start..self.pos])
    }

    fn span_covering_next_char(&self, start: usize, pos: usize) -> SourceSpan {
        let mut end = (pos + 1).min(self.html.len());
        while end < self.html.len() && !self.html.is_char_boundary(end) {
            end += 1;
        }
        span(start, end)
    }

    fn next_token(&mut self) -> Result<Option<Token<'a>>, RawError> {
        let len = self.html.len();
        if self.pos >= len {
            return Ok(None);
        }
        let start = self.pos;
        self.charge_token(start)?;
        if self.bytes()[start] != b'<' {
            while self.pos < len && self.bytes()[self.pos] != b'<' {
                self.pos += 1;
            }
            return Ok(Some(Token::Text {
                span: span(start, self.pos),
            }));
        }
        if self.html[start..].starts_with("<!--") {
            let end = self.html[start + 4..]
                .find("-->")
                .map_or(len, |relative| start + 4 + relative + 3);
            self.pos = end;
            return Err(RawError::new(
                HtmlErrorKind::UnsupportedMarkup,
                span(start, end),
            ));
        }
        if self.html[start..].starts_with("<!") {
            let end = self.html[start + 2..]
                .find('>')
                .map_or(len, |relative| start + 2 + relative + 1);
            self.pos = end;
            return Err(RawError::new(
                HtmlErrorKind::UnsupportedMarkup,
                span(start, end),
            ));
        }
        if self.html[start..].starts_with("<?") {
            let end = self.html[start + 2..]
                .find("?>")
                .map_or(len, |relative| start + 2 + relative + 2);
            self.pos = end;
            return Err(RawError::new(
                HtmlErrorKind::UnsupportedMarkup,
                span(start, end),
            ));
        }
        if self.html[start..].starts_with("</") {
            self.pos = start + 2;
            let Some(name) = self.parse_name() else {
                return Err(RawError::new(
                    HtmlErrorKind::InvalidToken,
                    self.span_covering_next_char(start, self.pos),
                ));
            };
            self.skip_whitespace();
            match self.bytes().get(self.pos).copied() {
                Some(b'>') => {
                    self.pos += 1;
                    return Ok(Some(Token::End {
                        name,
                        span: span(start, self.pos),
                    }));
                }
                None => {
                    return Err(RawError::new(
                        HtmlErrorKind::UnexpectedEnd,
                        span(start, len),
                    ));
                }
                Some(_) => {
                    return Err(RawError::new(
                        HtmlErrorKind::InvalidToken,
                        self.span_covering_next_char(start, self.pos),
                    ));
                }
            }
        }
        if !is_ascii_name_start(self.bytes()[start + 1]) {
            return Err(RawError::new(
                HtmlErrorKind::InvalidToken,
                self.span_covering_next_char(start, start + 1),
            ));
        }
        self.pos = start + 1;
        let name = self.parse_name().expect("validated name start");
        let mut attrs = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(byte) = self.bytes().get(self.pos).copied() else {
                return Err(RawError::new(
                    HtmlErrorKind::UnexpectedEnd,
                    span(start, len),
                ));
            };
            if byte == b'>' {
                self.pos += 1;
                return Ok(Some(Token::Start(StartTag {
                    name,
                    attrs,
                    span: span(start, self.pos),
                    self_closing: false,
                })));
            }
            if byte == b'/' {
                if self.bytes().get(self.pos + 1) == Some(&b'>') {
                    self.pos += 2;
                    return Ok(Some(Token::Start(StartTag {
                        name,
                        attrs,
                        span: span(start, self.pos),
                        self_closing: true,
                    })));
                }
                return Err(RawError::new(
                    HtmlErrorKind::InvalidToken,
                    self.span_covering_next_char(start, self.pos),
                ));
            }
            let attr_start = self.pos;
            while let Some(next) = self.bytes().get(self.pos).copied() {
                if is_attr_name_byte(next) {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == attr_start {
                return Err(RawError::new(
                    HtmlErrorKind::InvalidToken,
                    self.span_covering_next_char(start, self.pos),
                ));
            }
            let attr_name = &self.html[attr_start..self.pos];
            self.skip_whitespace();
            if self.bytes().get(self.pos) != Some(&b'=') {
                return Err(RawError::new(
                    HtmlErrorKind::InvalidToken,
                    self.span_covering_next_char(attr_start, self.pos),
                ));
            }
            self.pos += 1;
            self.skip_whitespace();
            let quote = match self.bytes().get(self.pos).copied() {
                Some(quote @ (b'"' | b'\'')) => quote,
                Some(_) => {
                    return Err(RawError::new(
                        HtmlErrorKind::InvalidToken,
                        self.span_covering_next_char(attr_start, self.pos),
                    ));
                }
                None => {
                    return Err(RawError::new(
                        HtmlErrorKind::UnexpectedEnd,
                        span(start, len),
                    ));
                }
            };
            self.pos += 1;
            let value_start = self.pos;
            while let Some(byte) = self.bytes().get(self.pos).copied() {
                if byte == quote {
                    break;
                }
                self.pos += 1;
            }
            if self.bytes().get(self.pos) != Some(&quote) {
                return Err(RawError::new(
                    HtmlErrorKind::UnexpectedEnd,
                    span(start, len),
                ));
            }
            let value_end = self.pos;
            self.pos += 1;
            let attr_span = span(attr_start, self.pos);
            let value_span = span(value_start, value_end);
            let value = &self.html[value_start..value_end];
            if value.len() > self.limits.max_attribute_bytes {
                return Err(RawError::new(
                    HtmlErrorKind::Limit(HtmlLimitKind::AttributeBytes),
                    attr_span,
                ));
            }
            if attrs.len() >= self.limits.max_attributes_per_element {
                return Err(RawError::new(
                    HtmlErrorKind::Limit(HtmlLimitKind::AttributesPerElement),
                    attr_span,
                ));
            }
            if attrs
                .iter()
                .any(|attr: &Attribute<'a>| attr.name == attr_name)
            {
                return Err(RawError::new(HtmlErrorKind::DuplicateAttribute, attr_span));
            }
            attrs.push(Attribute {
                name: attr_name,
                value,
                span: attr_span,
                value_span,
            });
        }
    }
}

#[derive(Debug)]
struct TreeAttribute<'a> {
    name: &'a str,
    value: &'a str,
    span: SourceSpan,
    value_span: SourceSpan,
}

#[derive(Debug)]
struct TreeElement<'a> {
    name: &'a str,
    attrs: Vec<TreeAttribute<'a>>,
    children: Vec<TreeNode<'a>>,
    open_span: SourceSpan,
    close_span: Option<SourceSpan>,
    span: SourceSpan,
    self_closing: bool,
}

#[derive(Debug)]
enum TreeNode<'a> {
    Element(TreeElement<'a>),
    Text {
        span: SourceSpan,
        normalized: NormalizedText,
    },
}

fn validate_attribute_classification(attrs: &[TreeAttribute<'_>]) -> Result<(), RawError> {
    for attr in attrs {
        let lowered = attr.name.to_ascii_lowercase();
        if lowered.starts_with("on") {
            return Err(RawError::new(HtmlErrorKind::EventAttribute, attr.span));
        }
        if lowered == "style" {
            return Err(RawError::new(HtmlErrorKind::StyleAttribute, attr.span));
        }
        if matches!(
            lowered.as_str(),
            "href" | "srcset" | "action" | "formaction" | "ping" | "xlink:href"
        ) {
            return Err(RawError::new(
                HtmlErrorKind::ExternalLinkAttribute,
                attr.span,
            ));
        }
        if !is_known_attribute(attr.name) {
            return Err(RawError::new(HtmlErrorKind::UnknownAttribute, attr.span));
        }
    }
    Ok(())
}

fn is_active_element(name: &str) -> bool {
    [
        "script", "style", "iframe", "object", "embed", "applet", "link", "meta", "base", "svg",
        "math",
    ]
    .iter()
    .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

fn is_allowed_element(name: &str) -> bool {
    matches!(name, "div" | "h1" | "h2" | "h3" | "h4" | "p" | "img")
}

fn push_child<'a>(stack: &mut [TreeElement<'a>], root: &mut Vec<TreeNode<'a>>, node: TreeNode<'a>) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        root.push(node);
    }
}

fn build_tree<'a>(html: &'a str, limits: &HtmlLimits) -> Result<Vec<TreeNode<'a>>, RawError> {
    validate_raw_characters(html)?;
    let mut tokenizer = Tokenizer::new(html, limits);
    let mut root = Vec::new();
    let mut stack: Vec<TreeElement<'a>> = Vec::new();
    let mut text_bytes = 0usize;

    while let Some(token) = tokenizer.next_token()? {
        match token {
            Token::Text { span: text_span } => {
                let raw = &html[text_span.start()..text_span.end()];
                let normalized = normalize_text(raw, text_span.start()).map_err(|error| {
                    RawError::new(
                        HtmlErrorKind::Entity(error.kind()),
                        span(error.span().start(), error.span().end()),
                    )
                })?;
                let next_text = text_bytes
                    .checked_add(normalized.len())
                    .filter(|total| *total <= limits.max_text_bytes)
                    .ok_or_else(|| {
                        RawError::new(
                            HtmlErrorKind::Limit(HtmlLimitKind::TextBytes),
                            span(text_span.start(), text_span.start() + 1),
                        )
                    })?;
                text_bytes = next_text;
                push_child(
                    &mut stack,
                    &mut root,
                    TreeNode::Text {
                        span: text_span,
                        normalized,
                    },
                );
            }
            Token::Start(tag) => {
                let attrs: Vec<TreeAttribute<'a>> = tag
                    .attrs
                    .into_iter()
                    .map(|attr| TreeAttribute {
                        name: attr.name,
                        value: attr.value,
                        span: attr.span,
                        value_span: attr.value_span,
                    })
                    .collect();
                validate_attribute_classification(&attrs)?;
                if is_active_element(tag.name) {
                    return Err(RawError::new(HtmlErrorKind::ActiveMarkup, tag.span));
                }
                if !is_allowed_element(tag.name) {
                    return Err(RawError::new(HtmlErrorKind::UnknownElement, tag.span));
                }
                let depth = stack.len().saturating_add(1);
                if depth > limits.max_depth {
                    return Err(RawError::new(
                        HtmlErrorKind::Limit(HtmlLimitKind::Depth),
                        tag.span,
                    ));
                }
                let element = TreeElement {
                    name: tag.name,
                    attrs,
                    children: Vec::new(),
                    open_span: tag.span,
                    close_span: None,
                    span: tag.span,
                    self_closing: tag.self_closing,
                };
                if tag.name == "img" || tag.self_closing {
                    push_child(&mut stack, &mut root, TreeNode::Element(element));
                } else {
                    stack.push(element);
                }
            }
            Token::End {
                name,
                span: end_span,
            } => {
                let Some(open) = stack.pop() else {
                    return Err(RawError::new(HtmlErrorKind::UnexpectedClosingTag, end_span));
                };
                if open.name != name {
                    return Err(RawError::new(HtmlErrorKind::MismatchedClosingTag, end_span));
                }
                let mut element = open;
                element.close_span = Some(end_span);
                element.span = span(element.open_span.start(), end_span.end());
                push_child(&mut stack, &mut root, TreeNode::Element(element));
            }
        }
    }
    if let Some(open) = stack.pop() {
        return Err(RawError::new(
            HtmlErrorKind::UnclosedElement,
            open.open_span,
        ));
    }
    Ok(root)
}

fn find_attr<'a, 'b>(element: &'b TreeElement<'a>, name: &str) -> Option<&'b TreeAttribute<'a>> {
    element.attrs.iter().find(|attr| attr.name == name)
}

fn check_attributes(
    element: &TreeElement<'_>,
    allowed: &[&str],
    required: &[&str],
) -> Result<(), RawError> {
    for attr in &element.attrs {
        if !allowed.contains(&attr.name) {
            return Err(RawError::new(HtmlErrorKind::UnexpectedAttribute, attr.span));
        }
    }
    for name in required {
        if find_attr(element, name).is_none() {
            return Err(RawError::new(
                HtmlErrorKind::MissingAttribute,
                element.open_span,
            ));
        }
    }
    Ok(())
}

fn require_not_self_closing(element: &TreeElement<'_>) -> Result<(), RawError> {
    if element.self_closing || element.close_span.is_none() {
        return Err(RawError::new(
            HtmlErrorKind::InvalidSelfClosing,
            element.span,
        ));
    }
    Ok(())
}

fn check_class_tokens(attr: &TreeAttribute<'_>, expected: &[&str]) -> Result<(), RawError> {
    let mut tokens: Vec<&str> = Vec::new();
    for token in attr.value.split_ascii_whitespace() {
        if tokens.contains(&token) {
            return Err(RawError::new(
                HtmlErrorKind::InvalidAttributeValue,
                attr.span,
            ));
        }
        tokens.push(token);
    }
    if tokens.len() != expected.len() || expected.iter().any(|token| !tokens.contains(token)) {
        return Err(RawError::new(
            HtmlErrorKind::InvalidAttributeValue,
            attr.span,
        ));
    }
    Ok(())
}

fn require_value(
    attr: &TreeAttribute<'_>,
    expected: &str,
    kind: HtmlErrorKind,
) -> Result<(), RawError> {
    if attr.value == expected {
        Ok(())
    } else {
        Err(RawError::new(kind, attr.span))
    }
}

fn text_children(element: &TreeElement<'_>) -> Result<String, RawError> {
    let mut text = String::new();
    for child in &element.children {
        match child {
            TreeNode::Text { normalized, .. } => text.push_str(normalized.text()),
            TreeNode::Element(child) => {
                let kind = if child.name == "img" {
                    HtmlErrorKind::OrphanImage
                } else {
                    HtmlErrorKind::UnexpectedElement
                };
                return Err(RawError::new(kind, child.span));
            }
        }
    }
    Ok(text)
}

struct ChapterBuilder<'a> {
    html_len: usize,
    limits: &'a HtmlLimits,
    sections: Vec<ChapterSection>,
    section_keys: HashSet<String>,
    block_keys: HashSet<String>,
    total_blocks: usize,
    last_at_level: [Option<usize>; 4],
    previous_level: u8,
    image_references: usize,
}

impl<'a> ChapterBuilder<'a> {
    fn new(html_len: usize, limits: &'a HtmlLimits) -> Self {
        Self {
            html_len,
            limits,
            sections: Vec::new(),
            section_keys: HashSet::new(),
            block_keys: HashSet::new(),
            total_blocks: 0,
            last_at_level: [None; 4],
            previous_level: 0,
            image_references: 0,
        }
    }

    fn validate_key(
        &self,
        attr: &TreeAttribute<'_>,
        seen: Option<&HashSet<String>>,
    ) -> Result<(), RawError> {
        if attr.value.is_empty() {
            return Err(RawError::new(HtmlErrorKind::InvalidKey, attr.span));
        }
        let limit = self
            .limits
            .max_key_bytes
            .min(inkfacet_content::MAX_CHAPTER_KEY_BYTES);
        if attr.value.len() > limit {
            return Err(RawError::new(
                HtmlErrorKind::Limit(HtmlLimitKind::KeyBytes),
                attr.value_span,
            ));
        }
        if let Some(seen) = seen
            && seen.contains(attr.value)
        {
            return Err(RawError::new(HtmlErrorKind::DuplicateKey, attr.value_span));
        }
        Ok(())
    }

    fn parse_document(mut self, root: &[TreeNode<'_>]) -> Result<ChapterDocument, RawError> {
        for node in root {
            match node {
                TreeNode::Text {
                    span: text_span,
                    normalized,
                } => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                TreeNode::Element(element) => {
                    if element.name != "div" {
                        return Err(RawError::new(
                            HtmlErrorKind::UnexpectedElement,
                            element.span,
                        ));
                    }
                    self.parse_wrapper(element)?;
                }
            }
        }
        if self.sections.is_empty() {
            return Err(RawError::new(HtmlErrorKind::EmptyDocument, span(0, 0)));
        }
        ChapterDocument::new_with_limits(
            content_span(span(0, self.html_len)),
            self.sections,
            ChapterLimits {
                max_sections: self.limits.max_sections,
                max_blocks: self.limits.max_blocks,
            },
        )
        .map_err(chapter_error)
    }

    fn parse_wrapper(&mut self, element: &TreeElement<'_>) -> Result<(), RawError> {
        require_not_self_closing(element)?;
        check_attributes(element, &["class", "data-id"], &["class", "data-id"])?;
        let class_attr = find_attr(element, "class").expect("required class");
        check_class_tokens(class_attr, &["ChapterWrap", "Content"])?;
        let key_attr = find_attr(element, "data-id").expect("required data-id");
        self.validate_key(key_attr, Some(&self.section_keys))?;
        if self.sections.len() >= self.limits.max_sections {
            return Err(RawError::new(
                HtmlErrorKind::Limit(HtmlLimitKind::Sections),
                element.span,
            ));
        }

        let mut children = element.children.iter();
        let heading = loop {
            match children.next() {
                None => {
                    return Err(RawError::new(
                        HtmlErrorKind::MissingSectionHeading,
                        element.span,
                    ));
                }
                Some(TreeNode::Text {
                    span: text_span,
                    normalized,
                }) => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                Some(TreeNode::Element(child)) => {
                    if matches!(child.name, "h1" | "h2" | "h3") {
                        break child;
                    }
                    return Err(RawError::new(
                        HtmlErrorKind::MissingSectionHeading,
                        child.span,
                    ));
                }
            }
        };
        let level = match heading.name {
            "h1" => 1u8,
            "h2" => 2,
            "h3" => 3,
            _ => unreachable!("heading checked"),
        };
        require_not_self_closing(heading)?;
        check_attributes(heading, &["class"], &["class"])?;
        let heading_class = find_attr(heading, "class").expect("required heading class");
        check_class_tokens(heading_class, &["Chapter"])?;
        let title = text_children(heading)?;
        if title.trim().is_empty() {
            return Err(RawError::new(HtmlErrorKind::EmptyTitle, heading.span));
        }
        if self.sections.is_empty() {
            if level != 1 {
                return Err(RawError::new(
                    HtmlErrorKind::FirstSectionNotLevelOne,
                    heading.span,
                ));
            }
        } else if level == 1 {
            return Err(RawError::new(
                HtmlErrorKind::MultipleMainHeadings,
                heading.span,
            ));
        } else if level > self.previous_level.saturating_add(1) {
            return Err(RawError::new(
                HtmlErrorKind::SkippedHeadingLevel,
                heading.span,
            ));
        }
        let parent = if level == 1 {
            None
        } else {
            self.last_at_level[usize::from(level) - 1]
        };

        let mut blocks = Vec::new();
        for child in children {
            match child {
                TreeNode::Text {
                    span: text_span,
                    normalized,
                } => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                TreeNode::Element(child) => {
                    let recognized = match child.name {
                        "p" => true,
                        "div" => self.looks_like_group(child),
                        _ => false,
                    };
                    if !recognized {
                        return Err(match child.name {
                            "img" => RawError::new(HtmlErrorKind::OrphanImage, child.span),
                            _ => RawError::new(HtmlErrorKind::UnexpectedElement, child.span),
                        });
                    }
                    if self.total_blocks >= self.limits.max_blocks {
                        return Err(RawError::new(
                            HtmlErrorKind::Limit(HtmlLimitKind::Blocks),
                            child.span,
                        ));
                    }
                    let block = if child.name == "p" {
                        self.parse_paragraph(child)?
                    } else {
                        self.parse_group(child)?
                    };
                    self.total_blocks = self.total_blocks.saturating_add(1);
                    blocks.push(block);
                }
            }
        }

        let section = ChapterSection::new(
            key_attr.value.to_string(),
            level,
            parent,
            title,
            content_span(element.span),
            blocks,
        )
        .map_err(chapter_error)?;
        let index = self.sections.len();
        self.sections.push(section);
        self.section_keys.insert(key_attr.value.to_string());
        self.last_at_level[usize::from(level)] = Some(index);
        self.previous_level = level;
        Ok(())
    }

    fn looks_like_group(&self, element: &TreeElement<'_>) -> bool {
        if let Some(attr) = find_attr(element, "role")
            && attr.value == "section"
        {
            return true;
        }
        if let Some(attr) = find_attr(element, "class") {
            let mut tokens = attr.value.split_ascii_whitespace();
            if tokens.any(|token| matches!(token, "section" | "figure-center")) {
                return true;
            }
        }
        find_attr(element, "id").is_some() && find_attr(element, "anchor").is_some()
    }

    fn parse_paragraph(&mut self, element: &TreeElement<'_>) -> Result<ChapterBlock, RawError> {
        require_not_self_closing(element)?;
        check_attributes(element, &["id", "anchor"], &["id", "anchor"])?;
        let id_attr = find_attr(element, "id").expect("required id");
        self.validate_key(id_attr, Some(&self.block_keys))?;
        let anchor_attr = find_attr(element, "anchor").expect("required anchor");
        require_value(anchor_attr, "", HtmlErrorKind::InvalidAttributeValue)?;
        let normalized = text_children(element)?;
        if normalized.trim().is_empty() {
            return Err(RawError::new(HtmlErrorKind::EmptyParagraph, element.span));
        }
        let close = element.close_span.expect("non-self-closing close span");
        let inner_span = span(element.open_span.end(), close.start());
        let inline = Inline::Text {
            text: normalized,
            span: content_span(inner_span),
        };
        let paragraph = ChapterParagraph::new(
            id_attr.value.to_string(),
            content_span(element.span),
            vec![inline],
        )
        .map_err(chapter_error)?;
        self.block_keys.insert(id_attr.value.to_string());
        Ok(ChapterBlock::Paragraph(paragraph))
    }

    fn parse_group(&mut self, element: &TreeElement<'_>) -> Result<ChapterBlock, RawError> {
        require_not_self_closing(element)?;
        check_attributes(
            element,
            &["role", "class", "id", "anchor"],
            &["role", "class", "id", "anchor"],
        )?;
        let role_attr = find_attr(element, "role").expect("required role");
        require_value(role_attr, "section", HtmlErrorKind::InvalidAttributeValue)?;
        let class_attr = find_attr(element, "class").expect("required class");
        check_class_tokens(class_attr, &["section", "figure-center"])?;
        let key_attr = find_attr(element, "id").expect("required id");
        self.validate_key(key_attr, Some(&self.block_keys))?;
        let anchor_attr = find_attr(element, "anchor").expect("required anchor");
        require_value(anchor_attr, "", HtmlErrorKind::InvalidAttributeValue)?;

        let mut children = element.children.iter();
        let caption_element = loop {
            match children.next() {
                None => {
                    return Err(RawError::new(HtmlErrorKind::MissingCaption, element.span));
                }
                Some(TreeNode::Text {
                    span: text_span,
                    normalized,
                }) => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                Some(TreeNode::Element(child)) => {
                    if child.name == "h4" {
                        break child;
                    }
                    return Err(RawError::new(HtmlErrorKind::MissingCaption, child.span));
                }
            }
        };
        check_attributes(caption_element, &["role", "class"], &["role", "class"])?;
        let caption_role = find_attr(caption_element, "role").expect("required caption role");
        require_value(caption_role, "figure", HtmlErrorKind::InvalidAttributeValue)?;
        let caption_class = find_attr(caption_element, "class").expect("required caption class");
        check_class_tokens(caption_class, &["figure", "tc"])?;
        if caption_element.self_closing {
            return Err(RawError::new(
                HtmlErrorKind::EmptyCaption,
                caption_element.span,
            ));
        }
        let caption_text = text_children(caption_element)?;
        if caption_text.trim().is_empty() {
            return Err(RawError::new(
                HtmlErrorKind::EmptyCaption,
                caption_element.span,
            ));
        }

        let placeholder_element = loop {
            match children.next() {
                None => {
                    return Err(RawError::new(
                        HtmlErrorKind::MissingPlaceholder,
                        element.span,
                    ));
                }
                Some(TreeNode::Text {
                    span: text_span,
                    normalized,
                }) => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                Some(TreeNode::Element(child)) => {
                    if child.name == "h4" {
                        break child;
                    }
                    return Err(RawError::new(HtmlErrorKind::MissingPlaceholder, child.span));
                }
            }
        };
        check_attributes(placeholder_element, &["role", "class"], &["role", "class"])?;
        let placeholder_role =
            find_attr(placeholder_element, "role").expect("required placeholder role");
        require_value(
            placeholder_role,
            "figure",
            HtmlErrorKind::InvalidAttributeValue,
        )?;
        let placeholder_class =
            find_attr(placeholder_element, "class").expect("required placeholder class");
        check_class_tokens(placeholder_class, &["figure", "tc"])?;
        for child in &placeholder_element.children {
            match child {
                TreeNode::Text { normalized, .. } => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(
                            HtmlErrorKind::NonEmptyPlaceholder,
                            placeholder_element.span,
                        ));
                    }
                }
                TreeNode::Element(child) => {
                    let kind = if child.name == "img" {
                        HtmlErrorKind::OrphanImage
                    } else {
                        HtmlErrorKind::UnexpectedElement
                    };
                    return Err(RawError::new(kind, child.span));
                }
            }
        }

        let mut parts = Vec::new();
        for child in children {
            match child {
                TreeNode::Text {
                    span: text_span,
                    normalized,
                } => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                TreeNode::Element(child) => {
                    if child.name == "img" {
                        return Err(RawError::new(HtmlErrorKind::OrphanImage, child.span));
                    }
                    if child.name != "div" {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedElement, child.span));
                    }
                    if parts.len() >= self.limits.max_parts_per_group {
                        return Err(RawError::new(
                            HtmlErrorKind::Limit(HtmlLimitKind::PartsPerGroup),
                            child.span,
                        ));
                    }
                    if self.image_references >= self.limits.max_image_references {
                        return Err(RawError::new(
                            HtmlErrorKind::Limit(HtmlLimitKind::ImageReferences),
                            child.span,
                        ));
                    }
                    let path = self.parse_image_wrapper(child)?;
                    self.image_references = self.image_references.saturating_add(1);
                    parts.push(ChapterImagePart::new(path, content_span(child.span)));
                }
            }
        }
        if parts.is_empty() {
            return Err(RawError::new(HtmlErrorKind::EmptyImageTable, element.span));
        }
        let table = ChapterImageTable::new(
            key_attr.value.to_string(),
            content_span(element.span),
            caption_text,
            content_span(caption_element.span),
            parts,
        )
        .map_err(chapter_error)?;
        self.block_keys.insert(key_attr.value.to_string());
        Ok(ChapterBlock::ImageTable(table))
    }

    fn parse_image_wrapper(&self, element: &TreeElement<'_>) -> Result<ImagePath, RawError> {
        require_not_self_closing(element)?;
        check_attributes(element, &["data-image"], &["data-image"])?;
        let marker = find_attr(element, "data-image").expect("required data-image");
        require_value(marker, "true", HtmlErrorKind::InvalidAttributeValue)?;
        let mut image = None;
        for child in &element.children {
            match child {
                TreeNode::Text {
                    span: text_span,
                    normalized,
                } => {
                    if !is_all_html_whitespace(normalized.text()) {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedText, *text_span));
                    }
                }
                TreeNode::Element(child) => {
                    if child.name == "img" {
                        if image.is_some() {
                            return Err(RawError::new(
                                HtmlErrorKind::UnexpectedElement,
                                child.span,
                            ));
                        }
                        image = Some(child);
                    } else {
                        return Err(RawError::new(HtmlErrorKind::UnexpectedElement, child.span));
                    }
                }
            }
        }
        let Some(image) = image else {
            return Err(RawError::new(HtmlErrorKind::MissingImage, element.span));
        };
        check_attributes(
            image,
            &["src", "data-src", "type", "display", "placement"],
            &["src", "data-src", "type"],
        )?;
        let kind_attr = find_attr(image, "type").expect("required type");
        require_value(kind_attr, "table", HtmlErrorKind::InvalidAttributeValue)?;
        for optional in ["display", "placement"] {
            if let Some(attr) = find_attr(image, optional)
                && !attr.value.is_empty()
            {
                return Err(RawError::new(
                    HtmlErrorKind::NonEmptyOptionalAttribute,
                    attr.span,
                ));
            }
        }
        let src_attr = find_attr(image, "src").expect("required src");
        let data_attr = find_attr(image, "data-src").expect("required data-src");
        let path_attr = match (src_attr.value.is_empty(), data_attr.value.is_empty()) {
            (true, true) => {
                return Err(RawError::new(
                    HtmlErrorKind::EmptyImageSource,
                    span(
                        src_attr.span.start().min(data_attr.span.start()),
                        src_attr.span.end().max(data_attr.span.end()),
                    ),
                ));
            }
            (false, true) => src_attr,
            (true, false) => data_attr,
            (false, false) => {
                if src_attr.value == data_attr.value {
                    data_attr
                } else {
                    return Err(RawError::new(
                        HtmlErrorKind::ConflictingImageSource,
                        span(
                            src_attr.span.start().min(data_attr.span.start()),
                            src_attr.span.end().max(data_attr.span.end()),
                        ),
                    ));
                }
            }
        };
        ImagePath::new(path_attr.value)
            .map_err(|_| RawError::new(HtmlErrorKind::InvalidImagePath, path_attr.span))
    }
}

fn parse_html_with_map(
    html: &str,
    map: &SourceMap,
    limits: &HtmlLimits,
) -> Result<ChapterDocument, HtmlError> {
    let tree = build_tree(html, limits).map_err(|error| finish_error(map, error))?;
    let builder = ChapterBuilder::new(html.len(), limits);
    builder
        .parse_document(&tree)
        .map_err(|error| finish_error(map, error))
}

/// Parse one already-decoded chapter fragment with explicit HTML limits.
pub fn parse_decoded_chapter_with_limits(
    decoded: &DecodedChapter,
    limits: &HtmlLimits,
) -> Result<ChapterDocument, HtmlError> {
    parse_html_with_map(decoded.content(), decoded.source_map(), limits)
}

/// Parse one already-decoded chapter fragment with default limits.
pub fn parse_decoded_chapter(decoded: &DecodedChapter) -> Result<ChapterDocument, HtmlError> {
    parse_decoded_chapter_with_limits(decoded, &HtmlLimits::default())
}

/// Decode one explicit carrier and map it into the shared chapter model.
pub fn parse_chapter(
    input: &[u8],
    format: InputFormat,
) -> Result<ChapterDocument, ChapterImportError> {
    let decoded = decode(input, format)?;
    parse_decoded_chapter(&decoded).map_err(ChapterImportError::from)
}

/// Decode and parse with explicit decoding and HTML construction limits.
pub fn parse_chapter_with_limits(
    input: &[u8],
    format: InputFormat,
    decode_limits: &Limits,
    html_limits: &HtmlLimits,
) -> Result<ChapterDocument, ChapterImportError> {
    let decoded = decode_with_limits(input, format, decode_limits)?;
    parse_decoded_chapter_with_limits(&decoded, html_limits).map_err(ChapterImportError::from)
}
