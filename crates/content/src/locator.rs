//! Content-level bookmarks and layout maps shared by the editions.
//!
//! A bookmark keeps the explicit content ID, the byte range inside the element's
//! plain text, the quoted text and its local context. It never stores a page
//! number or viewport percentage, so changing columns or font size cannot
//! invalidate it. Resolution first checks the explicit ID and intra-element
//! range, then falls back to quote plus context and reports ambiguity instead of
//! silently choosing the first match.

use crate::{Block, ContentId, Document, Inline, LayoutProfile, SourceSpan, Theme};
use std::fmt;

/// Which target edition produced a layout map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditionKind {
    PrintTypst,
    SemanticHtml,
    Epub3,
}

/// Semantic role of a locator node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Section,
    Paragraph,
    Note,
    Figure,
    Formula,
}

/// A pure-data physical page and top-left page-space point in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageLocation {
    pub page: usize,
    pub point_pt: (f32, f32),
}

/// One stable content element and the anchor that represents it in an edition.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNode {
    pub id: ContentId,
    pub kind: NodeKind,
    pub source_span: SourceSpan,
    pub anchor: String,
    pub text: String,
    pub page_location: Option<PageLocation>,
}

/// A layout-time map from stable content elements to edition anchors.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutMap {
    pub edition: EditionKind,
    pub theme: Theme,
    pub profile: LayoutProfile,
    pub nodes: Vec<LayoutNode>,
}

impl LayoutMap {
    pub fn node(&self, id: &str) -> Option<&LayoutNode> {
        self.nodes.iter().find(|node| node.id.as_str() == id)
    }

    /// Return a copy with physical locations attached to matching anchors.
    pub fn with_page_locations<I, S>(mut self, locations: I) -> Self
    where
        I: IntoIterator<Item = (S, PageLocation)>,
        S: AsRef<str>,
    {
        self.attach_page_locations(locations);
        self
    }

    /// Attach physical locations to nodes whose edition anchor matches a label.
    pub fn attach_page_locations<I, S>(&mut self, locations: I)
    where
        I: IntoIterator<Item = (S, PageLocation)>,
        S: AsRef<str>,
    {
        for (label, location) in locations {
            let label = label.as_ref();
            if let Some(node) = self.nodes.iter_mut().find(|node| node.anchor == label) {
                node.page_location = Some(location);
            }
        }
    }

    pub(crate) fn from_document(
        document: &Document,
        edition: EditionKind,
        theme: &Theme,
        profile: LayoutProfile,
    ) -> Self {
        let mut nodes = content_nodes(document);
        if edition == EditionKind::Epub3 {
            for node in &mut nodes {
                node.anchor = format!("EPUB/content.xhtml#{}", node.id);
            }
        }
        Self {
            edition,
            theme: theme.clone(),
            profile,
            nodes,
        }
    }
}

pub(crate) fn content_nodes(document: &Document) -> Vec<LayoutNode> {
    let mut nodes = Vec::new();
    for section in &document.sections {
        nodes.push(LayoutNode {
            id: section.id.clone(),
            kind: NodeKind::Section,
            source_span: section.span,
            anchor: section.id.to_string(),
            text: section.title.clone(),
            page_location: None,
        });
        for block in &section.blocks {
            let (id, kind, span, text) = match block {
                Block::Paragraph(block) => (
                    &block.id,
                    NodeKind::Paragraph,
                    block.span,
                    inline_text(&block.content),
                ),
                Block::Note(block) => (
                    &block.id,
                    NodeKind::Note,
                    block.span,
                    inline_text(&block.content),
                ),
                Block::Figure(block) => {
                    (&block.id, NodeKind::Figure, block.span, block.alt.clone())
                }
                Block::Formula(block) => {
                    (&block.id, NodeKind::Formula, block.span, block.alt.clone())
                }
            };
            nodes.push(LayoutNode {
                id: id.clone(),
                kind,
                source_span: span,
                anchor: id.to_string(),
                text,
                page_location: None,
            });
        }
    }
    nodes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Text,
    Link,
    Math,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalPart {
    pub range: TextRange,
    pub kind: PartKind,
}
/// Offsets address this string only. Math contributes its accessible name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalText {
    pub text: String,
    pub parts: Vec<LogicalPart>,
}

fn display(inline: &Inline) -> (&str, PartKind) {
    match inline {
        Inline::Text { text, .. } => (text, PartKind::Text),
        Inline::Reference { label, .. } => (label, PartKind::Link),
        Inline::Math { alt, .. } => (alt, PartKind::Math),
    }
}
fn inline_text(content: &[Inline]) -> String {
    content.iter().map(|i| display(i).0).collect()
}

