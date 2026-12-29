//! Explicit local reading locations captured from verified page selections.
//!
//! A location is a versioned, bounded JSON record holding the host-confirmed
//! resource key and logical revision, one body paragraph node, its UTF-8
//! half-open logical range, the logical quote and bounded context. It never
//! stores page numbers, page coordinates, directory paths or logs. Restoring
//! always verifies the complete paragraph label and projection against the
//! active layout before returning geometry; failures never move the reader.

use inkfacet_content::{
    Bookmark, ContentId, LayoutMap, LayoutNode, NodeKind, PartKind, RangeError as BookmarkError,
    TextRange,
};
use inkfacet_import_typst::{
    PageText,
    text_index::{Connection, SelectionQuad},
    text_query::{Part, Passage, Precision, QueryError, QueryLimits, Selection},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    ops::Range,
    path::Path,
};

pub const LOCATION_VERSION: u32 = 1;
pub const MAX_LOCATION_BYTES: usize = 64 * 1024;
const MAX_KEY_BYTES: usize = 16;
const MAX_NODE_BYTES: usize = 128;
const MAX_CONTEXT_CHARS: usize = 24;

/// Stable host-confirmed identity for one document and logical revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocationIdentity {
    pub resource_key: String,
    pub revision: String,
}

impl LocationIdentity {
    pub fn from_pair(resource_key: u64, revision: u64) -> Self {
        Self {
            resource_key: format!("{resource_key:016x}"),
            revision: format!("{revision:016x}"),
        }
    }

    pub fn pair(&self) -> Option<(u64, u64)> {
        Some((parse_key(&self.resource_key)?, parse_key(&self.revision)?))
    }
}

fn parse_key(value: &str) -> Option<u64> {
    if value.len() != MAX_KEY_BYTES
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    u64::from_str_radix(value, 16).ok()
}

fn node_tag(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Section => 1,
        NodeKind::Paragraph => 2,
        NodeKind::Note => 3,
        NodeKind::Figure => 4,
        NodeKind::Formula => 5,
    }
}

fn part_tag(kind: PartKind) -> u8 {
    match kind {
        PartKind::Text => 1,
        PartKind::Link => 2,
        PartKind::Math => 3,
    }
}

struct Digest(u64);

impl Digest {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.write(&value.to_be_bytes());
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        self.write_u64(bytes.len() as u64);
        self.write(bytes);
    }

    fn finish(self) -> u64 {
        self.0
    }
}

/// Derive the stable resource key and logical revision of a local edition.
///
/// Resource identity follows the section structure so edits to paragraph text
/// keep the same resource and advance only the revision. Revision covers every
/// logical node, text and inline part, so column or Web-scale changes leave it
/// unchanged while insertions, deletions and text edits advance it.
pub fn local_identity(layout: &LayoutMap) -> LocationIdentity {
    let mut resource = Digest::new();
    resource.write(b"inkfacet-reading-resource-v1");
    let sections: Vec<&LayoutNode> = layout
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Section)
        .collect();
    if sections.is_empty() {
        resource.write_u64(layout.nodes.len() as u64);
        for node in &layout.nodes {
            resource.write(&[node_tag(node.kind)]);
            resource.write_bytes(node.id.as_str().as_bytes());
        }
    } else {
        resource.write_u64(sections.len() as u64);
        for node in sections {
            resource.write_bytes(node.id.as_str().as_bytes());
            resource.write_bytes(node.text.as_bytes());
        }
    }
    let mut revision = Digest::new();
    revision.write(b"inkfacet-reading-revision-v1");
    revision.write_u64(layout.nodes.len() as u64);
    for node in &layout.nodes {
        revision.write(&[node_tag(node.kind)]);
        revision.write_bytes(node.id.as_str().as_bytes());
        revision.write_bytes(node.text.as_bytes());
        revision.write_u64(node.parts.len() as u64);
        for part in &node.parts {
            revision.write(&[part_tag(part.kind)]);
            revision.write_u64(part.range.start as u64);
            revision.write_u64(part.range.end as u64);
        }
    }
    LocationIdentity {
        resource_key: format!("{:016x}", resource.finish()),
        revision: format!("{:016x}", revision.finish()),
    }
}

/// One verified local reading location ready for explicit file export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingLocation {
    pub resource_key: String,
    pub revision: String,
    pub bookmark: Bookmark,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedFragment {
    pub physical: usize,
    pub quad: SelectionQuad,
    pub page_bytes: Range<usize>,
    pub clusters: Range<usize>,
}

/// Geometry and logical identity verified against the active layout.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedLocation {
    pub node_id: String,
    pub range: TextRange,
    pub quote: String,
    pub fragments: Vec<ResolvedFragment>,
    pub page: usize,
    pub point: (f32, f32),
}

impl ResolvedLocation {
    pub fn fragments_on(&self, physical: usize) -> impl Iterator<Item = &ResolvedFragment> {
        self.fragments
            .iter()
            .filter(move |fragment| fragment.physical == physical)
    }

