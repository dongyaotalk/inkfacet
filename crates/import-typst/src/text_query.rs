//! Bounded queries over the importer’s physical text evidence.
use crate::{
    Document, PageText,
    text_index::{Connection, Order, ScopeEvidence, SelectionQuad, TextRect},
};
use std::{ops::Range, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

impl Document {
    /// Bind a host-supplied (resource, logical revision) to this layout.
    /// Rebinding also invalidates outstanding cursors and endpoints.
    pub fn with_revision(mut self, revision: (u64, u64)) -> Self {
        self.layout = Default::default();
        self.revision = Some(revision);
        self
    }
}

type Pt = (f32, f32);
type Result<T> = std::result::Result<T, QueryError>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryError {
    InvalidRange,
    InvalidGeometry,
    Stale,
    Ambiguous,
    Missing,
    Unavailable,
    Limit,
    Cancelled,
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidRange => "invalid text range",
            Self::InvalidGeometry => "invalid page geometry",
            Self::Stale => "different revision, layout or query",
            Self::Ambiguous => "multiple candidate locations",
            Self::Missing => "label absent from supplied pages",
            Self::Unavailable => "insufficient text or geometry evidence",
            Self::Limit => "query budget exhausted",
            Self::Cancelled => "search cancelled",
        })
    }
}
impl std::error::Error for QueryError {}

