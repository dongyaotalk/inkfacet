//! Validated shared model for hierarchical chapter input.
//!
//! The model is deliberately independent of the legacy Markdown [`Document`](crate::Document):
//! it describes one to three heading levels, explicit parent pointers, raw
//! external keys mapped to stable content IDs, ordered paragraph blocks and
//! image tables with a single caption and ordered image parts. It stores
//! source-fragment byte spans and logical text; physical page locations remain
//! in [`LayoutMap`](crate::LayoutMap).

use crate::locator::{LogicalPart, LogicalText, PartKind, TextRange, logical_text_from_inlines};
use crate::{ContentId, ErrorKind, ImagePath, Inline, LayoutMap, LayoutProfile, SourceSpan, Theme};
use std::collections::HashSet;
use std::fmt;

/// Maximum UTF-8 byte length of one external section or block key.
pub const MAX_CHAPTER_KEY_BYTES: usize = 128;
/// Default maximum number of sections in one chapter document.
pub const DEFAULT_MAX_CHAPTER_SECTIONS: usize = 4_096;
/// Default maximum number of paragraph and image-table blocks in one chapter document.
pub const DEFAULT_MAX_CHAPTER_BLOCKS: usize = 50_000;
/// Maximum heading nesting depth in the chapter model.
pub const MAX_CHAPTER_LEVEL: u8 = 3;

/// The three namespaces of semantic chapter nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChapterNodeKind {
    Section,
    Paragraph,
    ImageTable,
}

impl ChapterNodeKind {
    /// The single ASCII prefix used in generated [`ContentId`] values.
    pub const fn prefix(self) -> char {
        match self {
            Self::Section => 's',
            Self::Paragraph => 'p',
            Self::ImageTable => 't',
        }
    }

    /// A short human-readable name used in diagnostics.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Section => "section",
            Self::Paragraph => "paragraph",
            Self::ImageTable => "image table",
        }
    }
}

/// Why a raw external key cannot be mapped to a chapter content ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapterKeyError {
    Empty,
    TooLong { len: usize },
}

impl fmt::Display for ChapterKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("external key is empty"),
            Self::TooLong { len } => write!(
                f,
                "external key is {len} bytes; maximum is {MAX_CHAPTER_KEY_BYTES}"
            ),
        }
    }
}

impl std::error::Error for ChapterKeyError {}