impl Document {
    /// Paragraph and note bodies in a validated document. Geometry is separate.
    pub fn logical_text(&self, node_id: &str) -> Option<LogicalText> {
        let content = self
            .sections
            .iter()
            .flat_map(|s| &s.blocks)
            .find_map(|b| match b {
                Block::Paragraph(p) if p.id.as_str() == node_id => Some(&p.content),
                Block::Note(p) if p.id.as_str() == node_id => Some(&p.content),
                _ => None,
            })?;
        let mut text = String::new();
        let mut parts = Vec::new();
        for inline in content {
            let (s, kind) = display(inline);
            let start = text.len();
            text.push_str(s);
            if !s.is_empty() {
                parts.push(LogicalPart {
                    range: TextRange::new(start, text.len()),
                    kind,
                });
            }
        }
        Some(LogicalText { text, parts })
    }
}

/// A UTF-8 byte range inside one element's plain text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

impl TextRange {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub const fn len(self) -> usize {
        self.end - self.start
    }

    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// A location saved from one edition and resolved later in this or another edition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub node_id: ContentId,
    pub quote: String,
    pub range: TextRange,
    pub prefix: String,
    pub suffix: String,
}

const CONTEXT_CHARS: usize = 24;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    InvalidRange,
    Stale,
    Ambiguous,
    Missing,
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRange => "invalid bookmark range or context",
            Self::Stale => "bookmark revision mismatch",
            Self::Ambiguous => "equally supported occurrences",
            Self::Missing => "node or quote missing",
        })
    }
}
impl std::error::Error for RangeError {}

impl Bookmark {
    /// Capture the selected occurrence. This logical API checks UTF-8 only.
    pub fn from_range(
        document: &Document,
        node_id: &str,
        range: TextRange,
    ) -> Result<Self, RangeError> {
        let node = content_nodes(document)
            .into_iter()
            .find(|n| n.id.as_str() == node_id)
            .ok_or(RangeError::Missing)?;
        let quote = node
            .text
            .get(range.start..range.end)
            .filter(|s| !s.is_empty())
            .ok_or(RangeError::InvalidRange)?;
        Ok(Self {
            node_id: node.id,
            quote: quote.into(),
            range,
            prefix: context_before(&node.text, range.start),
            suffix: context_after(&node.text, range.end),
        })
    }

    /// Supply the saved and current (resource, logical revision) keys.
    /// Edits invalidate the old offset, even when it still spells the quote.
    pub fn resolve_strict(
        &self,
        map: &LayoutMap,
        saved: (u64, u64),
        current: (u64, u64),
    ) -> Result<Located, RangeError> {
        if saved.0 != current.0 {
            return Err(RangeError::Stale);
        }
        if self.quote.is_empty()
            || self.range.end.checked_sub(self.range.start) != Some(self.quote.len())
            || [&self.prefix, &self.suffix]
                .iter()
                .any(|s| s.chars().count() > CONTEXT_CHARS)
        {
            return Err(RangeError::InvalidRange);
        }
        let node = map.node(self.node_id.as_str()).ok_or(RangeError::Missing)?;
        let text = &node.text;
        if saved == current {
            let TextRange { start, end } = self.range;
            if text.get(start..end) != Some(&self.quote)
                || context_before(text, start) != self.prefix
                || context_after(text, end) != self.suffix
            {
                return Err(RangeError::Stale);
            }
            return Ok(located(node, self.range, map.edition));
        }
        // Include overlapping candidates and retain only the best score and ties.
        let mut best = None;
        let mut tied = false;
        for (start, _) in text
            .char_indices()
            .filter(|(i, _)| text[*i..].starts_with(&self.quote))
        {
            let range = TextRange::new(start, start + self.quote.len());
            let score = context_score(text, self, range);
            if best.is_none_or(|(n, _)| score > n) {
                best = Some((score, range));
                tied = false;
            } else if best.is_some_and(|(n, _)| n == score) {
                tied = true;
            }
        }
        let (_, range) = best.ok_or(RangeError::Missing)?;
        if tied {
            return Err(RangeError::Ambiguous);
        }
        Ok(located(node, range, map.edition))
    }
}

impl Bookmark {
    /// Save a bookmark for `quote` inside the explicit element `node_id`.
    ///
    /// `quote` must occur in the element's plain text; the first occurrence is
    /// saved together with its intra-element byte range and local context.
    pub fn from_document(
        document: &Document,
        node_id: &str,
        quote: &str,
    ) -> Result<Self, LocateError> {
        let nodes = content_nodes(document);
        let Some(node) = nodes.iter().find(|node| node.id.as_str() == node_id) else {
            return Err(LocateError::UnknownNode {
                id: node_id.to_string(),
            });
        };
        if quote.is_empty() {
            return Err(LocateError::QuoteNotFound {
                node_id: node.id.clone(),
                quote: quote.to_string(),
            });
        }
        let Some(start) = node.text.find(quote) else {
            return Err(LocateError::QuoteNotFound {
                node_id: node.id.clone(),
                quote: quote.to_string(),
            });
        };
        let end = start + quote.len();
        Ok(Self {
            node_id: node.id.clone(),
            quote: quote.to_string(),
            range: TextRange::new(start, end),
            prefix: context_before(&node.text, start),
            suffix: context_after(&node.text, end),
        })
    }

    pub fn resolve(&self, map: &LayoutMap) -> Result<Located, LocateError> {
        resolve(self, map)
    }
}

