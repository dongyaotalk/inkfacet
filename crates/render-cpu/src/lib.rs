//! CPU drawing for trusted, in-memory scenes.
mod glyph;
mod grid;
mod index;
mod prepare;
mod sampling;
mod session;
use inkfacet_scene::{Color, Error, Item, PageScene, Path, Point, Request};
use prepare::Command;
pub use prepare::{PreparedPage, Resources};
use sampling::Sampling;
pub use session::{ActiveFrame, CancelToken, Frame, Generation, Session, Ticket};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use tiny_skia::{FillRule, Mask, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// A tightly packed premultiplied RGBA8 surface. PNG encoding unpremultiplies once.
pub struct Raster(Pixmap);

impl Raster {
    pub fn size(&self) -> (u32, u32) {
        (self.0.width(), self.0.height())
    }

    pub fn pixels(&self) -> &[u8] {
        self.0.data()
    }

    pub fn png(&self) -> Result<Vec<u8>, Error> {
        self.0.encode_png().map_err(|_| Error::Encoding)
    }
}

pub fn render(page: &PageScene, request: Request) -> Result<Raster, Error> {
    render_observed(page, request, |_, _, _| {})
}

/// Explicit CPU surfaces, excluding source resources, internal caches and backend scratch memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Target,
    Tile,
    Mask,
}

/// Report each surface request immediately before allocation, after budget checks.
/// The callback receives the kind and dimensions in pixels, including repeated masks.
pub fn render_observed(
    page: &PageScene,
    request: Request,
    observe: impl FnMut(Surface, u32, u32),
) -> Result<Raster, Error> {
    request.target(page.size)?;
    PreparedPage::new(page)?.render_with(request, Limits::default(), observe)
}

/// Draw a page with cooperative cancellation and surface observation.
pub fn render_observed_with_cancel(
    page: &PageScene,
    request: Request,
    cancel: &CancelToken,
    observe: impl FnMut(Surface, u32, u32),
) -> Result<Raster, Error> {
    request.target(page.size)?;
    PreparedPage::new(page)?.render_with_cancel(request, Limits::default(), cancel, observe)
}

/// Explicit raster byte limits. Resource storage, encoding and backend internals are separate.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_surface_bytes: u64,
    pub max_work_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_surface_bytes: 64 << 20,
            max_work_bytes: 128 << 20,
        }
    }
}

/// Optional short-lived state for a single immutable page. Only cells touching
/// the current view at the current scale survive a successful render.
pub struct View<'a> {
    page: &'a PreparedPage,
    retained: u64,
    cells: std::collections::HashMap<(u32, u32), Pixmap>,
    scale: f32,
    limits: Limits,
    capacity: u64,
}

impl View<'_> {
    pub fn retained_bytes(&self) -> u64 {
        self.retained
    }

    pub fn render(&mut self, request: Request) -> Result<Raster, Error> {
        self.render_observed(request, |_, _, _| {})
    }
    pub fn render_observed(
        &mut self,
        request: Request,
        observer: impl FnMut(Surface, u32, u32),
    ) -> Result<Raster, Error> {
        self.page
            .run(request, self.limits, observer, Some(self), None)
    }

    pub fn render_with_cancel(
        &mut self,
        request: Request,
        cancel: &CancelToken,
    ) -> Result<Raster, Error> {
        self.render_observed_with_cancel(request, cancel, |_, _, _| {})
    }

    pub fn render_observed_with_cancel(
        &mut self,
        request: Request,
        cancel: &CancelToken,
        observer: impl FnMut(Surface, u32, u32),
    ) -> Result<Raster, Error> {
        self.page
            .run(request, self.limits, observer, Some(self), Some(cancel))
    }
    fn trim(&mut self, scale: f32, r: inkfacet_scene::Region, free: u64) {
        if self.scale != scale {
            self.cells.clear();
            self.scale = scale;
        }
        self.retained = 0;
        self.cells.retain(|&(x, y), pix| {
            let visible = x < r.x + r.width
                && x + grid::STEP > r.x
                && y < r.y + r.height
                && y + grid::STEP > r.y;
            let total = self.retained + pix.data().len() as u64;
            if !visible || total > free {
                return false;
            }
            self.retained = total;
            true
        });
    }
}