/// Map an explicit external key to a valid chapter content ID.
///
/// The key is part of the node kind's domain. The prefix is `s`, `p` or `t`
/// and the remainder is the lowercase hexadecimal encoding of the key's UTF-8
/// bytes. This preserves leading zeros, case and underscores (`"07"` becomes
/// `p3037`, `"7"` becomes `p37`) and is collision-free across the three
/// prefixes. Callers must reject duplicate keys in their domains.
pub fn chapter_content_id(kind: ChapterNodeKind, key: &str) -> Result<ContentId, ChapterKeyError> {
    if key.is_empty() {
        return Err(ChapterKeyError::Empty);
    }
    if key.len() > MAX_CHAPTER_KEY_BYTES {
        return Err(ChapterKeyError::TooLong { len: key.len() });
    }
    let mut id = String::with_capacity(1 + key.len() * 2);
    id.push(kind.prefix());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &byte in key.as_bytes() {
        id.push(HEX[(byte >> 4) as usize] as char);
        id.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(ContentId::new(id).expect("hex-encoded chapter key always satisfies ContentId"))
}

/// Reverse [`chapter_content_id`], returning the node kind and original key.
///
/// Only canonical lowercase hex is accepted; malformed prefixes, odd-length
/// hex, non-hex digits, invalid UTF-8 and over-long keys return `None`.
pub fn chapter_external_key(id: &ContentId) -> Option<(ChapterNodeKind, String)> {
    let bytes = id.as_str().as_bytes();
    let kind = match bytes.first()? {
        b's' => ChapterNodeKind::Section,
        b'p' => ChapterNodeKind::Paragraph,
        b't' => ChapterNodeKind::ImageTable,
        _ => return None,
    };
    let hex = &bytes[1..];
    if hex.is_empty() || !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut decoded = Vec::with_capacity(hex.len() / 2);
    let (pairs, remainder) = hex.as_chunks::<2>();
    debug_assert!(remainder.is_empty());
    for pair in pairs {
        let high = hex_digit(pair[0])?;
        let low = hex_digit(pair[1])?;
        decoded.push((high << 4) | low);
    }
    let key = String::from_utf8(decoded).ok()?;
    if key.is_empty() || key.len() > MAX_CHAPTER_KEY_BYTES {
        return None;
    }
    Some((kind, key))
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// Default construction budgets for a chapter document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChapterLimits {
    pub max_sections: usize,
    pub max_blocks: usize,
}

impl Default for ChapterLimits {
    fn default() -> Self {
        Self {
            max_sections: DEFAULT_MAX_CHAPTER_SECTIONS,
            max_blocks: DEFAULT_MAX_CHAPTER_BLOCKS,
        }
    }
}

/// Why a chapter document or one of its parts is invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChapterErrorKind {
    EmptyDocument,
    InvalidSpan {
        span: SourceSpan,
    },
    EmptySpan {
        span: SourceSpan,
    },
    SpanOutOfBounds {
        span: SourceSpan,
    },
    SpanOutOfOrder {
        previous_end: usize,
        start: usize,
    },
    InvalidLevel {
        level: u8,
    },
    FirstSectionNotLevelOne {
        found: u8,
    },
    MultipleRootSections {
        section: usize,
    },
    SkippedLevel {
        from: u8,
        to: u8,
    },
    WrongParent {
        section: usize,
        expected: Option<usize>,
        found: Option<usize>,
    },
    EmptyTitle,
    EmptyParagraph,
    EmptyCaption,
    EmptyImageTable,
    DuplicateSectionKey {
        key: String,
    },
    DuplicateBlockKey {
        key: String,
    },
    DuplicateContentId {
        id: ContentId,
    },
    InvalidKey(ChapterKeyError),
    InvalidInline(ErrorKind),
    TooManySections {
        count: usize,
        limit: usize,
    },
    TooManyBlocks {
        count: usize,
        limit: usize,
    },
}

impl fmt::Display for ChapterErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyDocument => f.write_str("chapter document has no sections"),
            Self::InvalidSpan { span } => {
                write!(
                    f,
                    "source span {}..{} has end before start",
                    span.start, span.end
                )
            }
            Self::EmptySpan { span } => {
                write!(f, "source span {}..{} is empty", span.start, span.end)
            }
            Self::SpanOutOfBounds { span } => write!(
                f,
                "source span {}..{} lies outside its containing source range",
                span.start, span.end
            ),
            Self::SpanOutOfOrder {
                previous_end,
                start,
            } => write!(
                f,
                "source span starts at {start} before the previous end {previous_end}"
            ),
            Self::InvalidLevel { level } => {
                write!(
                    f,
                    "heading level {level} is outside 1..={MAX_CHAPTER_LEVEL}"
                )
            }
            Self::FirstSectionNotLevelOne { found } => {
                write!(f, "first section must have level 1, not {found}")
            }
            Self::MultipleRootSections { section } => {
                write!(f, "section {section} introduces a second level-1 root")
            }
            Self::SkippedLevel { from, to } => {
                write!(f, "heading level jumps from {from} to {to}")
            }
            Self::WrongParent {
                section,
                expected,
                found,
            } => write!(
                f,
                "section {section} has parent {found:?}, expected {expected:?}"
            ),
            Self::EmptyTitle => f.write_str("section title is empty"),
            Self::EmptyParagraph => f.write_str("paragraph has no visible text"),
            Self::EmptyCaption => f.write_str("image table caption is empty"),
            Self::EmptyImageTable => f.write_str("image table has no image parts"),
            Self::DuplicateSectionKey { key } => write!(f, "duplicate section key {key:?}"),
            Self::DuplicateBlockKey { key } => write!(f, "duplicate block key {key:?}"),
            Self::DuplicateContentId { id } => write!(f, "duplicate content ID {id}"),
            Self::InvalidKey(error) => write!(f, "invalid external key: {error}"),
            Self::InvalidInline(error) => write!(f, "invalid paragraph content: {error}"),
            Self::TooManySections { count, limit } => {
                write!(f, "chapter has {count} sections; limit is {limit}")
            }
            Self::TooManyBlocks { count, limit } => {
                write!(f, "chapter has {count} blocks; limit is {limit}")
            }
        }
    }
}