/// Per operation. Scan budgets charge whole pages, including on resume.
/// Result bytes count copied UTF-8 and returned match and fragment records.
#[derive(Debug, Clone, Copy)]
pub struct QueryLimits {
    pub query_bytes: usize,
    pub pages: usize,
    pub scan_bytes: usize,
    pub hits: usize,
    pub fragments: usize,
    pub result_bytes: usize,
}
impl Default for QueryLimits {
    fn default() -> Self {
        Self {
            query_bytes: 4096,
            pages: 64,
            scan_bytes: 16 << 20,
            hits: 512,
            fragments: 4096,
            result_bytes: 1 << 20,
        }
    }
}
fn spend(remaining: &mut usize, n: usize) -> Result<()> {
    *remaining = remaining.checked_sub(n).ok_or(QueryError::Limit)?;
    Ok(())
}
impl QueryLimits {
    fn scan(&mut self, p: &PageText) -> Result<()> {
        spend(&mut self.pages, 1)?;
        spend(&mut self.scan_bytes, p.text().len())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    Exact,
    ExpandedToCluster,
}

#[derive(Debug)]
pub struct PageFragment {
    pub physical: usize,
    pub page_bytes: Range<usize>,
    pub clusters: Range<usize>,
    pub quad: SelectionQuad,
    layout: Arc<()>,
}
impl PageFragment {
    pub fn belongs_to(&self, page: &PageText) -> bool {
        self.physical == page.physical() && Arc::ptr_eq(&self.layout, &page.layout)
    }
}
#[derive(Debug)]
pub struct Hit {
    physical: usize,
    cluster: usize,
    layout: Arc<()>,
}
impl Hit {
    pub fn cluster(&self) -> usize {
        self.cluster
    }
}
#[derive(Debug)]
pub struct Selection {
    pub copy: String,
    pub fragments: Vec<PageFragment>,
    pub precision: Precision,
}
impl Default for Selection {
    fn default() -> Self {
        Self {
            copy: String::new(),
            fragments: Vec::new(),
            precision: Precision::Exact,
        }
    }
}

fn delta(a: Pt, b: Pt) -> (f64, f64) {
    (
        f64::from(a.0) - f64::from(b.0),
        f64::from(a.1) - f64::from(b.1),
    )
}
fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}
fn valid(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

impl SelectionQuad {
    fn contains(self, p: Pt) -> bool {
        let x = delta(self.top_right, self.top_left);
        let y = delta(self.bottom_left, self.top_left);
        let v = delta(p, self.top_left);
        let det = cross(x, y);
        (0.0..1.0).contains(&(cross(v, y) / det)) && (0.0..1.0).contains(&(cross(x, v) / det))
    }
    // Axis-aligned broad phase, then the two remaining separating axes.
    fn intersects(self, r: TextRect) -> bool {
        let b = self.bounds();
        if b.min.0 >= r.max.0 || b.max.0 <= r.min.0 || b.min.1 >= r.max.1 || b.max.1 <= r.min.1 {
            return false;
        }
        let corners = [r.min, (r.min.0, r.max.1), r.max, (r.max.0, r.min.1)];
        [
            (self.top_right, self.bottom_left),
            (self.bottom_left, self.top_right),
        ]
        .into_iter()
        .all(|(side, opposite)| {
            let edge = delta(side, self.top_left);
            let d = cross(edge, delta(opposite, self.top_left));
            let values = corners.map(|p| cross(edge, delta(p, self.top_left)) / d);
            d != 0. && values.iter().any(|&v| v > 0.) && values.iter().any(|&v| v < 1.)
        })
    }
    fn touches(self, next: Self) -> bool {
        let a = delta(self.top_right, self.top_left);
        let b = delta(next.top_right, next.top_left);
        self.top_right == next.top_left
            && self.bottom_right == next.bottom_left
            && a.0 * b.0 + a.1 * b.1 > 0.
            && cross(a, b).abs() < 1e-5 * a.0.hypot(a.1) * b.0.hypot(b.1)
    }
}

impl PageText {
    fn run_range(&self, i: usize) -> Range<usize> {
        let g = self.clusters()[i].glyphs.clone();
        self.glyphs()[g.start].run..self.glyphs()[g.end - 1].run + 1
    }
    fn band(&self, i: usize) -> Result<SelectionQuad> {
        let c = &self.clusters()[i];
        let q = c.selection.ok_or(QueryError::Unavailable)?;
        if !c.mapped
            || cross(
                delta(q.top_right, q.top_left),
                delta(q.bottom_left, q.top_left),
            ) == 0.
            || self.runs()[self.run_range(i)]
                .iter()
                .any(|r| r.clipped || r.detached || r.order != Order::Forward)
        {
            return Err(QueryError::Unavailable);
        }
        Ok(q)
    }
    fn overlaps(&self, i: usize, test: impl Fn(SelectionQuad) -> bool) -> Result<bool> {
        let c = &self.clusters()[i];
        if let Some(q) = c.selection {
            if !test(q) {
                return Ok(false);
            }
        } else if !self.glyphs()[c.glyphs.clone()]
            .iter()
            .any(|g| test(g.selection))
        {
            return Ok(false);
        }
        self.band(i)?;
        Ok(true)
    }
    /// No snapping. Local top/left included, bottom/right excluded.
    pub fn hit_test(&self, pt: Pt) -> Result<Option<Hit>> {
        if !valid(pt) {
            return Err(QueryError::InvalidGeometry);
        }
        let mut hit = None;
        for i in 0..self.clusters().len() {
            if self.overlaps(i, |q| q.contains(pt))? {
                if hit.is_some() {
                    return Err(QueryError::Ambiguous);
                }
                hit = Some(Hit {
                    physical: self.physical(),
                    cluster: i,
                    layout: self.layout.clone(),
                });
            }
        }
        Ok(hit)
    }
    pub fn select_rect(&self, r: TextRect, mut limits: QueryLimits) -> Result<Selection> {
        if !valid(r.min) || !valid(r.max) || r.min.0 >= r.max.0 || r.min.1 >= r.max.1 {
            return Err(QueryError::InvalidGeometry);
        }
        limits.scan(self)?;
        let mut out = Selection::default();
        for i in 0..self.clusters().len() {
            if self.overlaps(i, |q| q.intersects(r))? {
                out.append(self, i, &mut limits)?;
            }
        }
        Ok(out)
    }
    pub fn select_between(&self, a: &Hit, b: &Hit, mut limits: QueryLimits) -> Result<Selection> {
        if [a, b]
            .iter()
            .any(|h| h.physical != self.physical() || !Arc::ptr_eq(&h.layout, &self.layout))
        {
            return Err(QueryError::Stale);
        }
        limits.scan(self)?;
        let start = a.cluster.min(b.cluster);
        let end = a.cluster.max(b.cluster);
        self.selection(
            self.clusters()[start].page_bytes.start..self.clusters()[end].page_bytes.end,
            &mut limits,
        )
    }
    /// Use page offsets, including synthetic separators, with real text at both ends.
    pub fn fragments(&self, range: Range<usize>, mut limits: QueryLimits) -> Result<Selection> {
        limits.scan(self)?;
        self.selection(range, &mut limits)
    }
    fn covering(&self, r: &Range<usize>) -> Result<Range<usize>> {
        if r.is_empty() || self.text().get(r.clone()).is_none() {
            return Err(QueryError::InvalidRange);
        }
        let cs = self.clusters();
        let start = cs.partition_point(|c| c.page_bytes.end <= r.start);
        let end = cs.partition_point(|c| c.page_bytes.start < r.end);
        if start >= end
            || cs[start].page_bytes.start > r.start
            || cs[end - 1].page_bytes.end < r.end
        {
            return Err(QueryError::Unavailable);
        }
        for (i, at) in [(start, r.start), (end - 1, r.end)] {
            let span = cs[i].page_bytes.clone();
            if at != span.end
                && !self.text()[span.clone()]
                    .grapheme_indices(true)
                    .any(|(k, _)| span.start + k == at)
            {
                return Err(QueryError::InvalidRange);
            }
        }
        Ok(start..end)
    }
    fn selection(&self, range: Range<usize>, limits: &mut QueryLimits) -> Result<Selection> {
        let mut out = Selection::default();
        let ids = self.covering(&range)?;
        for i in ids.clone() {
            out.append(self, i, limits)?;
        }
        if self.clusters()[ids.start].page_bytes.start != range.start
            || self.clusters()[ids.end - 1].page_bytes.end != range.end
        {
            out.precision = Precision::ExpandedToCluster;
        }
        Ok(out)
    }
}

fn push_band(
    out: &mut Vec<PageFragment>,
    page: &PageText,
    i: usize,
    limits: &mut QueryLimits,
) -> Result<()> {
    let quad = page.band(i)?;
    let bytes = page.clusters()[i].page_bytes.clone();
    if let Some(prev) = out.last_mut()
        && prev.belongs_to(page)
        && prev.clusters.end == i
        && prev.page_bytes.end == bytes.start
        && prev.quad.touches(quad)
    {
        prev.quad.top_right = quad.top_right;
        prev.quad.bottom_right = quad.bottom_right;
        prev.page_bytes.end = bytes.end;
        prev.clusters.end += 1;
        return Ok(());
    }
    spend(&mut limits.fragments, 1)?;
    spend(&mut limits.result_bytes, size_of::<PageFragment>())?;
    out.push(PageFragment {
        physical: page.physical(),
        page_bytes: bytes,
        clusters: i..i + 1,
        quad,
        layout: page.layout.clone(),
    });
    Ok(())
}

impl Selection {
    fn append(&mut self, page: &PageText, i: usize, limits: &mut QueryLimits) -> Result<()> {
        let c = &page.clusters()[i];
        if let Some(last) = self.fragments.last() {
            let a = page.run_range(last.clusters.end - 1).end - 1;
            let b = page.run_range(i).start;
            let mut newline = false;
            for run in &page.runs()[a..b] {
                match run.next {
                    Connection::Adjacent => {}
                    Connection::Line if run.soft_wrap => {}
                    Connection::Line | Connection::Block => newline = true,
                    _ => return Err(QueryError::Unavailable),
                }
            }
            if last.clusters.end == i {
                let gap = &page.text()[last.page_bytes.end..c.page_bytes.start];
                if !(gap.is_empty() || gap == "\n" && a != b) {
                    return Err(QueryError::Unavailable);
                }
            }
            if newline {
                spend(&mut limits.result_bytes, 1)?;
                self.copy.push('\n');
            }
        }
        let s = &page.text()[c.page_bytes.clone()];
        spend(&mut limits.result_bytes, s.len())?;
        push_band(&mut self.fragments, page, i, limits)?;
        self.copy.push_str(s);
        Ok(())
    }
}

#[derive(Debug)]
pub struct SearchMatch {
    /// Page byte envelope, before expansion. May include a synthetic LF.
    pub matched: Range<usize>,
    pub selection: Selection,
}

#[derive(Debug)]
pub struct SearchCursor<'q> {
    layout: Arc<()>,
    query: &'q str,
    physical: usize,
    offset: usize,
    single: bool,
}
#[derive(Debug, Default)]
pub struct SearchResult<'q> {
    pub hits: Vec<SearchMatch>,
    pub coverage_gap: bool,
    /// Some means truncated. Raise limits if even the first page or match did not fit.
    pub resume: Option<SearchCursor<'q>>,
}