    /// Safe status summary without private quote or context text.
    pub fn summary(&self) -> String {
        format!(
            "{} [{}..{}] on page {} ({} fragment{})",
            self.node_id,
            self.range.start,
            self.range.end,
            self.page,
            self.fragments.len(),
            if self.fragments.len() == 1 { "" } else { "s" }
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapturedLocation {
    pub location: ReadingLocation,
    pub resolved: ResolvedLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocationError {
    NoSelection,
    ExpandedSelection,
    UnsupportedSelection,
    UnsupportedMode,
    StaleSelection,
    Unverified,
    UnsupportedNode,
    ResourceMismatch,
    Stale,
    Ambiguous,
    Missing,
    Unavailable,
    InvalidRecord,
    UnsupportedVersion(u32),
    TooLarge,
    AlreadyExists,
    NotRegular,
    InvalidGeometry,
    Limit,
    Io(String),
}

impl std::fmt::Display for LocationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSelection => f.write_str("no text selection to save"),
            Self::ExpandedSelection => {
                f.write_str("selection is not aligned to complete text clusters")
            }
            Self::UnsupportedSelection => f.write_str(
                "only one continuous range on one page inside one body paragraph is supported",
            ),
            Self::UnsupportedMode => {
                f.write_str("reading locations are available in Bridge and Local editions")
            }
            Self::StaleSelection => f.write_str("selection belongs to a different layout"),
            Self::Unverified => {
                f.write_str("selection has no verified single-paragraph text range")
            }
            Self::UnsupportedNode => {
                f.write_str("only body paragraphs can be saved as reading locations")
            }
            Self::ResourceMismatch => f.write_str("location belongs to a different resource"),
            Self::Stale => f.write_str("saved location is stale for this revision"),
            Self::Ambiguous => {
                f.write_str("multiple equally supported occurrences; no automatic jump")
            }
            Self::Missing => f.write_str("saved node or quote is missing"),
            Self::Unavailable => f.write_str("insufficient text or layout evidence"),
            Self::InvalidRecord => f.write_str("invalid location record"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported location record version {version}")
            }
            Self::TooLarge => f.write_str("location record exceeds the 64 KiB limit"),
            Self::AlreadyExists => f.write_str("refusing to overwrite existing location file"),
            Self::NotRegular => {
                f.write_str("location path is not a regular file; symlinks are refused")
            }
            Self::InvalidGeometry => f.write_str("projected location geometry is outside the page"),
            Self::Limit => f.write_str("location query budget exhausted"),
            Self::Io(error) => write!(f, "location file error: {error}"),
        }
    }
}

impl std::error::Error for LocationError {}

fn bookmark_error(error: BookmarkError) -> LocationError {
    match error {
        BookmarkError::InvalidRange => LocationError::InvalidRecord,
        BookmarkError::Stale => LocationError::Stale,
        BookmarkError::Ambiguous => LocationError::Ambiguous,
        BookmarkError::Missing => LocationError::Missing,
    }
}

fn query_error(error: QueryError) -> LocationError {
    match error {
        QueryError::InvalidRange => LocationError::InvalidRecord,
        QueryError::InvalidGeometry => LocationError::InvalidGeometry,
        QueryError::Stale => LocationError::Stale,
        QueryError::Ambiguous => LocationError::Ambiguous,
        QueryError::Missing => LocationError::Missing,
        QueryError::Unavailable => LocationError::Unavailable,
        QueryError::Limit => LocationError::Limit,
        QueryError::Cancelled => LocationError::Unavailable,
    }
}

fn passage_parts(node: &LayoutNode) -> Vec<Part> {
    node.parts
        .iter()
        .map(|part| {
            let range = part.range.start..part.range.end;
            match part.kind {
                PartKind::Math => Part::Atomic(range),
                PartKind::Text | PartKind::Link => Part::Plain(range),
            }
        })
        .collect()
}

fn project_range(
    node: &LayoutNode,
    pages: &[PageText],
    layout_revision: (u64, u64),
    range: &Range<usize>,
) -> Result<ProjectionMatch, LocationError> {
    let parts = passage_parts(node);
    let passage = Passage {
        revision: layout_revision,
        label: node.id.as_str(),
        text: &node.text,
        parts: &parts,
    };
    let projection = passage
        .project(pages, range.clone(), QueryLimits::default())
        .map_err(query_error)?;
    if projection.fragments.is_empty() {
        return Err(LocationError::InvalidGeometry);
    }
    let mut fragments = Vec::with_capacity(projection.fragments.len());
    for fragment in &projection.fragments {
        let Some(page) = fragment
            .physical
            .checked_sub(1)
            .and_then(|index| pages.get(index))
        else {
            return Err(LocationError::InvalidGeometry);
        };
        if !fragment.belongs_to(page) {
            return Err(LocationError::Stale);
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
            return Err(LocationError::InvalidGeometry);
        }
        fragments.push(ResolvedFragment {
            physical: fragment.physical,
            quad: fragment.quad,
            page_bytes: fragment.page_bytes.clone(),
            clusters: fragment.clusters.clone(),
        });
    }
    Ok(ProjectionMatch {
        fragments,
        precision: projection.precision,
        source: projection.fragments,
    })
}

struct ProjectionMatch {
    fragments: Vec<ResolvedFragment>,
    precision: Precision,
    source: Vec<inkfacet_import_typst::text_query::PageFragment>,
}

fn resolve_from_projection(
    node: &LayoutNode,
    range: TextRange,
    projection: ProjectionMatch,
) -> Result<ResolvedLocation, LocationError> {
    if projection.precision != Precision::Exact {
        return Err(LocationError::ExpandedSelection);
    }
    let first = projection
        .fragments
        .first()
        .ok_or(LocationError::InvalidGeometry)?;
    let point = first.quad.top_left;
    let page = first.physical;
    Ok(ResolvedLocation {
        node_id: node.id.as_str().to_string(),
        range,
        quote: node
            .text
            .get(range.start..range.end)
            .ok_or(LocationError::InvalidRecord)?
            .to_string(),
        fragments: projection.fragments,
        page,
        point,
    })
}

/// Verify a logical range in one body paragraph and project it to the layout.
pub fn resolve(
    layout: &LayoutMap,
    pages: &[PageText],
    layout_revision: (u64, u64),
    identity: &LocationIdentity,
    saved: &ReadingLocation,
) -> Result<ResolvedLocation, LocationError> {
    let Some((resource_key, revision)) = identity.pair() else {
        return Err(LocationError::InvalidRecord);
    };
    let Some((saved_resource, saved_revision)) = saved_pair(saved) else {
        return Err(LocationError::InvalidRecord);
    };
    if saved_resource != resource_key {
        return Err(LocationError::ResourceMismatch);
    }
    let bookmark = &saved.bookmark;
    if bookmark.quote.is_empty()
        || bookmark.range.end.checked_sub(bookmark.range.start) != Some(bookmark.quote.len())
        || bookmark.prefix.chars().count() > MAX_CONTEXT_CHARS
        || bookmark.suffix.chars().count() > MAX_CONTEXT_CHARS
        || bookmark.node_id.as_str().len() > MAX_NODE_BYTES
    {
        return Err(LocationError::InvalidRecord);
    }
    let located = bookmark
        .resolve_strict(
            layout,
            (saved_resource, saved_revision),
            (resource_key, revision),
        )
        .map_err(bookmark_error)?;
    let node = layout
        .node(located.node_id.as_str())
        .ok_or(LocationError::Missing)?;
    if node.kind != NodeKind::Paragraph {
        return Err(LocationError::UnsupportedNode);
    }
    if node.text.get(located.range.start..located.range.end) != Some(bookmark.quote.as_str()) {
        return Err(LocationError::Stale);
    }
    let range = located.range.start..located.range.end;
    let projection = project_range(node, pages, layout_revision, &range)?;
    resolve_from_projection(node, located.range, projection)
}

fn saved_pair(saved: &ReadingLocation) -> Option<(u64, u64)> {
    Some((parse_key(&saved.resource_key)?, parse_key(&saved.revision)?))
}

fn cluster_run_range(page: &PageText, cluster_index: usize) -> Option<Range<usize>> {
    let cluster = page.clusters().get(cluster_index)?;
    let first = page.glyphs().get(cluster.glyphs.start)?;
    let last = page.glyphs().get(cluster.glyphs.end.checked_sub(1)?)?;
    Some(first.run..last.run + 1)
}

fn selection_range(selection: &Selection, pages: &[PageText]) -> Result<String, LocationError> {
    let Some(first) = selection.fragments.first() else {
        return Err(LocationError::NoSelection);
    };
    if selection.copy.is_empty() {
        return Err(LocationError::NoSelection);
    }
    if selection.precision != Precision::Exact {
        return Err(LocationError::ExpandedSelection);
    }
    let physical = first.physical;
    let Some(page) = pages.get(physical.saturating_sub(1)) else {
        return Err(LocationError::StaleSelection);
    };
    if page.physical() != physical {
        return Err(LocationError::StaleSelection);
    }
    let mut previous_end = None;
    let mut previous_cluster = None;
    let mut expected_copy = String::new();
    let mut visible = String::new();
    for fragment in &selection.fragments {
        if fragment.physical != physical {
            return Err(LocationError::UnsupportedSelection);
        }
        let Some(slice) = page.text().get(fragment.page_bytes.clone()) else {
            return Err(LocationError::Unverified);
        };
        if slice.is_empty() || fragment.clusters.is_empty() {
            return Err(LocationError::Unverified);
        }
        if let (Some(previous_end), Some(previous_cluster)) = (previous_end, previous_cluster) {
            let Some(gap) = page.text().get(previous_end..fragment.page_bytes.start) else {
                return Err(LocationError::Unverified);
            };
            if gap == "\n" {
                let Some(before) = cluster_run_range(page, previous_cluster) else {
                    return Err(LocationError::Unverified);
                };
                let Some(after) = cluster_run_range(page, fragment.clusters.start) else {
                    return Err(LocationError::Unverified);
                };
                let Some(a) = before.end.checked_sub(1) else {
                    return Err(LocationError::Unverified);
                };
                let b = after.start;
                let Some(runs) = page.runs().get(a..b) else {
                    return Err(LocationError::Unverified);
                };
                let mut newline = false;
                for run in runs {
                    match run.next {
                        Connection::Adjacent => {}
                        Connection::Line if run.soft_wrap => {}
                        Connection::Line | Connection::Block => newline = true,
                        _ => return Err(LocationError::Unverified),
                    }
                }
                if newline {
                    expected_copy.push('\n');
                }
            } else if !gap.is_empty() {
                return Err(LocationError::Unverified);
            }
        }
        let Some(clusters) = page.clusters().get(fragment.clusters.clone()) else {
            return Err(LocationError::Unverified);
        };
        if clusters.is_empty() {
            return Err(LocationError::Unverified);
        }
        let mut covered_start = None;
        let mut covered_end = None;
        for cluster in clusters {
            if !cluster.mapped {
                return Err(LocationError::Unverified);
            }
            if cluster.page_bytes.start < fragment.page_bytes.start
                || cluster.page_bytes.end > fragment.page_bytes.end
                || cluster.page_bytes.is_empty()
            {
                return Err(LocationError::Unverified);
            }
            covered_start = Some(
                covered_start.map_or(cluster.page_bytes.start, |value: usize| {
                    value.min(cluster.page_bytes.start)
                }),
            );
            covered_end = Some(covered_end.map_or(cluster.page_bytes.end, |value: usize| {
                value.max(cluster.page_bytes.end)
            }));
        }
        if covered_start != Some(fragment.page_bytes.start)
            || covered_end != Some(fragment.page_bytes.end)
        {
            return Err(LocationError::Unverified);
        }
        expected_copy.push_str(slice);
        visible.push_str(slice);
        previous_end = Some(fragment.page_bytes.end);
        previous_cluster = Some(fragment.clusters.end - 1);
    }
    if expected_copy != selection.copy {
        return Err(LocationError::Unverified);
    }
    Ok(visible)
}

fn projection_matches(projection: &ProjectionMatch, selection: &Selection) -> bool {
    if projection.precision != Precision::Exact
        || projection.fragments.len() != selection.fragments.len()
    {
        return false;
    }
    projection
        .fragments
        .iter()
        .zip(&projection.source)
        .zip(&selection.fragments)
        .all(|((resolved, source), selected)| {
            source.physical == selected.physical
                && source.page_bytes == selected.page_bytes
                && source.clusters == selected.clusters
                && source.quad == selected.quad
                && resolved.physical == selected.physical
                && resolved.quad == selected.quad
        })
}

fn boundary_positions(text: &str, atoms: &[(usize, usize)]) -> Vec<usize> {
    let mut positions: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    positions.push(text.len());
    positions
        .into_iter()
        .filter(|position| {
            !atoms
                .iter()
                .any(|&(start, end)| *position > start && *position < end)
        })
        .collect()
}

/// Capture one verified logical range from an exact page selection.
///
/// All occurrences in candidate body paragraphs are projected and compared to
/// the selection geometry; only a unique exact match becomes a location.
pub fn capture_selection(
    layout: &LayoutMap,
    pages: &[PageText],
    layout_revision: (u64, u64),
    identity: &LocationIdentity,
    selection: &Selection,
) -> Result<CapturedLocation, LocationError> {
    if identity.pair().is_none() {
        return Err(LocationError::InvalidRecord);
    }
    let visible = selection_range(selection, pages)?;
    let Some(first_visible) = visible.chars().next() else {
        return Err(LocationError::Unverified);
    };
    let Some(last_visible) = visible.chars().next_back() else {
        return Err(LocationError::Unverified);
    };
    let mut matched: Option<(&LayoutNode, TextRange, ProjectionMatch)> = None;
    for node in &layout.nodes {
        if node.text.is_empty() {
            continue;
        }
        let has_math = node.parts.iter().any(|part| part.kind == PartKind::Math);
        let mut candidates: Vec<(usize, usize)> = Vec::new();
        if !has_math {
            for (start, _) in node.text.match_indices(&visible) {
                candidates.push((start, start + visible.len()));
            }
        } else {
            let atoms: Vec<(usize, usize)> = node
                .parts
                .iter()
                .filter(|part| part.kind == PartKind::Math)
                .map(|part| (part.range.start, part.range.end))
                .collect();
            let boundaries = boundary_positions(&node.text, &atoms);
            let starts: Vec<usize> = boundaries
                .iter()
                .copied()
                .filter(|&position| {
                    position < node.text.len()
                        && (node.text[position..].starts_with(first_visible)
                            || atoms.iter().any(|&(start, _)| start == position))
                })
                .collect();
            let ends: Vec<usize> = boundaries
                .iter()
                .copied()
                .filter(|&position| {
                    position > 0
                        && (node.text[..position].ends_with(last_visible)
                            || atoms.iter().any(|&(_, end)| end == position)
                            || position == node.text.len())
                })
                .collect();
            for &start in &starts {
                for &end in &ends {
                    if end > start {
                        candidates.push((start, end));
                    }
                }
            }
        }
        for (start, end) in candidates {
            let range = start..end;
            let Ok(projection) = project_range(node, pages, layout_revision, &range) else {
                continue;
            };
            if !projection_matches(&projection, selection) {
                continue;
            }
            if matched.is_some() {
                return Err(LocationError::Ambiguous);
            }
            if node.kind != NodeKind::Paragraph {
                return Err(LocationError::UnsupportedNode);
            }
            matched = Some((node, TextRange::new(start, end), projection));
        }
    }
    let Some((node, range, projection)) = matched else {
        return Err(LocationError::Unverified);
    };
    let bookmark =
        Bookmark::from_layout_range(layout, node.id.as_str(), range).map_err(bookmark_error)?;
    let resolved = resolve_from_projection(node, range, projection)?;
    let location = ReadingLocation {
        resource_key: identity.resource_key.clone(),
        revision: identity.revision.clone(),
        bookmark,
    };
    validate_location(&location)?;
    Ok(CapturedLocation { location, resolved })
}

fn validate_location(location: &ReadingLocation) -> Result<(), LocationError> {
    if saved_pair(location).is_none() {
        return Err(LocationError::InvalidRecord);
    }
    let bookmark = &location.bookmark;
    if bookmark.node_id.as_str().len() > MAX_NODE_BYTES
        || bookmark.quote.is_empty()
        || bookmark.range.is_empty()
        || bookmark.range.end.checked_sub(bookmark.range.start) != Some(bookmark.quote.len())
        || bookmark.prefix.chars().count() > MAX_CONTEXT_CHARS
        || bookmark.suffix.chars().count() > MAX_CONTEXT_CHARS
    {
        return Err(LocationError::InvalidRecord);
    }
    Ok(())
}

/// Serialize a bounded, versioned JSON location record.
pub fn encode_location(location: &ReadingLocation) -> Result<String, LocationError> {
    validate_location(location)?;
    let bookmark = &location.bookmark;
    let mut out = String::new();
    out.push_str("{\n  \"version\": ");
    out.push_str(&LOCATION_VERSION.to_string());
    out.push_str(",\n  \"resource_key\": ");
    write_json_string(&mut out, &location.resource_key);
    out.push_str(",\n  \"revision\": ");
    write_json_string(&mut out, &location.revision);
    out.push_str(",\n  \"node_id\": ");
    write_json_string(&mut out, bookmark.node_id.as_str());
    out.push_str(",\n  \"range_start\": ");
    out.push_str(&bookmark.range.start.to_string());
    out.push_str(",\n  \"range_end\": ");
    out.push_str(&bookmark.range.end.to_string());
    out.push_str(",\n  \"quote\": ");
    write_json_string(&mut out, &bookmark.quote);
    out.push_str(",\n  \"prefix\": ");
    write_json_string(&mut out, &bookmark.prefix);
    out.push_str(",\n  \"suffix\": ");
    write_json_string(&mut out, &bookmark.suffix);
    out.push_str("\n}\n");
    if out.len() > MAX_LOCATION_BYTES {
        return Err(LocationError::TooLarge);
    }
    Ok(out)
}

fn write_json_string(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            value if (value as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", value as u32));
            }
            value => out.push(value),
        }
    }
    out.push('"');
}