impl PreparedPage {
    pub fn view(&self, limits: Limits, capacity: u64) -> View<'_> {
        View {
            page: self,
            retained: 0,
            cells: Default::default(),
            scale: 0.,
            limits,
            capacity,
        }
    }

    pub fn render(&self, request: Request) -> Result<Raster, Error> {
        self.render_with(request, Limits::default(), |_, _, _| {})
    }

    pub fn render_with(
        &self,
        request: Request,
        limits: Limits,
        observe: impl FnMut(Surface, u32, u32),
    ) -> Result<Raster, Error> {
        self.run(request, limits, observe, None, None)
    }

    pub fn render_with_cancel(
        &self,
        request: Request,
        limits: Limits,
        cancel: &CancelToken,
        observe: impl FnMut(Surface, u32, u32),
    ) -> Result<Raster, Error> {
        self.run(request, limits, observe, None, Some(cancel))
    }

    fn run(
        &self,
        request: Request,
        limits: Limits,
        mut observe: impl FnMut(Surface, u32, u32),
        mut view: Option<&mut View<'_>>,
        cancel: Option<&CancelToken>,
    ) -> Result<Raster, Error> {
        let r = request.target(self.size)?;
        let full = Request {
            region: None,
            max_pixels: u64::MAX,
            ..request
        }
        .target(self.size)?;
        // f32 must distinguish consecutive integer origins.
        if full.width > 1 << 24 || full.height > 1 << 24 {
            return Err(Error::Geometry);
        }
        let scale = Transform::from_scale(request.scale, request.scale);
        let index = index::Index::checked(&self.commands, scale)?;
        let direct = full == r && r.width <= grid::STEP && r.height <= grid::STEP;
        let target_bytes = u64::from(r.width) * u64::from(r.height) * 4;
        let single = limits.max_surface_bytes.min(isize::MAX as u64);
        let check = |bytes| {
            if bytes > single {
                Err(Error::SurfaceBudget {
                    requested: bytes,
                    limit: single,
                })
            } else {
                Ok(())
            }
        };
        check(target_bytes)?;
        let area = grid::cells(full, r)
            .map(|c| u64::from(c.surface.width) * u64::from(c.surface.height))
            .max()
            .ok_or(Error::Geometry)?;
        let tile = if direct { 0 } else { 4 * area };
        check(tile)?;
        let peak = target_bytes + tile + area * u64::from(self.depth);
        if peak > limits.max_work_bytes {
            return Err(Error::WorkBudget {
                requested: peak,
                limit: limits.max_work_bytes,
            });
        }
        // Preflight is complete. A cancelled request leaves the view untouched
        // and emits no Target event or allocation.
        if cancel.is_some_and(|token| token.is_cancelled()) {
            return Err(Error::Cancelled);
        }
        // Reserve the worst-case live surfaces even on a hit, then use only
        // the remaining bytes for previously rendered tiles.
        let free = limits.max_work_bytes - peak;
        if let Some(v) = view.as_deref_mut() {
            v.trim(request.scale, r, if direct { 0 } else { free });
        }
        // Cache memory shares `free` with retained view cells. View cells keep
        // their existing priority; the cache receives only what remains.
        let view_reserved = if direct {
            0
        } else {
            view.as_ref().map_or(0, |v| v.retained)
        };
        let cache_capacity = free
            .saturating_sub(view_reserved)
            .min(glyph::MAX_CACHE_BYTES);
        self.glyph_cache.borrow_mut().set_capacity(cache_capacity);
        observe(Surface::Target, r.width, r.height);
        let mut target = Pixmap::new(r.width, r.height).ok_or(Error::Geometry)?;
        for cell in grid::cells(full, r) {
            if cancel.is_some_and(|token| token.is_cancelled()) {
                return Err(Error::Cancelled);
            }
            let area = cell.surface;
            let rasterize = |p: &mut Pixmap, observer: &mut dyn FnMut(Surface, u32, u32)| {
                let [red, green, blue, alpha] = self.background;
                p.fill(tiny_skia::Color::from_rgba8(red, green, blue, alpha));
                let transform = scale.post_translate(-(area.x as f32), -(area.y as f32));
                let mut cursor = index.cursor(area);
                let mut state = DrawContext {
                    observe: observer,
                    cursor: &mut cursor,
                    index: &index,
                    parent_indexed: false,
                    full_ts: scale,
                    tile: (area.x, area.y),
                    cache: &self.glyph_cache,
                };
                draw(p, &self.commands, transform, None, &mut state)
            };
            if direct {
                rasterize(&mut target, &mut observe)?;
            } else {
                if let Some(tile) = view.as_ref().and_then(|v| v.cells.get(&cell.key)) {
                    cell.copy(tile, &mut target, r);
                    continue;
                }
                observe(Surface::Tile, area.width, area.height);
                if cancel.is_some_and(|token| token.is_cancelled()) {
                    return Err(Error::Cancelled);
                }
                let mut tile = Pixmap::new(area.width, area.height).ok_or(Error::Geometry)?;
                rasterize(&mut tile, &mut observe)?;
                cell.copy(&tile, &mut target, r);
                if let Some(v) = view.as_deref_mut() {
                    let next = v.retained + tile.data().len() as u64;
                    if next <= free.min(v.capacity) {
                        let remaining = free.saturating_sub(next).min(glyph::MAX_CACHE_BYTES);
                        self.glyph_cache.borrow_mut().set_capacity(remaining);
                        v.retained = next;
                        v.cells.insert(cell.key, tile);
                    }
                }
            }
        }
        Ok(Raster(target))
    }
}