struct Scan<'q> {
    cursor: SearchCursor<'q>,
    limits: QueryLimits,
    result: SearchResult<'q>,
}

impl<'q> Scan<'q> {
    fn new(
        layout: &Arc<()>,
        single: Option<usize>,
        query: &'q str,
        limits: QueryLimits,
        after: Option<&SearchCursor<'_>>,
    ) -> Result<Self> {
        if query.len() > limits.query_bytes {
            return Err(QueryError::Limit);
        }
        let mut cursor = SearchCursor {
            layout: layout.clone(),
            query,
            physical: single.unwrap_or(1),
            offset: 0,
            single: single.is_some(),
        };
        if let Some(prev) = after {
            if !Arc::ptr_eq(layout, &prev.layout)
                || prev.query != query
                || prev.single != cursor.single
                || single.is_some_and(|p| p != prev.physical)
            {
                return Err(QueryError::Stale);
            }
            cursor.physical = prev.physical;
            cursor.offset = prev.offset;
        }
        Ok(Self {
            cursor,
            limits,
            result: SearchResult::default(),
        })
    }
    fn truncated(mut self) -> SearchResult<'q> {
        self.result.resume = Some(self.cursor);
        self.result
    }

    fn page(&mut self, p: &PageText, cancel: &mut impl FnMut() -> bool) -> Result<()> {
        self.limits.scan(p)?;
        let coverage = p.coverage();
        self.result.coverage_gap |= coverage.uncertain_order
            || coverage.clipped
            || coverage.incomplete_mapping
            || coverage.possible_hyphen;
        let mut text = String::new();
        let mut wraps = Vec::new();
        let mut base = 0;
        for (i, run) in p.runs().iter().enumerate() {
            if i % 128 == 0 && cancel() {
                return Err(QueryError::Cancelled);
            }
            let bytes = run.page_bytes.clone();
            if text.is_empty() {
                base = bytes.start;
            }
            text.push_str(&p.text()[bytes.clone()]);
            if run.soft_wrap {
                wraps.push(text.len());
                continue;
            }
            if run.next == Connection::Adjacent
                && (run.flow.is_some() || p.runs()[i + 1].paint_order == run.paint_order + 1)
            {
                continue;
            }
            if run.next == Connection::Line || run.next == Connection::Adjacent {
                self.result.coverage_gap = true;
            }
            // Search each proven chain independently. Only verified soft wraps
            // omit the synthetic LF. Translate both ends with opposite affinity.
            if bytes.end > self.cursor.offset {
                for (at, _) in text.match_indices(self.cursor.query) {
                    let end = at + self.cursor.query.len();
                    let range = base + at + wraps.partition_point(|&k| k <= at)
                        ..base + end + wraps.partition_point(|&k| k < end);
                    if range.start < self.cursor.offset {
                        continue;
                    }
                    if cancel() {
                        return Err(QueryError::Cancelled);
                    }
                    self.cursor.offset = range.start;
                    let mut budget = self.limits;
                    spend(&mut budget.hits, 1)?;
                    spend(&mut budget.result_bytes, size_of::<SearchMatch>())?;
                    match p.selection(range.clone(), &mut budget) {
                        Ok(selection) => {
                            self.result.hits.push(SearchMatch {
                                matched: range,
                                selection,
                            });
                            self.limits = budget;
                        }
                        Err(QueryError::InvalidRange) => {} // inside a grapheme
                        Err(QueryError::Unavailable) => self.result.coverage_gap = true,
                        Err(e) => return Err(e),
                    }
                }
            }
            text.clear();
            wraps.clear();
        }
        self.cursor.offset = 0;
        self.cursor.physical += 1;
        Ok(())
    }
}