struct Json<'a> {
    source: &'a str,
    position: usize,
}

impl<'a> Json<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            position: 0,
        }
    }

    fn remaining(&self) -> &'a str {
        &self.source[self.position..]
    }

    fn skip_whitespace(&mut self) {
        self.position += self
            .remaining()
            .bytes()
            .take_while(|byte| matches!(byte, b' ' | b'\n' | b'\r' | b'\t'))
            .count();
    }

    fn expect(&mut self, byte: u8) -> Result<(), LocationError> {
        self.skip_whitespace();
        if self.remaining().as_bytes().first() == Some(&byte) {
            self.position += 1;
            Ok(())
        } else {
            Err(LocationError::InvalidRecord)
        }
    }

    fn parse_string(&mut self) -> Result<String, LocationError> {
        self.skip_whitespace();
        if self.remaining().as_bytes().first() != Some(&b'"') {
            return Err(LocationError::InvalidRecord);
        }
        self.position += 1;
        let mut out = String::new();
        let mut segment = self.position;
        loop {
            let bytes = self.source.as_bytes();
            let Some(&byte) = bytes.get(self.position) else {
                return Err(LocationError::InvalidRecord);
            };
            match byte {
                b'"' => {
                    out.push_str(&self.source[segment..self.position]);
                    self.position += 1;
                    return Ok(out);
                }
                b'\\' => {
                    out.push_str(&self.source[segment..self.position]);
                    self.position += 1;
                    let Some(&escape) = self.source.as_bytes().get(self.position) else {
                        return Err(LocationError::InvalidRecord);
                    };
                    self.position += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut code = u32::from(self.parse_hex4()?);
                            if (0xd800..=0xdbff).contains(&code) {
                                if self.remaining().as_bytes().starts_with(b"\\u") {
                                    self.position += 2;
                                } else {
                                    return Err(LocationError::InvalidRecord);
                                }
                                let low = self.parse_hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) {
                                    return Err(LocationError::InvalidRecord);
                                }
                                code = 0x1_0000 + ((code - 0xd800) << 10) + u32::from(low - 0xdc00);
                            } else if (0xdc00..=0xdfff).contains(&code) {
                                return Err(LocationError::InvalidRecord);
                            }
                            out.push(char::from_u32(code).ok_or(LocationError::InvalidRecord)?);
                        }
                        _ => return Err(LocationError::InvalidRecord),
                    }
                    segment = self.position;
                }
                0..=0x1f => return Err(LocationError::InvalidRecord),
                _ => self.position += 1,
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, LocationError> {
        let Some(bytes) = self.source.as_bytes().get(self.position..self.position + 4) else {
            return Err(LocationError::InvalidRecord);
        };
        let mut value = 0u16;
        for byte in bytes {
            let digit = match byte {
                b'0'..=b'9' => u16::from(byte - b'0'),
                b'a'..=b'f' => u16::from(byte - b'a') + 10,
                b'A'..=b'F' => u16::from(byte - b'A') + 10,
                _ => return Err(LocationError::InvalidRecord),
            };
            value = (value << 4) | digit;
        }
        self.position += 4;
        Ok(value)
    }

    fn parse_u64(&mut self) -> Result<u64, LocationError> {
        self.skip_whitespace();
        let bytes = self.remaining().as_bytes();
        let Some(&first) = bytes.first() else {
            return Err(LocationError::InvalidRecord);
        };
        if !first.is_ascii_digit() {
            return Err(LocationError::InvalidRecord);
        }
        if first == b'0' && bytes.get(1).is_some_and(u8::is_ascii_digit) {
            return Err(LocationError::InvalidRecord);
        }
        let mut value = 0u64;
        let mut length = 0usize;
        for &byte in bytes {
            if !byte.is_ascii_digit() {
                break;
            }
            value = value
                .checked_mul(10)
                .and_then(|value| value.checked_add(u64::from(byte - b'0')))
                .ok_or(LocationError::InvalidRecord)?;
            length += 1;
        }
        if length == 0 {
            return Err(LocationError::InvalidRecord);
        }
        self.position += length;
        Ok(value)
    }
}