/// A typed chapter validation error with its source-fragment byte span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterError {
    pub span: SourceSpan,
    pub kind: ChapterErrorKind,
}

impl ChapterError {
    fn new(span: SourceSpan, kind: ChapterErrorKind) -> Self {
        Self { span, kind }
    }
}

impl fmt::Display for ChapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "chapter source bytes {}..{}: {}",
            self.span.start, self.span.end, self.kind
        )
    }
}

impl std::error::Error for ChapterError {}

fn check_span(span: SourceSpan, allow_empty: bool) -> Result<(), ChapterError> {
    if span.start > span.end {
        return Err(ChapterError::new(
            span,
            ChapterErrorKind::InvalidSpan { span },
        ));
    }
    if !allow_empty && span.start == span.end {
        return Err(ChapterError::new(
            span,
            ChapterErrorKind::EmptySpan { span },
        ));
    }
    Ok(())
}

fn check_span_within(outer: SourceSpan, inner: SourceSpan) -> Result<(), ChapterError> {
    if inner.start < outer.start || inner.end > outer.end {
        return Err(ChapterError::new(
            inner,
            ChapterErrorKind::SpanOutOfBounds { span: inner },
        ));
    }
    Ok(())
}

fn key_error(span: SourceSpan, error: ChapterKeyError) -> ChapterError {
    ChapterError::new(span, ChapterErrorKind::InvalidKey(error))
}

/// A paragraph block with an explicit raw key and authoritative source span.
///
/// The embedded [`crate::Paragraph`] keeps the legacy source, content and
/// logical-text semantics without requiring new fields on the legacy type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterParagraph {
    key: String,
    paragraph: crate::Paragraph,
}

impl ChapterParagraph {
    /// Construct a paragraph block and derive its `p`-prefixed content ID.
    pub fn new(
        key: impl Into<String>,
        span: SourceSpan,
        content: Vec<Inline>,
    ) -> Result<Self, ChapterError> {
        let key = key.into();
        let id = chapter_content_id(ChapterNodeKind::Paragraph, &key)
            .map_err(|error| key_error(span, error))?;
        check_span(span, false)?;
        if logical_text_from_inlines(&content).text.trim().is_empty() {
            return Err(ChapterError::new(span, ChapterErrorKind::EmptyParagraph));
        }
        Ok(Self {
            key,
            paragraph: crate::Paragraph { id, span, content },
        })
    }

    pub fn id(&self) -> &ContentId {
        &self.paragraph.id
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn span(&self) -> SourceSpan {
        self.paragraph.span
    }

    pub fn content(&self) -> &[Inline] {
        &self.paragraph.content
    }

    /// Borrow the equivalent legacy paragraph value.
    pub fn as_paragraph(&self) -> &crate::Paragraph {
        &self.paragraph
    }

    /// Visible logical text and byte ranges, excluding HTML markup bytes.
    pub fn logical_text(&self) -> LogicalText {
        logical_text_from_inlines(&self.paragraph.content)
    }
}

/// One ordered image part inside an image table.
///
/// Parts intentionally have no content ID of their own: their one-based
/// ordinal is only their position in the owning table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterImagePart {
    path: ImagePath,
    span: SourceSpan,
}

impl ChapterImagePart {
    pub fn new(path: ImagePath, span: SourceSpan) -> Self {
        Self { path, span }
    }

    pub fn path(&self) -> &ImagePath {
        &self.path
    }

    pub fn span(&self) -> SourceSpan {
        self.span
    }
}

/// One image table group: a single caption and an ordered non-empty part list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterImageTable {
    key: String,
    id: ContentId,
    span: SourceSpan,
    caption: String,
    caption_span: SourceSpan,
    parts: Vec<ChapterImagePart>,
}