fn context_before(text: &str, at: usize) -> String {
    let mut chars: Vec<char> = text[..at].chars().rev().take(CONTEXT_CHARS).collect();
    chars.reverse();
    chars.into_iter().collect()
}

fn context_after(text: &str, at: usize) -> String {
    text[at..].chars().take(CONTEXT_CHARS).collect()
}

/// The concrete target element recovered from a layout map.
#[derive(Clone, Debug, PartialEq)]
pub struct Located {
    pub node_id: ContentId,
    pub anchor: String,
    pub source_span: SourceSpan,
    pub range: TextRange,
    pub edition: EditionKind,
    pub page_location: Option<PageLocation>,
}

/// Why a bookmark could not produce one unique target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocateError {
    UnknownNode { id: String },
    QuoteNotFound { node_id: ContentId, quote: String },
    Ambiguous { candidates: Vec<ContentId> },
    Missing { quote: String },
}

impl fmt::Display for LocateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNode { id } => write!(f, "unknown content node {id:?}"),
            Self::QuoteNotFound { node_id, quote } => {
                write!(f, "node {node_id} does not contain quote {quote:?}")
            }
            Self::Ambiguous { candidates } => {
                let ids: Vec<_> = candidates.iter().map(ContentId::as_str).collect();
                write!(f, "locator is ambiguous between nodes {}", ids.join(", "))
            }
            Self::Missing { quote } => write!(f, "quote {quote:?} is no longer present"),
        }
    }
}

impl std::error::Error for LocateError {}

/// Resolve a bookmark against a freshly produced layout map.
///
/// The explicit ID and saved intra-element range are checked first. If that
/// element no longer contains the quote, all matching occurrences are compared
/// by local context; an unresolvable tie returns [`LocateError::Ambiguous`].
pub fn resolve(bookmark: &Bookmark, map: &LayoutMap) -> Result<Located, LocateError> {
    if bookmark.quote.is_empty() {
        return Err(LocateError::Missing {
            quote: bookmark.quote.clone(),
        });
    }

    if let Some(node) = map.node(bookmark.node_id.as_str()) {
        if node
            .text
            .get(bookmark.range.start..bookmark.range.end)
            .is_some_and(|slice| slice == bookmark.quote)
        {
            return Ok(located(node, bookmark.range, map.edition));
        }
        let mut candidates = occurrences(node, bookmark);
        if candidates.len() == 1 {
            let candidate = candidates.pop().expect("one candidate");
            return Ok(located(node, candidate.range, map.edition));
        }
        if candidates.len() > 1 {
            let candidates = disambiguate(candidates);
            return match candidates.as_slice() {
                [candidate] => Ok(located(node, candidate.range, map.edition)),
                _ => Err(LocateError::Ambiguous {
                    candidates: vec![node.id.clone()],
                }),
            };
        }
    }

    let mut candidates: Vec<Candidate<'_>> = map
        .nodes
        .iter()
        .flat_map(|node| occurrences(node, bookmark))
        .collect();
    if candidates.is_empty() {
        return Err(LocateError::Missing {
            quote: bookmark.quote.clone(),
        });
    }
    candidates = disambiguate(candidates);
    match candidates.as_slice() {
        [candidate] => Ok(located(candidate.node, candidate.range, map.edition)),
        _ => {
            let mut ids = Vec::new();
            for candidate in &candidates {
                if !ids.contains(&candidate.node.id) {
                    ids.push(candidate.node.id.clone());
                }
            }
            Err(LocateError::Ambiguous { candidates: ids })
        }
    }
}

struct Candidate<'a> {
    node: &'a LayoutNode,
    range: TextRange,
    score: usize,
}

fn occurrences<'a>(node: &'a LayoutNode, bookmark: &Bookmark) -> Vec<Candidate<'a>> {
    node.text
        .match_indices(&bookmark.quote)
        .map(|(start, quote)| {
            let range = TextRange::new(start, start + quote.len());
            Candidate {
                node,
                range,
                score: context_score(&node.text, bookmark, range),
            }
        })
        .collect()
}

fn context_score(text: &str, bookmark: &Bookmark, range: TextRange) -> usize {
    let before = &text[..range.start];
    let after = &text[range.end..];
    let prefix = bookmark
        .prefix
        .chars()
        .rev()
        .zip(before.chars().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let suffix = bookmark
        .suffix
        .chars()
        .zip(after.chars())
        .take_while(|(left, right)| left == right)
        .count();
    prefix + suffix
}

fn disambiguate<'a>(mut candidates: Vec<Candidate<'a>>) -> Vec<Candidate<'a>> {
    let best = candidates
        .iter()
        .map(|candidate| candidate.score)
        .max()
        .unwrap_or(0);
    candidates.retain(|candidate| candidate.score == best);
    candidates
}

fn located(node: &LayoutNode, range: TextRange, edition: EditionKind) -> Located {
    Located {
        node_id: node.id.clone(),
        anchor: node.anchor.clone(),
        source_span: node.source_span,
        range,
        edition,
        page_location: node.page_location,
    }
}
