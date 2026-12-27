//! Optional, owned facts about shaped text on one physical page.
//! All coordinates are points from the top left. All byte ranges are half-open.
//! Frame order is observable even when semantic reading order is unknown.

use crate::{Document, Error, geometry::point};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, Size},
};
use std::{fmt, ops::Range, sync::Arc};
use typst::{
    introspection::{Location, Tag},
    layout::{Frame, FrameItem, Point, Transform},
    text::TextItem,
};
use unicode_segmentation::UnicodeSegmentation;

type Pt = (f32, f32);
type Result<T> = std::result::Result<T, TextIndexError>;

#[derive(Debug)]
pub enum TextIndexError {
    Page(Error),
    Limit {
        kind: &'static str,
        requested: usize,
        limit: usize,
    },
    Invalid(&'static str),
    Allocation,
    DifferentLayout,
    NonconsecutivePages,
}
impl fmt::Display for TextIndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(e) => e.fmt(f),
            Self::Limit {
                kind,
                requested,
                limit,
            } => write!(f, "text index {kind} needs {requested}, limit is {limit}"),
            Self::Invalid(s) => write!(f, "invalid text index input: {s}"),
            Self::Allocation => f.write_str("text index allocation failed"),
            Self::DifferentLayout => f.write_str("different layout snapshots"),
            Self::NonconsecutivePages => f.write_str("expected consecutive physical pages"),
        }
    }
}
impl std::error::Error for TextIndexError {}