impl ChapterImageTable {
    /// Construct a validated image table and derive its `t`-prefixed ID.
    pub fn new(
        key: impl Into<String>,
        span: SourceSpan,
        caption: impl Into<String>,
        caption_span: SourceSpan,
        parts: Vec<ChapterImagePart>,
    ) -> Result<Self, ChapterError> {
        let key = key.into();
        let id = chapter_content_id(ChapterNodeKind::ImageTable, &key)
            .map_err(|e| key_error(span, e))?;
        let caption = caption.into();
        check_span(span, false)?;
        check_span(caption_span, false)?;
        check_span_within(span, caption_span)?;
        if caption.trim().is_empty() {
            return Err(ChapterError::new(
                caption_span,
                ChapterErrorKind::EmptyCaption,
            ));
        }
        if parts.is_empty() {
            return Err(ChapterError::new(span, ChapterErrorKind::EmptyImageTable));
        }
        let mut previous_end = caption_span.end;
        for part in &parts {
            check_span(part.span, false)?;
            check_span_within(span, part.span)?;
            if part.span.start < previous_end {
                return Err(ChapterError::new(
                    part.span,
                    ChapterErrorKind::SpanOutOfOrder {
                        previous_end,
                        start: part.span.start,
                    },
                ));
            }
            previous_end = part.span.end;
        }
        Ok(Self {
            key,
            id,
            span,
            caption,
            caption_span,
            parts,
        })
    }

    pub fn id(&self) -> &ContentId {
        &self.id
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn span(&self) -> SourceSpan {
        self.span
    }

    pub fn caption(&self) -> &str {
        &self.caption
    }

    pub fn caption_span(&self) -> SourceSpan {
        self.caption_span
    }

    pub fn parts(&self) -> &[ChapterImagePart] {
        &self.parts
    }
}

/// A block belonging to one section in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChapterBlock {
    Paragraph(ChapterParagraph),
    ImageTable(ChapterImageTable),
}

impl ChapterBlock {
    pub fn id(&self) -> &ContentId {
        match self {
            Self::Paragraph(paragraph) => paragraph.id(),
            Self::ImageTable(table) => table.id(),
        }
    }

    pub fn key(&self) -> &str {
        match self {
            Self::Paragraph(paragraph) => paragraph.key(),
            Self::ImageTable(table) => table.key(),
        }
    }

    pub fn span(&self) -> SourceSpan {
        match self {
            Self::Paragraph(paragraph) => paragraph.span(),
            Self::ImageTable(table) => table.span(),
        }
    }

    pub fn kind(&self) -> ChapterNodeKind {
        match self {
            Self::Paragraph(_) => ChapterNodeKind::Paragraph,
            Self::ImageTable(_) => ChapterNodeKind::ImageTable,
        }
    }

    pub fn as_paragraph(&self) -> Option<&ChapterParagraph> {
        match self {
            Self::Paragraph(paragraph) => Some(paragraph),
            Self::ImageTable(_) => None,
        }
    }

    pub fn as_image_table(&self) -> Option<&ChapterImageTable> {
        match self {
            Self::Paragraph(_) => None,
            Self::ImageTable(table) => Some(table),
        }
    }
}

impl From<ChapterParagraph> for ChapterBlock {
    fn from(paragraph: ChapterParagraph) -> Self {
        Self::Paragraph(paragraph)
    }
}

impl From<ChapterImageTable> for ChapterBlock {
    fn from(table: ChapterImageTable) -> Self {
        Self::ImageTable(table)
    }
}

/// One heading and its ordered paragraph and image-table blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterSection {
    key: String,
    id: ContentId,
    level: u8,
    parent: Option<usize>,
    title: String,
    span: SourceSpan,
    blocks: Vec<ChapterBlock>,
}