/// Parse and validate a bounded versioned JSON location record.
pub fn decode_location(bytes: &[u8]) -> Result<ReadingLocation, LocationError> {
    if bytes.len() > MAX_LOCATION_BYTES {
        return Err(LocationError::TooLarge);
    }
    let source = std::str::from_utf8(bytes).map_err(|_| LocationError::InvalidRecord)?;
    let mut json = Json::new(source);
    json.expect(b'{')?;
    let mut seen = 0u16;
    let mut version = None;
    let mut resource_key = None;
    let mut revision = None;
    let mut node_id = None;
    let mut range_start = None;
    let mut range_end = None;
    let mut quote = None;
    let mut prefix = None;
    let mut suffix = None;
    json.skip_whitespace();
    if json.remaining().as_bytes().first() == Some(&b'}') {
        return Err(LocationError::InvalidRecord);
    }
    loop {
        json.skip_whitespace();
        let key = json.parse_string()?;
        json.expect(b':')?;
        let mut mark = |bit: u16| -> Result<(), LocationError> {
            if seen & bit != 0 {
                return Err(LocationError::InvalidRecord);
            }
            seen |= bit;
            Ok(())
        };
        match key.as_str() {
            "version" => {
                mark(1)?;
                version = Some(json.parse_u64()?);
            }
            "resource_key" => {
                mark(2)?;
                resource_key = Some(json.parse_string()?);
            }
            "revision" => {
                mark(4)?;
                revision = Some(json.parse_string()?);
            }
            "node_id" => {
                mark(8)?;
                node_id = Some(json.parse_string()?);
            }
            "range_start" => {
                mark(16)?;
                range_start = Some(json.parse_u64()?);
            }
            "range_end" => {
                mark(32)?;
                range_end = Some(json.parse_u64()?);
            }
            "quote" => {
                mark(64)?;
                quote = Some(json.parse_string()?);
            }
            "prefix" => {
                mark(128)?;
                prefix = Some(json.parse_string()?);
            }
            "suffix" => {
                mark(256)?;
                suffix = Some(json.parse_string()?);
            }
            _ => return Err(LocationError::InvalidRecord),
        }
        json.skip_whitespace();
        match json.remaining().as_bytes().first() {
            Some(b',') => json.position += 1,
            Some(b'}') => {
                json.position += 1;
                break;
            }
            _ => return Err(LocationError::InvalidRecord),
        }
    }
    if seen != 0x1ff || !json.remaining().trim().is_empty() {
        return Err(LocationError::InvalidRecord);
    }
    let version = u32::try_from(version.ok_or(LocationError::InvalidRecord)?)
        .map_err(|_| LocationError::UnsupportedVersion(u32::MAX))?;
    if version != LOCATION_VERSION {
        return Err(LocationError::UnsupportedVersion(version));
    }
    let start = usize::try_from(range_start.ok_or(LocationError::InvalidRecord)?)
        .map_err(|_| LocationError::InvalidRecord)?;
    let end = usize::try_from(range_end.ok_or(LocationError::InvalidRecord)?)
        .map_err(|_| LocationError::InvalidRecord)?;
    let node_id = node_id.ok_or(LocationError::InvalidRecord)?;
    let node_id = ContentId::new(node_id).map_err(|_| LocationError::InvalidRecord)?;
    let location = ReadingLocation {
        resource_key: resource_key.ok_or(LocationError::InvalidRecord)?,
        revision: revision.ok_or(LocationError::InvalidRecord)?,
        bookmark: Bookmark {
            node_id,
            quote: quote.ok_or(LocationError::InvalidRecord)?,
            range: TextRange::new(start, end),
            prefix: prefix.ok_or(LocationError::InvalidRecord)?,
            suffix: suffix.ok_or(LocationError::InvalidRecord)?,
        },
    };
    validate_location(&location)?;
    Ok(location)
}