/// Limits per physical page. Bytes include reserved capacity, not allocator overhead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLimits {
    pub depth: usize,
    pub items: usize,
    pub runs: usize,
    pub glyphs: usize,
    pub clusters: usize,
    pub tags: usize,
    pub text_bytes: usize,
    pub index_bytes: usize,
    pub scratch_bytes: usize,
}
impl Default for TextLimits {
    fn default() -> Self {
        Self {
            depth: 32,
            items: 100_000,
            runs: 50_000,
            glyphs: 500_000,
            clusters: 500_000,
            tags: 50_000,
            text_bytes: 8 << 20,
            index_bytes: 128 << 20,
            scratch_bytes: 8 << 20,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRect {
    pub min: Pt,
    pub max: Pt,
}
/// Names refer to local corners, even after rotation or reflection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionQuad {
    pub top_left: Pt,
    pub top_right: Pt,
    pub bottom_left: Pt,
    pub bottom_right: Pt,
}
impl SelectionQuad {
    pub fn bounds(self) -> TextRect {
        let mut r = TextRect {
            min: self.top_left,
            max: self.top_left,
        };
        for p in [self.top_right, self.bottom_left, self.bottom_right] {
            r = r.union(TextRect { min: p, max: p });
        }
        r
    }
}
impl TextRect {
    fn union(self, other: Self) -> Self {
        Self {
            min: (self.min.0.min(other.min.0), self.min.1.min(other.min.1)),
            max: (self.max.0.max(other.max.0), self.max.1.max(other.max.1)),
        }
    }
}

/// Connection to the following item. Line/column transitions are layout
/// evidence only. They do not identify source newlines or reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Adjacent,
    Line,
    Block,
    ColumnCandidate,
    Unknown,
    End,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Forward,
    Reverse,
    Unknown,
}

#[derive(Debug)]
pub struct TextRun {
    pub item_bytes: Range<usize>,
    pub page_bytes: Range<usize>,
    /// A grapheme split across style runs belongs to both cluster slices.
    pub clusters: Range<usize>,
    pub glyphs: Range<usize>,
    /// Zero-based item ordinal, counting non-text items too.
    pub paint_order: usize,
    pub baseline_start: Pt,
    pub baseline_end: Pt,
    /// Transformed local +X axis. Glyph byte order is independent of this vector.
    pub direction: Pt,
    pub order: Order,
    /// Page-local block or paragraph start ordinal when observed.
    pub flow: Option<usize>,
    pub next: Connection,
    /// A line transition with contiguous offsets inside one source span.
    pub soft_wrap: bool,
    pub clipped: bool,
    pub detached: bool,
    pub complex_layout: bool,
    pub possible_hyphen: bool,
}

/// In item byte order. Use ordinal to recover the original draw order.
#[derive(Debug)]
pub struct TextGlyph {
    pub run: usize,
    pub ordinal: usize,
    pub id: u16,
    pub item_bytes: Range<usize>,
    pub baseline: Pt,
    pub advance_end: Pt,
    pub selection: SelectionQuad,
    pub ink: Option<TextRect>,
}

#[derive(Debug)]
pub struct TextCluster {
    pub page_bytes: Range<usize>,
    /// Into PageText::glyphs, retaining each original item and glyph index.
    pub glyphs: Range<usize>,
    pub baseline_start: Pt,
    pub baseline_end: Pt,
    /// No spanning quad for disjoint pieces. Individual glyph bands remain available.
    pub selection: Option<SelectionQuad>,
    pub ink: Option<TextRect>,
    /// Complete byte-to-glyph coverage, independent of visibility or reading order.
    pub mapped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeEvidence {
    Paired,
    MissingStart,
    MissingEnd,
    Unverified,
}
#[derive(Debug)]
pub struct LabelFragment {
    pub label: String,
    pub evidence: ScopeEvidence,
    /// Observed boundaries in the run array. A lone boundary proves no range.
    pub start_run: Option<usize>,
    pub end_run: Option<usize>,
    pub page_bytes: Option<Range<usize>>,
    location: u128,
}
#[derive(Default, Debug, Clone, Copy)]
pub struct Coverage {
    pub uncertain_order: bool,
    pub incomplete_mapping: bool,
    pub incomplete_tags: bool,
    pub possible_hyphen: bool,
    pub clipped: bool,
    pub transformed: bool,
    pub detached: bool,
}

#[derive(Debug)]
pub(crate) struct Equation {
    pub runs: Range<usize>,
    pub alt: String,
}

#[derive(Debug)]
pub struct PageText {
    pub(crate) layout: Arc<()>,
    pub(crate) revision: Option<(u64, u64)>,
    pub(crate) equations: Vec<Equation>,
    physical: usize,
    size: Pt,
    text: String,
    runs: Vec<TextRun>,
    glyphs: Vec<TextGlyph>,
    clusters: Vec<TextCluster>,
    scopes: Vec<LabelFragment>,
    coverage: Coverage,
    usage: TextLimits,
}
impl PageText {
    pub fn physical(&self) -> usize {
        self.physical
    }
    pub fn size_pt(&self) -> Pt {
        self.size
    }
    /// Shaped item text, with an LF separator at non-adjacent boundaries.
    /// Never use these offsets as input-source byte offsets.
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn runs(&self) -> &[TextRun] {
        &self.runs
    }
    pub fn glyphs(&self) -> &[TextGlyph] {
        &self.glyphs
    }
    pub fn clusters(&self) -> &[TextCluster] {
        &self.clusters
    }
    pub fn scopes(&self) -> &[LabelFragment] {
        &self.scopes
    }
    pub fn coverage(&self) -> Coverage {
        self.coverage
    }
    pub fn usage(&self) -> TextLimits {
        self.usage
    }
    pub fn accounted_bytes(&self) -> usize {
        self.usage.index_bytes
    }
    /// Validate identity and order without implying continuous label coverage.
    pub fn validate_next(&self, next: &Self) -> Result<()> {
        if !Arc::ptr_eq(&self.layout, &next.layout) {
            return Err(TextIndexError::DifferentLayout);
        }
        if self.physical.checked_add(1) != Some(next.physical) {
            return Err(TextIndexError::NonconsecutivePages);
        }
        Ok(())
    }
    /// Compare observed locations only within this layout. Never fills a gap.
    pub fn same_location(&self, index: usize, other: &Self, other_index: usize) -> Result<bool> {
        if !Arc::ptr_eq(&self.layout, &other.layout) {
            return Err(TextIndexError::DifferentLayout);
        }
        let (Some(a), Some(b)) = (self.scopes.get(index), other.scopes.get(other_index)) else {
            return Err(TextIndexError::Invalid("scope index"));
        };
        Ok(a.location == b.location)
    }
}

fn check(kind: &'static str, n: usize, limit: usize) -> Result<usize> {
    if n > limit {
        Err(TextIndexError::Limit {
            kind,
            requested: n,
            limit,
        })
    } else {
        Ok(n)
    }
}
fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .ok_or(TextIndexError::Invalid("size overflow"))
}
fn charge(used: &mut usize, n: usize, limit: usize, kind: &'static str) -> Result<()> {
    *used = check(kind, add(*used, n)?, limit)?;
    Ok(())
}

// Count the whole new buffer on every growth, even when realloc can reuse it.
// Sorting is in-place. The only variable-sized temporary is the open-tag stack.
fn reserve<T>(
    v: &mut Vec<T>,
    extra: usize,
    used: &mut usize,
    limit: usize,
    kind: &'static str,
) -> Result<()> {
    let needed = add(v.len(), extra)?;
    if needed > v.capacity() {
        let cap = needed.max(add(v.capacity(), v.capacity())?);
        let bytes = cap
            .checked_mul(size_of::<T>())
            .ok_or(TextIndexError::Invalid("capacity overflow"))?;
        charge(used, bytes, limit, kind)?;
        v.try_reserve_exact(cap - v.len())
            .map_err(|_| TextIndexError::Allocation)?;
    }
    Ok(())
}

impl Document {
    pub fn page_text(&self, physical: usize) -> Result<PageText> {
        self.page_text_with_limits(physical, TextLimits::default())
    }
    pub fn page_text_with_limits(&self, physical: usize, limits: TextLimits) -> Result<PageText> {
        let page = self.page(physical).map_err(TextIndexError::Page)?;
        self.index_frame(physical, &page.frame, limits)
    }