impl ChapterSection {
    /// Construct a section shell; hierarchy and uniqueness are checked by
    /// [`ChapterDocument::new`] because they relate sibling sections.
    pub fn new(
        key: impl Into<String>,
        level: u8,
        parent: Option<usize>,
        title: impl Into<String>,
        span: SourceSpan,
        blocks: Vec<ChapterBlock>,
    ) -> Result<Self, ChapterError> {
        let key = key.into();
        let id = chapter_content_id(ChapterNodeKind::Section, &key)
            .map_err(|error| key_error(span, error))?;
        check_span(span, false)?;
        if !(1..=MAX_CHAPTER_LEVEL).contains(&level) {
            return Err(ChapterError::new(
                span,
                ChapterErrorKind::InvalidLevel { level },
            ));
        }
        let title = title.into();
        if title.trim().is_empty() {
            return Err(ChapterError::new(span, ChapterErrorKind::EmptyTitle));
        }
        let mut previous_end = span.start;
        for block in &blocks {
            let block_span = block.span();
            check_span(block_span, false)?;
            check_span_within(span, block_span)?;
            if block_span.start < previous_end {
                return Err(ChapterError::new(
                    block_span,
                    ChapterErrorKind::SpanOutOfOrder {
                        previous_end,
                        start: block_span.start,
                    },
                ));
            }
            previous_end = block_span.end;
        }
        Ok(Self {
            key,
            id,
            level,
            parent,
            title,
            span,
            blocks,
        })
    }

    pub fn id(&self) -> &ContentId {
        &self.id
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn level(&self) -> u8 {
        self.level
    }

    /// Zero-based index of the parent section in [`ChapterDocument::sections`].
    pub fn parent(&self) -> Option<usize> {
        self.parent
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn span(&self) -> SourceSpan {
        self.span
    }

    pub fn blocks(&self) -> &[ChapterBlock] {
        &self.blocks
    }
}

/// A borrowed semantic node yielded by the shared ordered traversal.
#[derive(Clone, Copy, Debug)]
pub struct ChapterNodeRef<'a> {
    section_index: usize,
    section: &'a ChapterSection,
    kind: ChapterNodeKind,
    body: ChapterNodeBody<'a>,
}

#[derive(Clone, Copy, Debug)]
enum ChapterNodeBody<'a> {
    Section,
    Paragraph(&'a ChapterParagraph),
    ImageTable(&'a ChapterImageTable),
}

impl<'a> ChapterNodeRef<'a> {
    pub fn kind(&self) -> ChapterNodeKind {
        self.kind
    }

    pub fn section_index(&self) -> usize {
        self.section_index
    }

    /// The owning section for any node kind; for a section node it is the section itself.
    pub fn section(&self) -> &'a ChapterSection {
        self.section
    }

    pub fn id(&self) -> &'a ContentId {
        match self.body {
            ChapterNodeBody::Section => self.section.id(),
            ChapterNodeBody::Paragraph(paragraph) => paragraph.id(),
            ChapterNodeBody::ImageTable(table) => table.id(),
        }
    }

    pub fn key(&self) -> &'a str {
        match self.body {
            ChapterNodeBody::Section => self.section.key(),
            ChapterNodeBody::Paragraph(paragraph) => paragraph.key(),
            ChapterNodeBody::ImageTable(table) => table.key(),
        }
    }

    pub fn span(&self) -> SourceSpan {
        match self.body {
            ChapterNodeBody::Section => self.section.span(),
            ChapterNodeBody::Paragraph(paragraph) => paragraph.span(),
            ChapterNodeBody::ImageTable(table) => table.span(),
        }
    }

    pub fn as_section(&self) -> Option<&'a ChapterSection> {
        match self.body {
            ChapterNodeBody::Section => Some(self.section),
            _ => None,
        }
    }

    pub fn as_paragraph(&self) -> Option<&'a ChapterParagraph> {
        match self.body {
            ChapterNodeBody::Paragraph(paragraph) => Some(paragraph),
            _ => None,
        }
    }

    pub fn as_image_table(&self) -> Option<&'a ChapterImageTable> {
        match self.body {
            ChapterNodeBody::ImageTable(table) => Some(table),
            _ => None,
        }
    }
}

/// One ordered image reference yielded by [`ChapterDocument::image_references`].
#[derive(Clone, Copy, Debug)]
pub struct ChapterImageRef<'a> {
    table: &'a ChapterImageTable,
    part: &'a ChapterImagePart,
    ordinal: usize,
}