fn bounds(shape: &tiny_skia::Path, ts: Transform) -> Result<tiny_skia::Rect, Error> {
    if !ts.is_valid() {
        return Err(Error::Geometry);
    }
    shape.bounds().transform(ts).ok_or(Error::Geometry)
}

struct DrawContext<'a, 'b> {
    observe: &'a mut dyn FnMut(Surface, u32, u32),
    cursor: &'a mut index::Cursor<'b>,
    index: &'b index::Index,
    parent_indexed: bool,
    full_ts: Transform,
    tile: (u32, u32),
    cache: &'a std::cell::RefCell<glyph::Cache>,
}

fn draw(
    canvas: &mut Pixmap,
    items: &[Command],
    ts: Transform,
    mask: Option<&Mask>,
    state: &mut DrawContext<'_, '_>,
) -> Result<(), Error> {
    let indexed = index::enabled(items, state.parent_indexed);
    for item in items {
        if indexed && state.cursor.skip() {
            continue;
        }
        match item {
            Command::Group(local, children) => {
                let previous_ts = state.full_ts;
                let previous_indexed = state.parent_indexed;
                state.full_ts = state.full_ts.pre_concat(*local);
                state.parent_indexed = indexed;
                let result = draw(canvas, children, ts.pre_concat(*local), mask, state);
                state.full_ts = previous_ts;
                state.parent_indexed = previous_indexed;
                result?;
            }
            Command::Fill(shape, color, placement, rule) => {
                let t = ts.pre_concat(*placement);
                let b = bounds(shape, t)?;
                if b.right() < -1.
                    || b.bottom() < -1.
                    || b.left() > canvas.width() as f32 + 1.
                    || b.top() > canvas.height() as f32 + 1.
                {
                    continue;
                }
                canvas.fill_path(shape, &paint(*color), *rule, t, mask);
            }
            Command::GradientFill(command) => {
                let b = bounds(&command.shape, ts)?;
                if b.right() < -1.
                    || b.bottom() < -1.
                    || b.left() > canvas.width() as f32 + 1.
                    || b.top() > canvas.height() as f32 + 1.
                {
                    continue;
                }
                // tiny-skia transforms the path AND analytic shader by ts.
                // The prepared shader already includes its local map; no
                // extra container Pixmap or per-tile gradient reset.
                canvas.fill_path(&command.shape, &command.paint, command.rule, ts, mask);
            }
            Command::Glyph(glyph) => {
                let t = ts.pre_concat(glyph.placement);
                let b = bounds(&glyph.shape, t)?;
                if b.right() < -1.
                    || b.bottom() < -1.
                    || b.left() > canvas.width() as f32 + 1.
                    || b.top() > canvas.height() as f32 + 1.
                {
                    continue;
                }
                let full_ts = state.full_ts;
                let tile = state.tile;
                let mut cache = state.cache.borrow_mut();
                let mut context = glyph::Context {
                    cache: &mut cache,
                    full_ts,
                    tile,
                };
                let drawn = glyph::try_draw(&mut context, canvas, glyph, mask);
                drop(cache);
                if !drawn {
                    canvas.fill_path(
                        &glyph.shape,
                        &paint(glyph.color),
                        FillRule::Winding,
                        t,
                        mask,
                    );
                }
            }
            Command::DashedStroke(command) => {
                match state.index.dash_draw(command.id) {
                    Some(prepare::DashDraw::Outline(shape)) => {
                        canvas.fill_path(shape, &paint(command.color), FillRule::Winding, ts, mask);
                    }
                    Some(prepare::DashDraw::Hairline(shape)) => {
                        canvas.stroke_path(shape, &paint(command.color), &command.stroke, ts, mask);
                    }
                    None => {} // independently proved blank during preflight
                }
            }
            Command::Stroke(shape, color, stroke) => {
                canvas.stroke_path(shape, &paint(*color), stroke, ts, mask)
            }
            Command::Clip(shape, rule, children) => {
                (state.observe)(Surface::Mask, canvas.width(), canvas.height());
                let mut next = Mask::new(canvas.width(), canvas.height()).ok_or(Error::Geometry)?;
                next.fill_path(shape, *rule, true, ts);
                if let Some(parent) = mask {
                    for (dst, &src) in next.data_mut().iter_mut().zip(parent.data()) {
                        *dst = ((u16::from(*dst) * u16::from(src) + 127) / 255) as u8;
                    }
                }
                let previous_indexed = state.parent_indexed;
                state.parent_indexed = indexed;
                let result = draw(canvas, children, ts, Some(&next), state);
                state.parent_indexed = previous_indexed;
                result?;
            }
            Command::Image(pix, placement, filter) => {
                filter.draw(canvas, pix, ts.pre_concat(*placement), mask);
            }
        }
    }
    Ok(())
}