    fn index_frame(&self, physical: usize, frame: &Frame, limits: TextLimits) -> Result<PageText> {
        let size = crate::geometry::size(frame.size());
        finite(size)?;
        if size.0 <= 0.0 || size.1 <= 0.0 {
            return Err(TextIndexError::Invalid("page size"));
        }
        let usage = TextLimits {
            depth: 0,
            items: 0,
            runs: 0,
            glyphs: 0,
            clusters: 0,
            tags: 0,
            text_bytes: 0,
            index_bytes: check("index bytes", size_of::<PageText>(), limits.index_bytes)?,
            scratch_bytes: 0,
        };
        let mut index = Index {
            doc: self,
            limits,
            open: Vec::new(),
            span_end: None,
            context: Context::default(),
            discontinuity: 0,
            page: PageText {
                physical,
                size,
                equations: Vec::new(),
                revision: self.revision,
                layout: self.layout.get_or_init(|| Arc::new(())).clone(),
                text: String::new(),
                runs: Vec::new(),
                glyphs: Vec::new(),
                clusters: Vec::new(),
                scopes: Vec::new(),
                coverage: Coverage::default(),
                usage,
            },
        };
        index.walk(frame, Transform::identity(), 0, false, false)?;
        if !index.open.is_empty() {
            index.page.coverage.incomplete_tags = true;
        }
        index.page.cluster(limits)?;
        Ok(index.page)
    }
}

#[derive(Default, Clone, Copy)]
struct Context {
    flow: Option<usize>,
    complex: bool,
}
struct Open {
    loc: Location,
    previous: Context,
    scope: Option<usize>,
    equation: Option<usize>,
    discontinuity: usize,
}
struct Index<'a> {
    doc: &'a Document,
    limits: TextLimits,
    page: PageText,
    open: Vec<Open>,
    span_end: Option<(typst::syntax::Span, usize)>,
    context: Context,
    discontinuity: usize,
}