impl<'a> ChapterImageRef<'a> {
    pub fn table(&self) -> &'a ChapterImageTable {
        self.table
    }

    pub fn part(&self) -> &'a ChapterImagePart {
        self.part
    }

    pub fn path(&self) -> &'a ImagePath {
        self.part.path()
    }

    /// One-based position of this part inside its table group.
    pub fn ordinal(&self) -> usize {
        self.ordinal
    }

    pub fn span(&self) -> SourceSpan {
        self.part.span()
    }

    pub fn table_id(&self) -> &'a ContentId {
        self.table.id()
    }

    pub fn table_key(&self) -> &'a str {
        self.table.key()
    }
}

/// An immutable, validated chapter document with one ordered outline and blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterDocument {
    source: SourceSpan,
    sections: Vec<ChapterSection>,
}

impl ChapterDocument {
    /// Validate and construct a chapter document with default limits.
    pub fn new(source: SourceSpan, sections: Vec<ChapterSection>) -> Result<Self, ChapterError> {
        Self::new_with_limits(source, sections, ChapterLimits::default())
    }

    /// Validate and construct a chapter document with caller-selected limits.
    ///
    /// Validation rejects an empty document, a first section that is not level
    /// 1, a second level-1 root, skipped heading levels, wrong parent pointers,
    /// duplicate section keys, duplicate block keys in their shared global
    /// domain, duplicate content IDs, malformed spans, empty titles,
    /// paragraphs or captions, an empty image table and disallowed inline
    /// content. Every span must belong to the same `source` byte range.
    pub fn new_with_limits(
        source: SourceSpan,
        sections: Vec<ChapterSection>,
        limits: ChapterLimits,
    ) -> Result<Self, ChapterError> {
        if source.start > source.end {
            return Err(ChapterError::new(
                source,
                ChapterErrorKind::InvalidSpan { span: source },
            ));
        }
        if sections.is_empty() {
            return Err(ChapterError::new(source, ChapterErrorKind::EmptyDocument));
        }
        if sections.len() > limits.max_sections {
            return Err(ChapterError::new(
                sections[limits.max_sections.min(sections.len() - 1)].span(),
                ChapterErrorKind::TooManySections {
                    count: sections.len(),
                    limit: limits.max_sections,
                },
            ));
        }
        let total_blocks = sections.iter().try_fold(0usize, |total, section| {
            total.checked_add(section.blocks().len())
        });
        let total_blocks = total_blocks.unwrap_or(usize::MAX);
        if total_blocks > limits.max_blocks {
            return Err(ChapterError::new(
                source,
                ChapterErrorKind::TooManyBlocks {
                    count: total_blocks,
                    limit: limits.max_blocks,
                },
            ));
        }

        let section_ids: HashSet<&ContentId> = sections.iter().map(ChapterSection::id).collect();
        let mut seen_ids: HashSet<&ContentId> =
            HashSet::with_capacity(sections.len().saturating_add(total_blocks));
        let mut seen_section_keys: HashSet<&str> = HashSet::with_capacity(sections.len());
        let mut seen_block_keys: HashSet<&str> = HashSet::with_capacity(total_blocks);
        let mut last_at_level: [Option<usize>; 4] = [None; 4];
        let mut previous_section_end = source.start;

        for (index, section) in sections.iter().enumerate() {
            let section_span = section.span();
            check_span(section_span, false)?;
            check_span_within(source, section_span)?;
            if section_span.start < previous_section_end {
                return Err(ChapterError::new(
                    section_span,
                    ChapterErrorKind::SpanOutOfOrder {
                        previous_end: previous_section_end,
                        start: section_span.start,
                    },
                ));
            }
            previous_section_end = section_span.end;

            let level = section.level();
            if !(1..=MAX_CHAPTER_LEVEL).contains(&level) {
                return Err(ChapterError::new(
                    section_span,
                    ChapterErrorKind::InvalidLevel { level },
                ));
            }
            let level_index = usize::from(level);
            let expected_parent = if index == 0 {
                if level != 1 {
                    return Err(ChapterError::new(
                        section_span,
                        ChapterErrorKind::FirstSectionNotLevelOne { found: level },
                    ));
                }
                None
            } else {
                if level == 1 {
                    return Err(ChapterError::new(
                        section_span,
                        ChapterErrorKind::MultipleRootSections { section: index },
                    ));
                }
                let previous_level = sections[index - 1].level();
                if level > previous_level + 1 {
                    return Err(ChapterError::new(
                        section_span,
                        ChapterErrorKind::SkippedLevel {
                            from: previous_level,
                            to: level,
                        },
                    ));
                }
                last_at_level[level_index - 1]
            };
            if section.parent() != expected_parent {
                return Err(ChapterError::new(
                    section_span,
                    ChapterErrorKind::WrongParent {
                        section: index,
                        expected: expected_parent,
                        found: section.parent(),
                    },
                ));
            }
            last_at_level[level_index] = Some(index);

            if !seen_section_keys.insert(section.key()) {
                return Err(ChapterError::new(
                    section_span,
                    ChapterErrorKind::DuplicateSectionKey {
                        key: section.key().to_string(),
                    },
                ));
            }
            if !seen_ids.insert(section.id()) {
                return Err(ChapterError::new(
                    section_span,
                    ChapterErrorKind::DuplicateContentId {
                        id: section.id().clone(),
                    },
                ));
            }

            let mut previous_block_end = section_span.start;
            for block in section.blocks() {
                let block_span = block.span();
                check_span(block_span, false)?;
                check_span_within(section_span, block_span)?;
                if block_span.start < previous_block_end {
                    return Err(ChapterError::new(
                        block_span,
                        ChapterErrorKind::SpanOutOfOrder {
                            previous_end: previous_block_end,
                            start: block_span.start,
                        },
                    ));
                }
                previous_block_end = block_span.end;

                if !seen_block_keys.insert(block.key()) {
                    return Err(ChapterError::new(
                        block_span,
                        ChapterErrorKind::DuplicateBlockKey {
                            key: block.key().to_string(),
                        },
                    ));
                }
                if !seen_ids.insert(block.id()) {
                    return Err(ChapterError::new(
                        block_span,
                        ChapterErrorKind::DuplicateContentId {
                            id: block.id().clone(),
                        },
                    ));
                }

                match block {
                    ChapterBlock::Paragraph(paragraph) => {
                        if paragraph.logical_text().text.trim().is_empty() {
                            return Err(ChapterError::new(
                                paragraph.span(),
                                ChapterErrorKind::EmptyParagraph,
                            ));
                        }
                        let mut previous_inline_end = paragraph.span().start;
                        for inline in paragraph.content() {
                            let inline_span = inline_span(inline);
                            check_span(inline_span, true)?;
                            check_span_within(paragraph.span(), inline_span)?;
                            if inline_span.start < previous_inline_end {
                                return Err(ChapterError::new(
                                    inline_span,
                                    ChapterErrorKind::SpanOutOfOrder {
                                        previous_end: previous_inline_end,
                                        start: inline_span.start,
                                    },
                                ));
                            }
                            previous_inline_end = inline_span.end;
                        }
                        crate::validate_inlines(
                            paragraph.content(),
                            paragraph.span(),
                            &section_ids,
                        )
                        .map_err(|error| {
                            ChapterError::new(
                                error.span,
                                ChapterErrorKind::InvalidInline(error.kind),
                            )
                        })?;
                    }
                    ChapterBlock::ImageTable(table) => {
                        check_span(table.caption_span(), false)?;
                        check_span_within(table.span(), table.caption_span())?;
                        if table.caption().trim().is_empty() {
                            return Err(ChapterError::new(
                                table.caption_span(),
                                ChapterErrorKind::EmptyCaption,
                            ));
                        }
                        if table.parts().is_empty() {
                            return Err(ChapterError::new(
                                table.span(),
                                ChapterErrorKind::EmptyImageTable,
                            ));
                        }
                    }
                }
            }
        }
        Ok(Self { source, sections })
    }