impl PageText {
    /// Literal, case-sensitive, non-overlapping. Spaces are significant.
    pub fn search<'q>(&self, query: &'q str, limits: QueryLimits) -> Result<SearchResult<'q>> {
        self.search_from(query, limits, None)
    }
    pub fn search_from<'q>(
        &self,
        query: &'q str,
        limits: QueryLimits,
        after: Option<&SearchCursor<'_>>,
    ) -> Result<SearchResult<'q>> {
        let mut scan = Scan::new(&self.layout, Some(self.physical()), query, limits, after)?;
        if !query.is_empty() {
            match scan.page(self, &mut || false) {
                Err(QueryError::Limit) => return Ok(scan.truncated()),
                other => other?,
            }
        }
        Ok(scan.result)
    }
}
impl Document {
    /// Index at most one page at a time. Matches never straddle physical pages.
    /// A cancelled batch returns no partial results. Retry its input cursor.
    pub fn search<'q>(
        &self,
        query: &'q str,
        limits: QueryLimits,
        after: Option<&SearchCursor<'_>>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<SearchResult<'q>> {
        let mut scan = Scan::new(
            self.layout.get_or_init(|| Arc::new(())),
            None,
            query,
            limits,
            after,
        )?;
        while !query.is_empty() && scan.cursor.physical <= self.pages() {
            if cancelled() {
                return Err(QueryError::Cancelled);
            }
            if scan.limits.pages == 0 {
                return Ok(scan.truncated());
            }
            let mut index = crate::TextLimits::default();
            index.text_bytes = index.text_bytes.min(scan.limits.scan_bytes);
            let page = match self.page_text_with_limits(scan.cursor.physical, index) {
                Ok(p) => p,
                Err(crate::TextIndexError::Limit {
                    kind: "text bytes", ..
                }) if index.text_bytes == scan.limits.scan_bytes => return Ok(scan.truncated()),
                Err(crate::TextIndexError::Limit { .. }) => return Err(QueryError::Limit),
                Err(_) => return Err(QueryError::Unavailable),
            };
            match scan.page(&page, &mut cancelled) {
                Err(QueryError::Limit) => return Ok(scan.truncated()),
                other => other?,
            }
        }
        Ok(scan.result)
    }
}