impl Index<'_> {
    fn walk(
        &mut self,
        frame: &Frame,
        ts: Transform,
        depth: usize,
        clipped: bool,
        detached: bool,
    ) -> Result<()> {
        self.page.usage.depth = self.page.usage.depth.max(depth);
        for (pos, item) in frame.items() {
            charge(&mut self.page.usage.items, 1, self.limits.items, "items")?;
            match item {
                FrameItem::Group(group) => {
                    let next = check("depth", add(depth, 1)?, self.limits.depth.min(32))?;
                    validate_transform(group.transform)?;
                    let child = ts
                        .pre_concat(Transform::translate(pos.x, pos.y))
                        .pre_concat(group.transform);
                    validate_transform(child)?;
                    if group.parent.is_some() {
                        self.discontinuity = add(self.discontinuity, 1)?;
                    }
                    self.walk(
                        &group.frame,
                        child,
                        next,
                        clipped || group.clip.is_some(),
                        detached || group.parent.is_some(),
                    )?;
                }
                FrameItem::Text(t) => self.text(t, *pos, ts, clipped, detached)?,
                FrameItem::Tag(tag) => self.tag(tag, detached)?,
                FrameItem::Shape(..) | FrameItem::Link(..) | FrameItem::Image(..) => {}
            }
        }
        Ok(())
    }

    fn fragment(
        &mut self,
        loc: Location,
        start: Option<typst::foundations::Label>,
        detached: bool,
    ) -> Result<Option<usize>> {
        let intro = self.doc.inner.introspector();
        let Some(element) = intro.elements().get_by_loc(&loc) else {
            return Ok(None);
        };
        let Some(label) = element.label() else {
            return Ok(None);
        };
        let opening = start.is_some();
        let name = label.resolve();
        let p = &mut self.page;
        let at = p.runs.len();
        let unique = start.is_none_or(|expected| expected == label)
            && intro.elements().label_count(label) == 1
            && element.location() == Some(loc)
            && (!opening
                || intro
                    .position(loc)
                    .is_some_and(|pos| pos.page.get() == p.physical));
        let evidence = if !unique || detached || element.elem().name() == "footnote" {
            ScopeEvidence::Unverified
        } else if opening {
            ScopeEvidence::MissingEnd
        } else {
            ScopeEvidence::MissingStart
        };
        let id = p.scopes.len();
        reserve(
            &mut p.scopes,
            1,
            &mut p.usage.index_bytes,
            self.limits.index_bytes,
            "index bytes",
        )?;
        charge(
            &mut p.usage.index_bytes,
            name.len(),
            self.limits.index_bytes,
            "index bytes",
        )?;
        let mut owned = String::new();
        owned
            .try_reserve_exact(name.len())
            .map_err(|_| TextIndexError::Allocation)?;
        owned.push_str(name.as_str());
        p.scopes.push(LabelFragment {
            label: owned,
            evidence,
            start_run: opening.then_some(at),
            end_run: (!opening).then_some(at),
            page_bytes: None,
            location: loc.hash(),
        });
        Ok(Some(id))
    }

    fn tag(&mut self, tag: &Tag, detached: bool) -> Result<()> {
        charge(&mut self.page.usage.tags, 1, self.limits.tags, "tags")?;
        match tag {
            Tag::Start(elem, _) => {
                let Some(loc) = elem.location() else {
                    return Err(TextIndexError::Invalid("tag without location"));
                };
                let previous = self.context;
                let scope = if let Some(label) = elem.label() {
                    let scope = self.fragment(loc, Some(label), detached)?;
                    if scope.is_none() {
                        self.page.coverage.incomplete_tags = true;
                    }
                    scope
                } else {
                    None
                };
                let mut equation = None;
                if let Some(eq) = elem.to_packed::<typst::math::EquationElem>() {
                    let p = &mut self.page;
                    let name = eq
                        .alt
                        .as_option()
                        .as_ref()
                        .and_then(|v| v.as_deref())
                        .unwrap_or_default();
                    reserve(
                        &mut p.equations,
                        1,
                        &mut p.usage.index_bytes,
                        self.limits.index_bytes,
                        "index bytes",
                    )?;
                    charge(
                        &mut p.usage.index_bytes,
                        name.len(),
                        self.limits.index_bytes,
                        "index bytes",
                    )?;
                    let mut alt = String::new();
                    alt.try_reserve_exact(name.len())
                        .map_err(|_| TextIndexError::Allocation)?;
                    alt.push_str(name);
                    equation = Some(p.equations.len());
                    let start = p.runs.len();
                    p.equations.push(Equation {
                        runs: start..start,
                        alt,
                    });
                }
                match elem.elem().name() {
                    "par" | "block" | "heading" => {
                        self.context.flow = Some(self.page.usage.items - 1)
                    }
                    "equation" | "footnote" | "place" | "entry" | "artifact" => {
                        self.context.complex = true
                    }
                    _ => {}
                }
                reserve(
                    &mut self.open,
                    1,
                    &mut self.page.usage.scratch_bytes,
                    self.limits.scratch_bytes,
                    "scratch bytes",
                )?;
                self.open.push(Open {
                    loc,
                    previous,
                    equation,
                    scope,
                    discontinuity: self.discontinuity,
                });
            }
            Tag::End(loc, ..) => {
                if self.open.last().is_none_or(|t| t.loc != *loc) {
                    self.page.coverage.incomplete_tags = true;
                    self.discontinuity = add(self.discontinuity, 1)?;
                    let unmatched = self.fragment(*loc, None, detached)?;
                    if !self.open.is_empty() {
                        for id in self.open.iter().filter_map(|s| s.scope).chain(unmatched) {
                            self.page.scopes[id].evidence = ScopeEvidence::Unverified;
                        }
                    }
                    // Crossed tags cannot establish nesting or ownership.
                    self.open.clear();
                    self.context = Context::default();
                    return Ok(());
                }
                let top = self.open.pop().unwrap();
                self.context = top.previous;
                if let Some(i) = top.equation
                    && !detached
                    && top.discontinuity == self.discontinuity
                {
                    self.page.equations[i].runs.end = self.page.runs.len();
                }
                if let Some(id) = top.scope {
                    let p = &mut self.page;
                    let scope = &mut p.scopes[id];
                    let start = scope.start_run.unwrap();
                    scope.end_run = Some(p.runs.len());
                    if scope.evidence == ScopeEvidence::MissingEnd
                        && start < p.runs.len()
                        && top.discontinuity == self.discontinuity
                        && !detached
                    {
                        scope.evidence = ScopeEvidence::Paired;
                        scope.page_bytes = Some(p.runs[start].page_bytes.start..p.text.len());
                    } else {
                        scope.evidence = ScopeEvidence::Unverified;
                        p.coverage.incomplete_tags = true;
                    }
                }
            }
        }
        Ok(())
    }

    fn text(
        &mut self,
        t: &TextItem,
        pos: Point,
        ts: Transform,
        clipped: bool,
        detached: bool,
    ) -> Result<()> {
        let p = &mut self.page;
        let u = &mut p.usage;
        let l = self.limits;
        charge(&mut u.runs, 1, l.runs, "runs")?;
        charge(&mut u.glyphs, t.glyphs.len(), l.glyphs, "glyphs")?;
        charge(&mut u.text_bytes, t.text.len(), l.text_bytes, "text bytes")?;
        reserve(
            &mut p.runs,
            1,
            &mut u.index_bytes,
            l.index_bytes,
            "index bytes",
        )?;
        reserve(
            &mut p.glyphs,
            t.glyphs.len(),
            &mut u.index_bytes,
            l.index_bytes,
            "index bytes",
        )?;
        let start = p.glyphs.len();
        let mut pen = pos;
        let mut forward = true;
        let mut reverse = true;
        let size = t.size.to_pt() as f32;
        let font = t.font.font();
        let face = FontRef::from_index(font.data().as_slice(), font.index())
            .map_err(|_| TextIndexError::Invalid("font"))?;
        let metrics = face.glyph_metrics(Size::unscaled(), LocationRef::default());
        let factor = size / t.font.units_per_em() as f32;
        if !factor.is_finite() || factor <= 0.0 {
            return Err(TextIndexError::Invalid("font scale"));
        }
        let up = t.font.metrics().ascender.at(t.size);
        let down = t.font.metrics().descender.at(t.size);
        // Ranges are UTF-8 bytes inside this TextItem. Glyph spans address a
        // different source system and cannot justify a Markdown offset.
        let mut missing = t.text.is_empty() || t.glyphs.is_empty();
        let mut nonhorizontal = false;
        let static_fill = t.stroke.is_none() && !t.font.ttf().is_variable();
        for (ordinal, g) in t.glyphs.iter().enumerate() {
            let range = g.range();
            let chars = t
                .text
                .as_str()
                .get(range.clone())
                .ok_or(TextIndexError::Invalid("glyph byte range"))?;
            if ordinal > 0 {
                let last = t.glyphs[ordinal - 1].range().start;
                forward &= last <= range.start;
                reverse &= last >= range.start;
            }
            let offset = Point::new(g.x_offset.at(t.size), -g.y_offset.at(t.size));
            let advance = Point::new(g.x_advance.at(t.size), -g.y_advance.at(t.size));
            let origin = pen + offset;
            let next = pen + advance;
            nonhorizontal |= advance.y.to_pt() != 0.0 || advance.x.to_pt() < 0.0;
            let selection = SelectionQuad {
                top_left: map(ts, Point::new(pen.x, pen.y - up))?,
                top_right: map(ts, Point::new(next.x, next.y - up))?,
                bottom_left: map(ts, Point::new(pen.x, pen.y - down))?,
                bottom_right: map(ts, Point::new(next.x, next.y - down))?,
            };
            let ink = if g.id == 0 || !static_fill {
                missing = true;
                None
            } else {
                metrics
                    .bounds(GlyphId::new(g.id.into()))
                    .filter(|b| b.x_min < b.x_max && b.y_min < b.y_max)
                    .map(|bounds| outline_bounds(ts, origin, factor, bounds))
                    .transpose()?
            };
            missing |=
                range.is_empty() || (ink.is_none() && !chars.chars().all(char::is_whitespace));
            p.glyphs.push(TextGlyph {
                run: p.runs.len(),
                ordinal,
                id: g.id,
                item_bytes: range,
                baseline: map(ts, origin)?,
                advance_end: map(ts, origin + advance)?,
                selection,
                ink,
            });
            pen = next;
        }
        let glyphs = &mut p.glyphs[start..];
        let order = if missing || nonhorizontal {
            Order::Unknown
        } else if forward {
            Order::Forward
        } else if reverse {
            Order::Reverse
        } else {
            Order::Unknown
        };
        if !forward {
            glyphs.sort_unstable_by_key(|g| (g.item_bytes.start, g.ordinal));
        }
        let transformed =
            ts.kx.get() != 0.0 || ts.ky.get() != 0.0 || ts.sx.get() <= 0.0 || ts.sy.get() <= 0.0;
        let possible_hyphen = t.text.ends_with(['-', '\u{00ad}', '\u{2010}']);
        let mut run = TextRun {
            item_bytes: 0..t.text.len(),
            page_bytes: 0..0,
            clusters: 0..0,
            glyphs: start..p.glyphs.len(),
            paint_order: u.items - 1,
            baseline_start: map(ts, pos)?,
            baseline_end: map(ts, pen)?,
            direction: finite((ts.sx.get() as f32, ts.ky.get() as f32))?,
            order,
            flow: self.context.flow,
            next: Connection::End,
            soft_wrap: false,
            clipped,
            detached,
            complex_layout: self.context.complex || transformed || detached,
            possible_hyphen,
        };
        let mut separator = false;
        if let Some(last) = p.runs.last_mut() {
            let contiguous = t.glyphs.first().is_some_and(|g| {
                !g.span.0.is_detached()
                    && g.span.1 != u16::MAX
                    && self.span_end == Some((g.span.0, usize::from(g.span.1)))
            });
            last.next = connection(last, &run, contiguous);
            last.soft_wrap = last.next == Connection::Line && contiguous;
            separator = last.next != Connection::Adjacent;
            p.coverage.uncertain_order |=
                matches!(last.next, Connection::Unknown | Connection::ColumnCandidate);
        }
        self.span_end = t.glyphs.last().and_then(|g| {
            let end = usize::from(g.span.1).checked_add(g.range().len())?;
            (end < usize::from(u16::MAX)).then_some((g.span.0, end))
        });
        p.coverage.incomplete_mapping |= missing;
        p.coverage.clipped |= clipped;
        p.coverage.detached |= detached;
        p.coverage.transformed |= !ts.is_only_translate();
        p.coverage.possible_hyphen |= possible_hyphen;
        p.coverage.uncertain_order |=
            run.complex_layout || order != Order::Forward || run.flow.is_none();
        charge(
            &mut u.text_bytes,
            usize::from(separator),
            l.text_bytes,
            "text bytes",
        )?;
        if u.text_bytes > p.text.capacity() {
            let cap = u.text_bytes.max(add(p.text.capacity(), p.text.capacity())?);
            charge(&mut u.index_bytes, cap, l.index_bytes, "index bytes")?;
            p.text
                .try_reserve_exact(cap - p.text.len())
                .map_err(|_| TextIndexError::Allocation)?;
        }
        if separator {
            p.text.push('\n');
        }
        let offset = p.text.len();
        p.text.push_str(t.text.as_str());
        run.page_bytes = offset..p.text.len();
        p.runs.push(run);
        Ok(())
    }
}