fn paint([r, g, b, a]: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint
}

fn finite((x, y): Point) -> bool {
    x.is_finite() && y.is_finite()
}

fn rule(input: &Path) -> FillRule {
    if matches!(
        input,
        Path::Curve {
            rule: inkfacet_scene::Rule::EvenOdd,
            ..
        }
    ) {
        FillRule::EvenOdd
    } else {
        FillRule::Winding
    }
}

fn path(input: &Path) -> Result<tiny_skia::Path, Error> {
    match input {
        Path::Curve { segments, .. } => {
            use inkfacet_scene::Segment::*;
            let mut path = PathBuilder::new();
            for &seg in segments {
                match seg {
                    Move((x, y)) => path.move_to(x, y),
                    Line((x, y)) => path.line_to(x, y),
                    Quad((a, b), (x, y)) => path.quad_to(a, b, x, y),
                    Cubic((a, b), (c, d), (x, y)) => path.cubic_to(a, b, c, d, x, y),
                    Close => path.close(),
                }
            }
            path.finish().ok_or(Error::Geometry)
        }
        Path::Circle {
            center: (x, y),
            radius,
        } => PathBuilder::from_circle(*x, *y, *radius).ok_or(Error::Geometry),
        Path::Polyline { points, closed } => {
            if points.len() < 2 || !points.iter().copied().all(finite) {
                return Err(Error::Geometry);
            }
            let mut path = PathBuilder::new();
            path.move_to(points[0].0, points[0].1);
            for &(x, y) in &points[1..] {
                path.line_to(x, y);
            }
            if *closed {
                path.close();
            }
            path.finish().ok_or(Error::Geometry)
        }
    }
}

struct Outline(PathBuilder);
impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