/// Pure values from the host. Plain parts include link display strings.
#[derive(Clone, Debug)]
pub enum Part {
    Plain(Range<usize>),
    Atomic(Range<usize>),
}

pub struct Passage<'a> {
    pub revision: (u64, u64),
    pub label: &'a str,
    pub text: &'a str,
    pub parts: &'a [Part],
}

#[derive(Debug)]
pub struct Projection {
    pub fragments: Vec<PageFragment>,
    pub precision: Precision,
}

type Boundary = (usize, usize, usize); // page slice index, label index, run boundary

fn scope(pages: &[PageText], label: &str) -> Result<(Boundary, Boundary)> {
    let (mut start, mut end) = (None, None);
    for (i, page) in pages.iter().enumerate() {
        for (j, s) in page
            .scopes()
            .iter()
            .enumerate()
            .filter(|(_, s)| s.label == label)
        {
            if s.evidence == ScopeEvidence::Unverified {
                return Err(QueryError::Unavailable);
            }
            if let Some(a) = s.start_run
                && start.replace((i, j, a)).is_some()
            {
                return Err(QueryError::Ambiguous);
            }
            if let Some(b) = s.end_run
                && end.replace((i, j, b)).is_some()
            {
                return Err(QueryError::Ambiguous);
            }
        }
    }
    let (Some(a), Some(b)) = (start, end) else {
        return Err(if start.is_none() && end.is_none() {
            QueryError::Missing
        } else {
            QueryError::Unavailable
        });
    };
    if a.0 > b.0
        || !pages[a.0]
            .same_location(a.1, &pages[b.0], b.1)
            .map_err(|_| QueryError::Stale)?
    {
        return Err(QueryError::Unavailable);
    }
    Ok((a, b))
}