// Font units have positive Y up. Map the four corners before taking the
// envelope, otherwise shear and rotation can lose ink.
fn outline_bounds(
    ts: Transform,
    origin: Point,
    factor: f32,
    b: skrifa::metrics::BoundingBox,
) -> Result<TextRect> {
    use typst::layout::Abs;
    let corner = |x: f32, y: f32| {
        let (dx, dy) = finite((x * factor, -y * factor))?;
        map(
            ts,
            origin + Point::new(Abs::pt(dx.into()), Abs::pt(dy.into())),
        )
    };
    Ok(SelectionQuad {
        top_left: corner(b.x_min, b.y_max)?,
        top_right: corner(b.x_max, b.y_max)?,
        bottom_left: corner(b.x_min, b.y_min)?,
        bottom_right: corner(b.x_max, b.y_min)?,
    }
    .bounds())
}

fn validate_transform(t: Transform) -> Result<()> {
    let (a, b) = finite((t.sx.get() as f32, t.ky.get() as f32))?;
    let (c, d) = finite((t.kx.get() as f32, t.sy.get() as f32))?;
    let det = a * d - b * c;
    if !det.is_finite() || det == 0.0 {
        return Err(TextIndexError::Invalid("singular transform"));
    }
    finite((t.tx.to_pt() as f32, t.ty.to_pt() as f32))?;
    Ok(())
}