/// Write a new local location file without overwriting or following symlinks.
pub fn save_location(path: &Path, location: &ReadingLocation) -> Result<usize, LocationError> {
    let encoded = encode_location(location)?;
    let bytes = encoded.as_bytes();
    match fs::symlink_metadata(path) {
        Ok(_) => return Err(LocationError::AlreadyExists),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(LocationError::Io(error.kind().to_string())),
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(LocationError::AlreadyExists);
        }
        Err(error) => return Err(LocationError::Io(error.kind().to_string())),
    };
    if let Err(error) = file.write_all(bytes).and_then(|_| file.flush()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(LocationError::Io(error.kind().to_string()));
    }
    Ok(bytes.len())
}

/// Read an explicitly chosen local location file, refusing symlinks and >64 KiB.
pub fn load_location(path: &Path) -> Result<ReadingLocation, LocationError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| LocationError::Io(error.kind().to_string()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(LocationError::NotRegular);
    }
    if metadata.len() > MAX_LOCATION_BYTES as u64 {
        return Err(LocationError::TooLarge);
    }
    let mut file = File::open(path).map_err(|error| LocationError::Io(error.kind().to_string()))?;
    let opened = file
        .metadata()
        .map_err(|error| LocationError::Io(error.kind().to_string()))?;
    if !opened.is_file() {
        return Err(LocationError::NotRegular);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (metadata.dev(), metadata.ino()) != (opened.dev(), opened.ino()) {
            return Err(LocationError::NotRegular);
        }
    }
    if opened.len() > MAX_LOCATION_BYTES as u64 {
        return Err(LocationError::TooLarge);
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take((MAX_LOCATION_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| LocationError::Io(error.kind().to_string()))?;
    if bytes.len() > MAX_LOCATION_BYTES {
        return Err(LocationError::TooLarge);
    }
    decode_location(&bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        edition::{Columns, EditionShowcase, WebScale},
        project::{LocalEdition, LocalEditionOptions, LocalInputFormat},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

    fn examples_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let id = NEXT_TEMP.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-location-{}-{}-{}",
            std::process::id(),
            tag,
            id
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn local_options(
        input: std::path::PathBuf,
        format: LocalInputFormat,
        assets_dir: Option<std::path::PathBuf>,
    ) -> LocalEditionOptions {
        LocalEditionOptions {
            input,
            format,
            font_dir: examples_dir().join("chapter"),
            body_font: "InkFacet Chapter".into(),
            assets_dir,
            allow_content_newlines: false,
        }
    }

    fn all_pages(edition: &LocalEdition) -> Vec<PageText> {
        (1..=edition.pages())
            .map(|physical| edition.prepared().document.page_text(physical).unwrap())
            .collect()
    }

    fn capture_local(
        edition: &LocalEdition,
        selection: &Selection,
    ) -> Result<CapturedLocation, LocationError> {
        let prepared = edition.prepared();
        let pages = all_pages(edition);
        let identity = local_identity(&prepared.layout);
        capture_selection(
            &prepared.layout,
            &pages,
            prepared.revision,
            &identity,
            selection,
        )
    }

    fn resolve_local(
        edition: &LocalEdition,
        saved: &ReadingLocation,
    ) -> Result<ResolvedLocation, LocationError> {
        let prepared = edition.prepared();
        let pages = all_pages(edition);
        let identity = local_identity(&prepared.layout);
        resolve(
            &prepared.layout,
            &pages,
            prepared.revision,
            &identity,
            saved,
        )
    }

    fn select_in_label(page: &PageText, label: &str, quote: &str) -> Selection {
        let scope = page
            .scopes()
            .iter()
            .find(|scope| scope.label == label)
            .expect("label scope on page");
        let bounds = scope.page_bytes.clone().expect("complete one-page scope");
        let hits = page.search(quote, QueryLimits::default()).unwrap().hits;
        hits.into_iter()
            .find(|hit| {
                !hit.selection.fragments.is_empty()
                    && hit.selection.fragments.iter().all(|fragment| {
                        bounds.start <= fragment.page_bytes.start
                            && fragment.page_bytes.end <= bounds.end
                    })
            })
            .expect("quote inside label scope")
            .selection
    }

    fn verify_resolution_text(
        edition: &LocalEdition,
        resolved: &ResolvedLocation,
        quote: &str,
        before: &str,
        after: &str,
    ) {
        let pages = all_pages(edition);
        assert!(!resolved.fragments.is_empty());
        let mut copy = String::new();
        for fragment in &resolved.fragments {
            let page = pages
                .iter()
                .find(|page| page.physical() == fragment.physical)
                .expect("fragment page exists");
            let slice = page.text().get(fragment.page_bytes.clone()).unwrap();
            assert_eq!(slice, fragment_slice(page, fragment));
            copy.push_str(slice);
            let clusters = page.clusters().get(fragment.clusters.clone()).unwrap();
            let first = fragment.clusters.start;
            let last = fragment.clusters.end - 1;
            if before.is_empty() {
                assert!(first == 0 || !page.text()[..clusters[0].page_bytes.start].ends_with("先"));
            } else {
                let prev = &page.clusters()[first - 1];
                assert_eq!(page.text().get(prev.page_bytes.clone()).unwrap(), before);
                assert_eq!(clusters[0].page_bytes.start, prev.page_bytes.end);
            }
            if after.is_empty() {
                assert!(last + 1 == page.clusters().len());
            } else {
                let next = &page.clusters()[last + 1];
                assert_eq!(page.text().get(next.page_bytes.clone()).unwrap(), after);
                assert_eq!(
                    clusters.last().unwrap().page_bytes.end,
                    next.page_bytes.start
                );
            }
        }
        assert_eq!(copy, quote);
    }

    fn fragment_slice<'a>(page: &'a PageText, fragment: &ResolvedFragment) -> &'a str {
        page.text().get(fragment.page_bytes.clone()).unwrap()
    }

    fn baseline_chapter() -> (LocalEdition, ReadingLocation) {
        let options = local_options(
            examples_dir().join("edition/chapter-html/chapter.json"),
            LocalInputFormat::ChapterJson,
            None,
        );
        let edition = LocalEdition::new(options).unwrap();
        let quote = "再复核一次";
        let page_number = edition.prepared().label_location("p3135").unwrap().0;
        let page = edition.prepared().document.page_text(page_number).unwrap();
        let selection = select_in_label(&page, "p3135", quote);
        let captured = capture_local(&edition, &selection).unwrap();
        assert_eq!(captured.location.bookmark.node_id.as_str(), "p3135");
        (edition, captured.location)
    }

    fn write_chapter_variant(tag: &str, source: &str) -> LocalEditionOptions {
        let root = temp_dir(tag);
        let input = root.join("chapter.html");
        fs::write(&input, source).unwrap();
        local_options(
            input,
            LocalInputFormat::ChapterHtml,
            Some(examples_dir().join("edition/chapter-html")),
        )
    }

    fn chapter_html() -> String {
        fs::read_to_string(examples_dir().join("edition/chapter-html/chapter.html")).unwrap()
    }

    #[test]
    fn record_file_policy_limits_and_corruptions() {
        let location = ReadingLocation {
            resource_key: "000000000000000a".into(),
            revision: "000000000000000b".into(),
            bookmark: Bookmark {
                node_id: ContentId::new("p-saved").unwrap(),
                quote: "弦\"\\\n\t".into(),
                range: TextRange::new(4, 4 + "弦\"\\\n\t".len()),
                prefix: "前".into(),
                suffix: "后".into(),
            },
        };
        let encoded = encode_location(&location).unwrap();
        assert!(encoded.contains("弦\\\"\\\\\\n\\t"));
        assert!(!encoded.contains("inkfacet-location"));
        assert_eq!(decode_location(encoded.as_bytes()).unwrap(), location);

        let root = temp_dir("record");
        let path = root.join("saved.json");
        let bytes = save_location(&path, &location).unwrap();
        assert_eq!(bytes, encoded.len());
        assert_eq!(fs::read(&path).unwrap(), encoded.as_bytes());
        assert_eq!(load_location(&path).unwrap(), location);
        assert_eq!(
            save_location(&path, &location),
            Err(LocationError::AlreadyExists)
        );
        assert_eq!(fs::read(&path).unwrap(), encoded.as_bytes());

        let mut oversized = location.clone();
        oversized.bookmark.quote = "弦".repeat(MAX_LOCATION_BYTES);
        oversized.bookmark.range = TextRange::new(0, oversized.bookmark.quote.len());
        assert_eq!(encode_location(&oversized), Err(LocationError::TooLarge));
        let oversized_path = root.join("oversized.json");
        assert_eq!(
            save_location(&oversized_path, &oversized),
            Err(LocationError::TooLarge)
        );
        assert!(!oversized_path.exists());
        fs::write(&oversized_path, vec![b' '; MAX_LOCATION_BYTES + 1]).unwrap();
        assert_eq!(load_location(&oversized_path), Err(LocationError::TooLarge));
        assert_eq!(
            decode_location(" ".repeat(MAX_LOCATION_BYTES + 1).as_bytes()),
            Err(LocationError::TooLarge)
        );
        let at_limit = " ".repeat(MAX_LOCATION_BYTES);
        assert_eq!(
            decode_location(at_limit.as_bytes()),
            Err(LocationError::InvalidRecord)
        );
        assert!(load_location(&root).is_err());
        assert_eq!(load_location(&root), Err(LocationError::NotRegular));
        assert_eq!(
            save_location(&root, &location),
            Err(LocationError::AlreadyExists)
        );

        #[cfg(unix)]
        {
            let link = root.join("link.json");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert_eq!(load_location(&link), Err(LocationError::NotRegular));
            assert_eq!(
                save_location(&link, &location),
                Err(LocationError::AlreadyExists)
            );
            assert_eq!(fs::read(&path).unwrap(), encoded.as_bytes());
        }

        assert_eq!(
            decode_location(&[0xff, 0xfe]),
            Err(LocationError::InvalidRecord)
        );
        assert!(matches!(
            decode_location(
                encoded
                    .replace("\"version\": 1", "\"version\": 2")
                    .as_bytes()
            ),
            Err(LocationError::UnsupportedVersion(2))
        ));
        assert_eq!(
            decode_location(
                encoded
                    .replacen("{\n", "{\n  \"version\": 1,\n", 1)
                    .as_bytes()
            ),
            Err(LocationError::InvalidRecord)
        );
        assert_eq!(
            decode_location(format!("{encoded}{{}}").as_bytes()),
            Err(LocationError::InvalidRecord)
        );
        assert_eq!(
            decode_location(
                encoded
                    .replace("\"prefix\": \"前\"", "\"prefix\": \"\\q\"")
                    .as_bytes()
            ),
            Err(LocationError::InvalidRecord)
        );
        assert_eq!(
            decode_location(
                encoded
                    .replacen("\"node_id\": \"p-saved\"", "\"node_id\": \"1bad\"", 1)
                    .as_bytes()
            ),
            Err(LocationError::InvalidRecord)
        );
        assert_eq!(
            decode_location(
                encoded
                    .replacen("\"range_end\": ", "\"range_end\": 9", 1)
                    .as_bytes()
            ),
            Err(LocationError::InvalidRecord)
        );
        assert!(
            decode_location(
                encoded
                    .replace("  \"suffix\":", "  \"other\": 1,\n  \"suffix\":")
                    .as_bytes()
            )
            .is_err()
        );
        let mut over_context = location.clone();
        over_context.bookmark.prefix = "前".repeat(MAX_CONTEXT_CHARS + 1);
        assert_eq!(
            encode_location(&over_context),
            Err(LocationError::InvalidRecord)
        );
        let mut mismatched = location.clone();
        mismatched.bookmark.range = TextRange::new(4, mismatched.bookmark.range.end + 1);
        assert_eq!(
            encode_location(&mismatched),
            Err(LocationError::InvalidRecord)
        );
        let mut upper_key = location.clone();
        upper_key.resource_key = "000000000000000A".into();
        assert_eq!(
            encode_location(&upper_key),
            Err(LocationError::InvalidRecord)
        );
    }

    #[test]
    fn second_occurrence_survives_columns_relaunch_and_web_scales() {
        let options = local_options(
            examples_dir().join("edition/chapter-html/chapter.json"),
            LocalInputFormat::ChapterJson,
            None,
        );
        let mut edition = LocalEdition::new(options.clone()).unwrap();
        {
            let layout = &edition.prepared().layout;
            let repeated: Vec<&str> = layout
                .nodes
                .iter()
                .filter(|node| {
                    node.kind == NodeKind::Paragraph && node.text == "先记下读数，再复核一次。"
                })
                .map(|node| node.id.as_str())
                .collect();
            assert_eq!(repeated, vec!["p303236", "p3135"]);
        }
        let identity = local_identity(&edition.prepared().layout);
        let quote = "再复核一次";
        let second_page = edition.prepared().label_location("p3135").unwrap().0;
        let page = edition.prepared().document.page_text(second_page).unwrap();
        let selection = select_in_label(&page, "p3135", quote);
        let captured = capture_local(&edition, &selection).unwrap();
        let start = "先记下读数，".len();
        assert_eq!(captured.location.bookmark.node_id.as_str(), "p3135");
        assert_eq!(
            captured.location.bookmark.range,
            TextRange::new(start, start + quote.len())
        );
        assert_eq!(captured.location.bookmark.quote, quote);
        assert_eq!(captured.location.resource_key, identity.resource_key);
        assert_eq!(captured.location.revision, identity.revision);
        verify_resolution_text(&edition, &captured.resolved, quote, "，", "。");

        let root = temp_dir("second");
        let path = root.join("location.json");
        save_location(&path, &captured.location).unwrap();
        let loaded = load_location(&path).unwrap();
        assert_eq!(loaded, captured.location);
        assert!(
            !fs::read_to_string(&path)
                .unwrap()
                .contains(root.to_str().unwrap())
        );

        let old_revision = edition.prepared().revision;
        assert!(edition.switch_columns(Columns::Two).unwrap());
        assert_ne!(edition.prepared().revision, old_revision);
        let two_columns_identity = local_identity(&edition.prepared().layout);
        assert_eq!(two_columns_identity, identity);
        let two_columns = resolve_local(&edition, &loaded).unwrap();
        assert_eq!(two_columns.node_id, "p3135");
        assert_eq!(
            two_columns.range,
            TextRange::new(start, start + quote.len())
        );
        verify_resolution_text(&edition, &two_columns, quote, "，", "。");
        assert_eq!(two_columns.quote, quote);
        assert!(matches!(
            capture_local(&edition, &selection),
            Err(LocationError::StaleSelection)
                | Err(LocationError::Unverified)
                | Err(LocationError::UnsupportedSelection)
        ));

        let mut relaunched = LocalEdition::new(options).unwrap();
        assert_eq!(local_identity(&relaunched.prepared().layout), identity);
        let restored = resolve_local(&relaunched, &loaded).unwrap();
        assert_eq!(restored.node_id, "p3135");
        assert_eq!(restored.range, two_columns.range);
        verify_resolution_text(&relaunched, &restored, quote, "，", "。");

        let print_pages = relaunched.pages();
        let print_compiles = relaunched.print_compiles();
        assert!(relaunched.set_web_scale(WebScale::Percent150).unwrap());
        assert_eq!(local_identity(&relaunched.prepared().layout), identity);
        assert_eq!(relaunched.pages(), print_pages);
        assert_eq!(relaunched.print_compiles(), print_compiles);
        let scaled = resolve_local(&relaunched, &loaded).unwrap();
        assert_eq!(scaled.page, restored.page);
        assert_eq!(scaled.fragments, restored.fragments);
        verify_resolution_text(&relaunched, &scaled, quote, "，", "。");

        assert!(relaunched.set_web_scale(WebScale::Percent200).unwrap());
        assert_eq!(local_identity(&relaunched.prepared().layout), identity);
        assert_eq!(relaunched.print_compiles(), print_compiles);
        let double = resolve_local(&relaunched, &loaded).unwrap();
        assert_eq!(double.fragments, restored.fragments);
        verify_resolution_text(&relaunched, &double, quote, "，", "。");
    }

    #[test]
    fn edited_layouts_relocate_uniquely_or_reject_ambiguity_and_staleness() {
        let (_, saved) = baseline_chapter();
        let quote = "再复核一次";
        let original_range = saved.bookmark.range;
        let original_text = chapter_html();

        let inserted_paragraph = original_text.replacen(
            "<p id=\"15\" anchor=\"\">",
            "<p id=\"99\" anchor=\"\">先记下读数，再复核一次。</p>\n  <p id=\"15\" anchor=\"\">",
            1,
        );
        assert_ne!(inserted_paragraph, original_text);
        let edition =
            LocalEdition::new(write_chapter_variant("insert-before", &inserted_paragraph)).unwrap();
        let identity = local_identity(&edition.prepared().layout);
        let base_identity = local_identity(&baseline_chapter().0.prepared().layout);
        assert_eq!(identity.resource_key, base_identity.resource_key);
        assert_ne!(identity.revision, base_identity.revision);
        let relocated = resolve_local(&edition, &saved).unwrap();
        assert_eq!(relocated.node_id, "p3135");
        assert_eq!(relocated.range, original_range);
        verify_resolution_text(&edition, &relocated, quote, "，", "。");

        let edited_text = original_text.replacen(
            "<p id=\"15\" anchor=\"\">先记下读数，再复核一次。</p>",
            "<p id=\"15\" anchor=\"\">先记下读数，再先记下读数，再复核一次。</p>",
            1,
        );
        assert_ne!(edited_text, original_text);
        let edition =
            LocalEdition::new(write_chapter_variant("insert-inline", &edited_text)).unwrap();
        let shifted = resolve_local(&edition, &saved).unwrap();
        assert_eq!(shifted.node_id, "p3135");
        let expected_start = "先记下读数，再先记下读数，".len();
        assert_eq!(
            shifted.range,
            TextRange::new(expected_start, expected_start + quote.len())
        );
        verify_resolution_text(&edition, &shifted, quote, "，", "。");

        let repeated_inside = "弦".repeat(25)
            + quote
            + &"弦".repeat(25)
            + &"弦".repeat(25)
            + quote
            + &"弦".repeat(25);
        let tied_text = original_text.replacen(
            "<p id=\"15\" anchor=\"\">先记下读数，再复核一次。</p>",
            &format!("<p id=\"15\" anchor=\"\">{repeated_inside}</p>"),
            1,
        );
        assert_ne!(tied_text, original_text);
        let edition = LocalEdition::new(write_chapter_variant("tie", &tied_text)).unwrap();
        assert_eq!(
            resolve_local(&edition, &saved),
            Err(LocationError::Ambiguous)
        );

        let missing_node = original_text.replacen(
            "<p id=\"15\" anchor=\"\">先记下读数，再复核一次。</p>",
            "",
            1,
        );
        let edition =
            LocalEdition::new(write_chapter_variant("missing-node", &missing_node)).unwrap();
        assert_eq!(resolve_local(&edition, &saved), Err(LocationError::Missing));

        let split_paragraph = original_text.replacen(
            "<p id=\"15\" anchor=\"\">先记下读数，再复核一次。</p>",
            "<p id=\"15\" anchor=\"\">先记下读数，</p>\n  <p id=\"ff\" anchor=\"\">再复核一次。</p>",
            1,
        );
        assert_ne!(split_paragraph, original_text);
        let edition =
            LocalEdition::new(write_chapter_variant("split-lines", &split_paragraph)).unwrap();
        assert_eq!(resolve_local(&edition, &saved), Err(LocationError::Missing));

        let missing_quote = original_text.replacen(
            "<p id=\"15\" anchor=\"\">先记下读数，再复核一次。</p>",
            "<p id=\"15\" anchor=\"\">先记下读数。</p>",
            1,
        );
        let edition =
            LocalEdition::new(write_chapter_variant("missing-quote", &missing_quote)).unwrap();
        assert_eq!(resolve_local(&edition, &saved), Err(LocationError::Missing));

        let mut stale = saved.clone();
        stale.bookmark.range = TextRange::new(original_range.start + 1, original_range.end + 1);
        let (fresh, _) = baseline_chapter();
        assert_eq!(resolve_local(&fresh, &stale), Err(LocationError::Stale));

        let mut wrong_resource = saved.clone();
        wrong_resource.resource_key = "0000000000000000".into();
        assert_eq!(
            resolve_local(&fresh, &wrong_resource),
            Err(LocationError::ResourceMismatch)
        );
        let mut wrong_revision_projection = saved.clone();
        let prepared = fresh.prepared();
        let pages = all_pages(&fresh);
        let identity = local_identity(&prepared.layout);
        assert_eq!(
            resolve(
                &prepared.layout,
                &pages,
                (prepared.revision.0, prepared.revision.1 + 7),
                &identity,
                &wrong_revision_projection
            ),
            Err(LocationError::Stale)
        );
        assert_eq!(
            decode_location(b"not json"),
            Err(LocationError::InvalidRecord)
        );
        wrong_revision_projection.revision = "zzzzzzzzzzzzzzzz".into();
        assert_eq!(
            resolve_local(&fresh, &wrong_revision_projection),
            Err(LocationError::InvalidRecord)
        );

        let other_root = temp_dir("other-resource");
        let chord = examples_dir().join("edition/chord-note.md");
        fs::copy(&chord, other_root.join("chord-note.md")).unwrap();
        fs::copy(
            examples_dir().join("edition/mark.png"),
            other_root.join("mark.png"),
        )
        .unwrap();
        let other = LocalEdition::new(local_options(
            other_root.join("chord-note.md"),
            LocalInputFormat::Markdown,
            None,
        ))
        .unwrap();
        assert_ne!(
            local_identity(&other.prepared().layout).resource_key,
            saved.resource_key
        );
        assert_eq!(
            resolve_local(&other, &saved),
            Err(LocationError::ResourceMismatch)
        );
    }

    #[test]
    fn capture_rejects_unsupported_figures_partial_math_and_unverified_truncation() {
        let options = local_options(
            examples_dir().join("edition/chapter-html/chapter.json"),
            LocalInputFormat::ChapterJson,
            None,
        );
        let edition = LocalEdition::new(options).unwrap();
        let caption = "表 1 测点与弦线";
        let hits: Vec<(usize, Selection)> = all_pages(&edition)
            .iter()
            .filter_map(|page| {
                let hits = page.search(caption, QueryLimits::default()).unwrap().hits;
                hits.into_iter()
                    .next()
                    .map(|hit| (page.physical(), hit.selection))
            })
            .collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(
            capture_local(&edition, &hits[0].1),
            Err(LocationError::UnsupportedNode)
        );

        let page_number = edition.prepared().label_location("p3135").unwrap().0;
        let page = edition.prepared().document.page_text(page_number).unwrap();
        let scope = page
            .scopes()
            .iter()
            .find(|scope| scope.label == "p3135")
            .unwrap();
        let bounds = scope.page_bytes.clone().unwrap();
        let mid = bounds.start + "先记下读数，再".len();
        assert!(page.text().is_char_boundary(mid));
        let adjacent_pair = page
            .fragments(bounds.start..mid, QueryLimits::default())
            .unwrap();
        assert_eq!(adjacent_pair.copy, "先记下读数，再");
        let captured = capture_local(&edition, &adjacent_pair).unwrap();
        assert_eq!(captured.location.bookmark.node_id.as_str(), "p3135");
        assert_eq!(captured.location.bookmark.quote, "先记下读数，再");

        let multi_boundary = page
            .fragments(
                bounds.start..bounds.start + "先".len(),
                QueryLimits::default(),
            )
            .unwrap();
        assert_eq!(multi_boundary.precision, Precision::Exact);
        let boundary = capture_local(&edition, &multi_boundary).unwrap();
        assert_eq!(boundary.location.bookmark.quote, "先");
        let mut non_boundary = page
            .fragments(bounds.start..bounds.start + 1, QueryLimits::default())
            .unwrap_err();
        assert_eq!(non_boundary, QueryError::InvalidRange);
        non_boundary = page
            .fragments(bounds.start..mid + 1, QueryLimits::default())
            .unwrap_err();
        assert_eq!(non_boundary, QueryError::InvalidRange);

        let mut first_page_only = all_pages(&edition);
        first_page_only.truncate(1);
        let first_page = &first_page_only[0];
        let first_scope = first_page
            .scopes()
            .iter()
            .find(|scope| scope.label == "p303236")
            .unwrap();
        let first_bounds = first_scope.page_bytes.clone().unwrap();
        let first_hit = select_in_label(first_page, "p303236", "再复核一次");
        assert!(first_bounds.end >= first_hit.fragments[0].page_bytes.end);

        let long_paragraph = "先记下读数，再复核一次。".repeat(165);
        let synthetic = format!(
            "<div class=\"ChapterWrap Content\" data-id=\"01\">\n  <h1 class=\"Chapter\">1 量一块圆石板上的弦</h1>\n  <p id=\"02\" anchor=\"\">{long_paragraph}</p>\n</div>\n"
        );
        let cross = LocalEdition::new(write_chapter_variant("cross-page", &synthetic)).unwrap();
        let cross_pages = all_pages(&cross);
        assert!(cross_pages.len() >= 2);
        let long_node = cross
            .prepared()
            .layout
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Paragraph)
            .unwrap();
        assert_eq!(long_node.text, long_paragraph);
        let first_page_hit = {
            let page = &cross_pages[0];
            let hits = page
                .search("再复核一次", QueryLimits::default())
                .unwrap()
                .hits;
            hits.into_iter()
                .find(|hit| {
                    hit.selection
                        .fragments
                        .iter()
                        .all(|f| f.page_bytes.end <= page.text().len())
                })
                .unwrap()
                .selection
        };
        let prepared = cross.prepared();
        let identity = local_identity(&prepared.layout);
        assert_eq!(
            capture_selection(
                &prepared.layout,
                &cross_pages[..1],
                prepared.revision,
                &identity,
                &first_page_hit
            ),
            Err(LocationError::Unverified)
        );
        let whole = capture_selection(
            &prepared.layout,
            &cross_pages,
            prepared.revision,
            &identity,
            &first_page_hit,
        )
        .unwrap();
        assert_eq!(
            whole.location.bookmark.node_id.as_str(),
            long_node.id.as_str()
        );
        let resolved = resolve(
            &prepared.layout,
            &cross_pages,
            prepared.revision,
            &identity,
            &whole.location,
        )
        .unwrap();
        assert_eq!(resolved.quote, "再复核一次");
        assert!(!resolved.fragments.is_empty());
        assert!(
            resolve(
                &prepared.layout,
                &cross_pages[..1],
                prepared.revision,
                &identity,
                &whole.location,
            )
            .is_err()
        );
        let mut cross_two =
            LocalEdition::new(write_chapter_variant("cross-page-two", &synthetic)).unwrap();
        cross_two.switch_columns(Columns::Two).unwrap();
        let two_pages = all_pages(&cross_two);
        let moved = resolve(
            &cross_two.prepared().layout,
            &two_pages,
            cross_two.prepared().revision,
            &local_identity(&cross_two.prepared().layout),
            &whole.location,
        )
        .unwrap();
        assert_eq!(moved.range, whole.location.bookmark.range);
        assert_eq!(moved.quote, "再复核一次");

        let mut showcase = EditionShowcase::new().unwrap();
        showcase.ensure_initial_layout().unwrap();
        let prepared = showcase.prepared().unwrap();
        let bridge_identity = local_identity(&prepared.layout);
        let triangle = prepared.layout.node("p-triangle").unwrap();
        assert!(triangle.text.contains("第一段就长 r 减 h。"));
        let page_text = prepared
            .page_texts()
            .iter()
            .find(|page| {
                page.scopes()
                    .iter()
                    .any(|scope| scope.label == "p-triangle")
            })
            .unwrap();
        let paragraph_hits = page_text
            .search("第一段就长", QueryLimits::default())
            .unwrap()
            .hits;
        assert_eq!(paragraph_hits.len(), 1);
        let line_start = paragraph_hits[0].selection.fragments[0].page_bytes.start;
        let formula_after = page_text.text()[line_start..]
            .find("。")
            .map(|offset| line_start + offset)
            .unwrap();
        let formula_start = line_start + "第一段就长".len();
        let formula_clusters: Vec<std::ops::Range<usize>> = page_text
            .clusters()
            .iter()
            .filter(|cluster| {
                cluster.page_bytes.start >= formula_start
                    && cluster.page_bytes.start < formula_after
                    && page_text
                        .text()
                        .get(cluster.page_bytes.clone())
                        .is_some_and(|text| text != " ")
            })
            .map(|cluster| cluster.page_bytes.clone())
            .collect();
        let glyphs: Vec<&str> = formula_clusters
            .iter()
            .map(|range| page_text.text().get(range.clone()).unwrap())
            .collect();
        assert_eq!(glyphs, vec!["𝑟", "−", "ℎ"]);
        let assert_partial_rejected = |partial: &Selection| {
            assert!(matches!(
                capture_selection(
                    &prepared.layout,
                    prepared.page_texts(),
                    prepared.revision,
                    &bridge_identity,
                    partial
                ),
                Err(LocationError::Unverified)
                    | Err(LocationError::UnsupportedSelection)
                    | Err(LocationError::ExpandedSelection)
            ));
        };
        let first_glyph = page_text
            .fragments(formula_clusters[0].clone(), QueryLimits::default())
            .unwrap();
        assert_partial_rejected(&first_glyph);
        let middle_only = page_text
            .fragments(
                formula_clusters[1].start..formula_clusters[1].end,
                QueryLimits::default(),
            )
            .unwrap();
        assert_partial_rejected(&middle_only);
        let single_atom = page_text
            .clusters()
            .iter()
            .find(|cluster| {
                cluster.page_bytes.start < line_start
                    && page_text.text().get(cluster.page_bytes.clone()) == Some("𝑟")
            })
            .expect("single-glyph math atom");
        let single_selection = page_text
            .fragments(single_atom.page_bytes.clone(), QueryLimits::default())
            .unwrap();
        assert_eq!(single_selection.copy, "𝑟");
        let captured = capture_selection(
            &prepared.layout,
            prepared.page_texts(),
            prepared.revision,
            &bridge_identity,
            &single_selection,
        )
        .unwrap();
        assert_eq!(captured.location.bookmark.node_id.as_str(), "p-triangle");
        assert_eq!(captured.location.bookmark.quote, "r");
        let resolved = resolve(
            &prepared.layout,
            prepared.page_texts(),
            prepared.revision,
            &bridge_identity,
            &captured.location,
        )
        .unwrap();
        assert_eq!(resolved.quote, "r");
        assert!(!resolved.fragments.is_empty());
    }
}