impl Passage<'_> {
    fn validate(&self, range: &Range<usize>) -> Result<()> {
        if range.is_empty() || self.text.get(range.clone()).is_none() {
            return Err(QueryError::InvalidRange);
        }
        let mut end = 0;
        for part in self.parts {
            let (Part::Plain(r) | Part::Atomic(r)) = part;
            if r.start != end || r.is_empty() || self.text.get(r.clone()).is_none() {
                return Err(QueryError::InvalidRange);
            }
            end = r.end;
        }
        if end != self.text.len()
            || [range.start, range.end]
                .iter()
                .any(|&i| i != end && !self.text.grapheme_indices(true).any(|(k, _)| k == i))
        {
            return Err(QueryError::InvalidRange);
        }
        Ok(())
    }

    /// Verify the complete labeled passage before returning any geometry.
    /// A matching pair of locations alone never licenses a partial text match.
    pub fn project(
        &self,
        pages: &[PageText],
        range: Range<usize>,
        mut limits: QueryLimits,
    ) -> Result<Projection> {
        spend(&mut limits.query_bytes, self.label.len())?;
        spend(&mut limits.scan_bytes, self.text.len())?;
        self.validate(&range)?;
        for (i, page) in pages.iter().enumerate() {
            limits.scan(page)?;
            if page.revision != Some(self.revision)
                || i > 0 && pages[i - 1].validate_next(page).is_err()
            {
                return Err(QueryError::Stale);
            }
        }
        let (a, b) = scope(pages, self.label)?;
        let mut out = Projection {
            fragments: Vec::new(),
            precision: Precision::Exact,
        };
        let mut atoms = self
            .parts
            .iter()
            .filter_map(|s| match s {
                Part::Atomic(r) => Some(r),
                _ => None,
            })
            .peekable();
        let mut offset = 0;
        for (index, p) in pages.iter().enumerate().take(b.0 + 1).skip(a.0) {
            let mut i = if index == a.0 { a.2 } else { 0 };
            let end = if index == b.0 { b.2 } else { p.runs().len() };
            let mut equations = p
                .equations
                .iter()
                .filter(move |eq| eq.runs.start >= i && eq.runs.start < end)
                .peekable();
            while i < end {
                let r = &p.runs()[i];
                if let Some(eq) = equations.peek()
                    && eq.runs.start <= i
                {
                    let atom = atoms.next().ok_or(QueryError::Unavailable)?;
                    if eq.runs.start != i
                        || eq.runs.is_empty()
                        || eq.runs.end > end
                        || atom.start != offset
                        || self.text[atom.clone()] != eq.alt
                    {
                        return Err(QueryError::Unavailable);
                    }
                    if atom.start < range.end && atom.end > range.start {
                        if atom.start < range.start || atom.end > range.end {
                            return Err(QueryError::Unavailable);
                        }
                        for run in &p.runs()[eq.runs.clone()] {
                            out.include(p, run.page_bytes.clone(), &mut limits)?;
                        }
                    }
                    i = eq.runs.end;
                    offset = atom.end;
                    equations.next();
                    continue;
                }
                // Adjacent styles can share one grapheme. Verify the entire
                // contiguous slice before choosing the display clusters.
                let mut stop = i + 1;
                while stop < end && p.runs()[stop - 1].next == Connection::Adjacent {
                    stop += 1;
                }
                let s = &p.text()[r.page_bytes.start..p.runs()[stop - 1].page_bytes.end];
                let next = offset.checked_add(s.len()).ok_or(QueryError::Limit)?;
                if p.runs()[i..stop].iter().any(|r| {
                    r.complex_layout || r.clipped || r.detached || r.order != Order::Forward
                }) || atoms.peek().is_some_and(|atom| atom.start < next)
                    || self.text.get(offset..next) != Some(s)
                {
                    return Err(QueryError::Unavailable);
                }
                let lo = range.start.max(offset);
                let hi = range.end.min(next);
                if lo < hi {
                    let at = |n| r.page_bytes.start + (n - offset);
                    out.include(p, at(lo)..at(hi), &mut limits)?;
                }
                offset = next;
                i = stop;
            }
            if equations.next().is_some() {
                return Err(QueryError::Unavailable);
            }
        }
        if offset != self.text.len() || atoms.next().is_some() || out.fragments.is_empty() {
            return Err(QueryError::Unavailable);
        }
        Ok(out)
    }
}

impl Projection {
    fn include(
        &mut self,
        p: &PageText,
        bytes: Range<usize>,
        limits: &mut QueryLimits,
    ) -> Result<()> {
        let ids = p.covering(&bytes)?;
        if p.clusters()[ids.start].page_bytes.start != bytes.start
            || p.clusters()[ids.end - 1].page_bytes.end != bytes.end
        {
            self.precision = Precision::ExpandedToCluster;
        }
        for j in ids.clone() {
            if j > ids.start
                && p.clusters()[j - 1].page_bytes.end != p.clusters()[j].page_bytes.start
            {
                return Err(QueryError::Unavailable);
            }
            push_band(&mut self.fragments, p, j, limits)?;
        }
        Ok(())
    }
}