fn finite(p: Pt) -> Result<Pt> {
    if p.0.is_finite() && p.1.is_finite() {
        Ok(p)
    } else {
        Err(TextIndexError::Invalid("non-finite geometry"))
    }
}
fn map(ts: Transform, p: Point) -> Result<Pt> {
    finite(point(p.transform(ts)))
}

fn connection(a: &TextRun, b: &TextRun, contiguous: bool) -> Connection {
    let dy = b.baseline_start.1 - a.baseline_end.1;
    let dx = b.baseline_start.0 - a.baseline_end.0;
    if !b.complex_layout && dy < -1.0 && dx > 1.0 {
        return Connection::ColumnCandidate;
    }
    if a.complex_layout
        || b.complex_layout
        || a.order != Order::Forward
        || b.order != Order::Forward
        || a.possible_hyphen
    {
        return Connection::Unknown;
    }
    if a.flow != b.flow {
        return Connection::Block;
    }
    if dy.abs() < 0.01 && dx.abs() < 0.01 {
        return Connection::Adjacent;
    }
    if dy > 1.0 && (a.flow.is_some() || contiguous && a.paint_order + 1 == b.paint_order && dx < 0.)
    {
        return Connection::Line;
    }
    Connection::Unknown
}

fn bytes(runs: &[TextRun], g: &TextGlyph) -> Range<usize> {
    // These additions stay inside the checked, already appended item.
    let base = runs[g.run].page_bytes.start;
    base + g.item_bytes.start..base + g.item_bytes.end
}