    /// The source-fragment byte range shared by all spans in this model.
    pub fn source_span(&self) -> SourceSpan {
        self.source
    }

    pub fn sections(&self) -> &[ChapterSection] {
        &self.sections
    }

    pub fn section_at(&self, index: usize) -> Option<&ChapterSection> {
        self.sections.get(index)
    }

    /// Find a section by its generated content ID.
    pub fn section(&self, id: &str) -> Option<&ChapterSection> {
        self.sections
            .iter()
            .find(|section| section.id().as_str() == id)
    }

    /// Find a section by its raw external key.
    pub fn section_by_key(&self, key: &str) -> Option<&ChapterSection> {
        self.sections.iter().find(|section| section.key() == key)
    }

    /// Find any semantic node by its generated content ID.
    pub fn node(&self, id: &str) -> Option<ChapterNodeRef<'_>> {
        self.walk().find(|node| node.id().as_str() == id)
    }

    /// The single ordered traversal shared by layout, bookmark and future emitters.
    ///
    /// For each section in outline order it yields the section node followed by
    /// that section's paragraph and image-table blocks in source order. Image
    /// parts and placeholders are not yielded as nodes.
    pub fn walk(&self) -> impl Iterator<Item = ChapterNodeRef<'_>> + '_ {
        self.sections
            .iter()
            .enumerate()
            .flat_map(|(index, section)| {
                let blocks = section.blocks().iter().map(move |block| match block {
                    ChapterBlock::Paragraph(paragraph) => ChapterNodeRef {
                        section_index: index,
                        section,
                        kind: ChapterNodeKind::Paragraph,
                        body: ChapterNodeBody::Paragraph(paragraph),
                    },
                    ChapterBlock::ImageTable(table) => ChapterNodeRef {
                        section_index: index,
                        section,
                        kind: ChapterNodeKind::ImageTable,
                        body: ChapterNodeBody::ImageTable(table),
                    },
                });
                std::iter::once(ChapterNodeRef {
                    section_index: index,
                    section,
                    kind: ChapterNodeKind::Section,
                    body: ChapterNodeBody::Section,
                })
                .chain(blocks)
            })
    }

    /// Image paths in document order, including table and part metadata.
    ///
    /// Every part is yielded, even when two parts share a path; one table
    /// group contributes one caption but one reference per part.
    pub fn image_references(&self) -> impl Iterator<Item = ChapterImageRef<'_>> + '_ {
        self.walk()
            .filter_map(|node| match node.body {
                ChapterNodeBody::ImageTable(table) => Some(table),
                _ => None,
            })
            .flat_map(|table| {
                table
                    .parts()
                    .iter()
                    .enumerate()
                    .map(move |(index, part)| ChapterImageRef {
                        table,
                        part,
                        ordinal: index + 1,
                    })
            })
    }

    /// Logical visible text bytes for a section title, paragraph or table caption.
    pub fn logical_text(&self, node_id: &str) -> Option<LogicalText> {
        match self.node(node_id)?.body {
            ChapterNodeBody::Section => Some(single_logical_text(self.section(node_id)?.title())),
            ChapterNodeBody::Paragraph(paragraph) => Some(paragraph.logical_text()),
            ChapterNodeBody::ImageTable(table) => Some(single_logical_text(table.caption())),
        }
    }

    /// Build a layout map with one node per semantic chapter node.
    pub fn layout_map(
        &self,
        edition: crate::EditionKind,
        theme: &Theme,
        profile: LayoutProfile,
    ) -> LayoutMap {
        LayoutMap::from_chapter(self, edition, theme, profile)
    }
}

fn inline_span(inline: &Inline) -> SourceSpan {
    match inline {
        Inline::Text { span, .. } | Inline::Reference { span, .. } | Inline::Math { span, .. } => {
            *span
        }
    }
}

fn single_logical_text(text: &str) -> LogicalText {
    let parts = if text.is_empty() {
        Vec::new()
    } else {
        vec![LogicalPart {
            range: TextRange::new(0, text.len()),
            kind: PartKind::Text,
        }]
    };
    LogicalText {
        text: text.to_string(),
        parts,
    }
}