impl PageText {
    fn cluster(&mut self, limits: TextLimits) -> Result<()> {
        // Sweep sorted glyphs and extended graphemes together. Grow to the
        // transitive closure of strict overlaps, never merely touching ranges.
        let mut graphemes = self.text.grapheme_indices(true);
        let mut cursor = 0;
        while let Some((start, s)) = graphemes.next() {
            let mut end = start + s.len();
            // A zero-byte glyph at an item end must never claim the separator or
            // the first grapheme of its neighbour.
            while let Some(g) = self.glyphs.get(cursor) {
                let run = &self.runs[g.run];
                if !g.item_bytes.is_empty() || run.page_bytes.end > start {
                    break;
                }
                cursor += 1;
            }
            let first = cursor;
            let mut covered = start;
            let mut mapped = true;
            while let Some(g) = self.glyphs.get(cursor) {
                let r = bytes(&self.runs, g);
                if r.start >= end {
                    break;
                }
                mapped &= r.start <= covered && !r.is_empty() && r.start >= start && g.id != 0;
                covered = covered.max(r.end);
                while covered > end {
                    let (at, next) = graphemes
                        .next()
                        .ok_or(TextIndexError::Invalid("cluster range"))?;
                    end = at + next.len();
                }
                cursor += 1;
            }
            if first == cursor {
                if s != "\n" {
                    self.coverage.incomplete_mapping = true;
                }
                continue;
            }
            mapped &= covered == end && !self.text[start..end].chars().any(char::is_control);
            let usage = &mut self.usage;
            charge(&mut usage.clusters, 1, limits.clusters, "clusters")?;
            reserve(
                &mut self.clusters,
                1,
                &mut usage.index_bytes,
                limits.index_bytes,
                "index bytes",
            )?;
            let part = &self.glyphs[first..cursor];
            let key = |g: &&TextGlyph| (g.run, g.ordinal);
            let a = part.iter().min_by_key(key).unwrap();
            let b = part.iter().max_by_key(key).unwrap();
            let continuous = mapped
                && part.windows(2).all(|pair| {
                    let (x, y) = (&pair[0], &pair[1]);
                    if x.run == y.run {
                        return x.ordinal.abs_diff(y.ordinal) == 1;
                    }
                    self.runs[x.run].next == Connection::Adjacent
                        && x.selection.top_right == y.selection.top_left
                        && x.selection.bottom_right == y.selection.bottom_left
                });
            let selection = continuous.then_some(SelectionQuad {
                top_left: a.selection.top_left,
                top_right: b.selection.top_right,
                bottom_left: a.selection.bottom_left,
                bottom_right: b.selection.bottom_right,
            });
            self.coverage.incomplete_mapping |= !mapped;
            self.clusters.push(TextCluster {
                page_bytes: start..end,
                glyphs: first..cursor,
                baseline_start: a.baseline,
                baseline_end: b.advance_end,
                selection,
                ink: part.iter().filter_map(|g| g.ink).reduce(TextRect::union),
                mapped,
            });
        }
        if cursor != self.glyphs.len() {
            self.coverage.incomplete_mapping = true;
        }
        for run in &mut self.runs {
            let start = self
                .clusters
                .partition_point(|c| c.page_bytes.end <= run.page_bytes.start);
            let end = self
                .clusters
                .partition_point(|c| c.page_bytes.start < run.page_bytes.end);
            run.clusters = start..end;
        }
        for scope in &mut self.scopes {
            if let Some(r) = &scope.page_bytes {
                let splits = |at: usize| {
                    let i = self.clusters.partition_point(|c| c.page_bytes.end <= at);
                    self.clusters
                        .get(i)
                        .is_some_and(|c| c.page_bytes.start < at)
                };
                if r.is_empty() || splits(r.start) || splits(r.end) {
                    scope.page_bytes = None;
                    scope.evidence = ScopeEvidence::Unverified;
                    self.coverage.incomplete_tags = true;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::layout::{Abs, Em, GroupItem, Ratio};
    fn sample() -> (Document, TextItem) {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chord.typ");
        let doc = crate::compile(&path, &Default::default()).unwrap();
        let item = doc
            .page(1)
            .unwrap()
            .frame
            .items()
            .find_map(|(_, item)| match item {
                FrameItem::Text(t) => Some(t.clone()),
                _ => None,
            })
            .unwrap();
        (doc, item)
    }
    fn frame() -> Frame {
        Frame::soft(typst::layout::Size::splat(Abs::pt(100.0)))
    }
    fn extract(d: &Document, t: TextItem) -> Result<PageText> {
        let mut f = frame();
        f.push(Point::new(Abs::pt(10.0), Abs::pt(40.0)), FrameItem::Text(t));
        d.index_frame(1, &f, TextLimits::default())
    }
    #[test]
    fn shared_and_transitively_overlapping_ranges_are_indivisible() {
        let (d, mut t) = sample();
        t.text = "abcdef".into();
        t.glyphs[0].range = 0..3;
        t.glyphs[1].range = 2..4;
        t.glyphs[2].range = 3..6;
        t.glyphs.push(t.glyphs[2].clone());
        let p = extract(&d, t).unwrap();
        assert_eq!(p.clusters.len(), 1);
        assert_eq!(p.clusters[0].page_bytes, 0..6);
        assert_eq!(p.clusters[0].glyphs, 0..4);
        assert!(p.clusters[0].mapped);
    }
    #[test]
    fn offsets_and_vertical_advance_use_opposite_y_sign_to_the_frame() {
        let (d, mut t) = sample();
        t.size = Abs::pt(20.0);
        let g = &mut t.glyphs[0];
        g.x_offset = Em::new(0.1);
        g.y_offset = Em::new(0.2);
        g.x_advance = Em::new(0.5);
        g.y_advance = Em::new(0.25);
        let p = extract(&d, t).unwrap();
        assert_eq!(p.glyphs[0].baseline, (12., 36.));
        assert_eq!(p.glyphs[0].advance_end, (22., 31.));
        assert_eq!(p.glyphs[1].baseline, (20., 35.));
        assert_eq!(p.runs[0].order, Order::Unknown);
        assert!(p.coverage.uncertain_order);
    }
    #[test]
    fn preserve_original_indices_in_reverse_order_and_flag_holes() {
        let (d, mut t) = sample();
        t.glyphs.reverse();
        let p = extract(&d, t.clone()).unwrap();
        assert_eq!(p.runs[0].order, Order::Reverse);
        assert_eq!(p.glyphs[0].ordinal, 2);
        assert_eq!(&p.text[p.clusters[0].page_bytes.clone()], "圆");
        assert!(p.coverage.uncertain_order);
        t.glyphs[1].range = 3..3;
        let p = extract(&d, t).unwrap();
        assert!(p.coverage.incomplete_mapping);
        assert!(!p.clusters[1].mapped);
        assert!(p.clusters[1].selection.is_none());
    }
    #[test]
    fn metadata_and_plain_import_leave_the_index_cold() {
        let (d, _) = sample();
        assert_eq!(
            d.page_size_pt(1).unwrap(),
            d.import(1, Default::default()).unwrap().scene.size
        );
        assert!(d.layout.get().is_none());
        d.page_text(1).unwrap();
        assert!(d.layout.get().is_some());
    }

    #[test]
    fn a_crossed_end_cannot_certify_a_label() {
        let (d, t) = sample();
        let mut f = frame();
        let source = &d.page(1).unwrap().frame;
        let start = source
            .items()
            .find_map(|(_, item)| match item {
                FrameItem::Tag(Tag::Start(e, flags)) => Some((e.clone(), *flags)),
                _ => None,
            })
            .unwrap();
        let (mut elem, mut flags) = start;
        let label = typst::foundations::Label::new(typst::utils::PicoStr::intern("owner")).unwrap();
        elem.set_label(label);
        flags.introspectable = true;
        let loc = elem.location().unwrap();
        f.push(Point::zero(), FrameItem::Tag(Tag::Start(elem, flags)));
        f.push(Point::zero(), FrameItem::Text(t));
        f.push(Point::zero(), FrameItem::Tag(Tag::End(loc, 0, flags)));
        let mut page = d.page(1).unwrap().clone();
        page.frame = f.clone();
        let doc = Document {
            inner: typst_layout::PagedDocument::new(vec![page].into(), Default::default()),
            warnings: Vec::new(),
            layout: Default::default(),
            revision: None,
        };
        let good = doc.page_text(1).unwrap();
        assert_eq!(good.scopes[0].page_bytes, Some(0..9));
        f.insert(
            2,
            Point::zero(),
            FrameItem::Tag(Tag::End(Location::new(42), 0, flags)),
        );
        let p = doc.index_frame(1, &f, TextLimits::default()).unwrap();
        assert!(p.coverage.incomplete_tags);
        assert_eq!(p.scopes[0].evidence, ScopeEvidence::Unverified);
        assert!(p.scopes.iter().all(|s| s.page_bytes.is_none()));
    }

    #[test]
    fn depth_has_a_hard_ceiling_even_with_relaxed_limits() {
        let (d, _) = sample();
        let mut f = frame();
        let limits = TextLimits {
            depth: usize::MAX,
            ..Default::default()
        };
        for _ in 0..32 {
            let mut parent = frame();
            parent.push(Point::zero(), FrameItem::Group(GroupItem::new(f)));
            f = parent;
        }
        assert_eq!(d.index_frame(1, &f, limits).unwrap().usage.depth, 32);
        let mut parent = frame();
        parent.push(Point::zero(), FrameItem::Group(GroupItem::new(f)));
        assert!(matches!(
            d.index_frame(1, &parent, limits),
            Err(TextIndexError::Limit {
                kind: "depth",
                requested: 33,
                limit: 32
            })
        ));
    }

    #[test]
    fn invalid_ranges_singular_groups_and_size_overflow_fail_closed() {
        let (d, t) = sample();
        for (a, b) in [(1, 3), (0, 10), (3, 0)] {
            let mut bad = t.clone();
            bad.glyphs[0].range = a..b;
            assert!(matches!(
                extract(&d, bad),
                Err(TextIndexError::Invalid("glyph byte range"))
            ));
        }
        let mut f = frame();
        let mut group = GroupItem::new(frame());
        group.transform = Transform::scale(Ratio::zero(), Ratio::one());
        f.push(Point::zero(), FrameItem::Group(group));
        assert!(matches!(
            d.index_frame(1, &f, TextLimits::default()),
            Err(TextIndexError::Invalid("singular transform"))
        ));
        let mut used = 0;
        let mut v = Vec::<u64>::new();
        assert!(reserve(&mut v, usize::MAX, &mut used, usize::MAX, "bytes").is_err());
        assert!(add(1, usize::MAX).is_err());
        assert_eq!((used, v.capacity()), (0, 0));
        assert!(finite((0., f32::NAN)).is_err());
    }
}
