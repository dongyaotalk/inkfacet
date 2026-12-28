//! Resolve sources once. Compiled commands contain no borrows into a caller's scene.
use super::glyph::Cache;
use super::*;
use inkfacet_scene::{Affine, Cap, Dash, Gradient, GradientKind, Join, StrokeStyle};
use std::{cell::RefCell, collections::HashMap, sync::Arc};
use tiny_skia::Path as Shape;

pub(super) struct GlyphCommand {
    pub(super) shape: Arc<Shape>,
    pub(super) color: Color,
    pub(super) placement: Transform,
    pub(super) font: usize,
    pub(super) id: u16,
}

pub(super) enum Command {
    Group(Transform, Vec<Command>),
    Fill(Arc<Shape>, Color, Transform, FillRule),
    GradientFill(Box<GradientCommand>),
    Glyph(GlyphCommand),
    Stroke(Shape, Color, Stroke),
    DashedStroke(Box<DashedCommand>),
    Clip(Shape, FillRule, Vec<Command>),
    Image(Arc<Pixmap>, Transform, Sampling),
}

pub(super) struct GradientCommand {
    pub(super) shape: Shape,
    pub(super) rule: FillRule,
    pub(super) paint: Paint<'static>,
    pub(super) transform: Transform,
}

/// Keep both the shader and the inverse from entering non-finite or
/// extreme f32 ranges. Request-scale checks repeat this for the full map.
pub(super) fn checked_gradient_transform(ts: Transform) -> Result<Transform, Error> {
    let ok = |t: Transform| {
        [t.sx, t.ky, t.kx, t.sy, t.tx, t.ty]
            .into_iter()
            .all(|v| v.is_finite() && v.abs() <= Gradient::MAX_COORD)
    };
    let inverse = ts.invert().filter(|t| ok(*t)).ok_or(Error::Gradient(
        "noninvertible or excessive shader transform",
    ))?;
    if !ts.is_valid() || !ok(ts) || !inverse.is_valid() {
        return Err(Error::Gradient(
            "noninvertible or excessive shader transform",
        ));
    }
    Ok(inverse)
}

impl GradientCommand {
    fn new(shape: &Path, gradient: &Gradient) -> Result<Self, Error> {
        let [a, b, c, d, e, f] = gradient.transform.0;
        let transform = Transform::from_row(a, b, c, d, e, f);
        checked_gradient_transform(transform)?;
        let stops = gradient
            .stops
            .iter()
            .map(|s| {
                let [r, g, b, a] = s.rgba;
                let color = tiny_skia::Color::from_rgba(r, g, b, a)
                    .ok_or(Error::Gradient("invalid gradient stop color"))?;
                Ok(tiny_skia::GradientStop::new(s.offset, color))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let pt = |(x, y): Point| tiny_skia::Point::from_xy(x, y);
        let spread = tiny_skia::SpreadMode::Pad;
        let shader = match gradient.kind {
            GradientKind::Linear { start, end } => {
                tiny_skia::LinearGradient::new(pt(start), pt(end), stops, spread, transform)
            }
            GradientKind::Radial {
                focus,
                focal_radius,
                center,
                radius,
            } => tiny_skia::RadialGradient::new(
                pt(focus),
                focal_radius,
                pt(center),
                radius,
                stops,
                spread,
                transform,
            ),
        }
        .ok_or(Error::Gradient("backend rejected analytic shader"))?;
        if !matches!(
            shader,
            tiny_skia::Shader::LinearGradient(_) | tiny_skia::Shader::RadialGradient(_)
        ) {
            return Err(Error::Gradient(
                "backend degenerated to a non-gradient shader",
            ));
        }
        let paint = Paint {
            shader,
            anti_alias: true,
            force_hq_pipeline: true,
            ..Default::default()
        };
        Ok(Self {
            shape: path(shape)?,
            rule: rule(shape),
            paint,
            transform,
        })
    }
}

// Box the additional geometry so existing glyph/solid command storage is unchanged.
pub(super) struct DashedCommand {
    pub(super) id: usize,
    pub(super) original: Shape,
    pub(super) color: Color,
    pub(super) stroke: Stroke,
    pub(super) path: DashPath,
}

pub(super) enum DashDraw {
    Outline(Shape),
    Hairline(Shape),
}
impl DashDraw {
    pub(super) fn shape(&self) -> &Shape {
        match self {
            Self::Outline(s) | Self::Hairline(s) => s,
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resources {
    pub fonts: usize,
    pub outlines: usize,
    pub images: usize,
}

pub struct PreparedPage {
    pub(super) size: Point,
    pub(super) background: Color,
    pub(super) commands: Vec<Command>,
    pub(super) depth: u8,
    pub(super) glyph_cache: RefCell<Cache>,
    resources: Resources,
}

impl PreparedPage {
    pub fn new(page: &PageScene) -> Result<Self, Error> {
        let depth = page.validate()?;
        let mut builder = Builder::default();
        let mut unique = HashMap::new();
        for (i, font) in page.fonts.iter().enumerate() {
            builder.fonts.push(*unique.entry(font).or_insert(i));
        }
        let mut images = HashMap::new();
        for (i, src) in page.images.iter().enumerate() {
            let n = images.len();
            let slot = *images.entry(src).or_insert(n);
            if slot == n {
                let size =
                    tiny_skia::IntSize::from_wh(src.width, src.height).ok_or(Error::Image(i))?;
                let pixels = Pixmap::from_vec(src.pixels.clone(), size).ok_or(Error::Image(i))?;
                builder.pixels.push(Arc::new(pixels));
            }
            builder.images.push(slot);
        }
        let commands = builder.compile(page, &page.items)?;
        let resources = Resources {
            fonts: unique.len(),
            images: images.len(),
            outlines: builder.outlines.len(),
        };
        Ok(Self {
            size: page.size,
            background: page.background,
            commands,
            depth,
            glyph_cache: RefCell::new(Cache::new()),
            resources,
        })
    }
    pub fn resources(&self) -> Resources {
        self.resources
    }
}

#[derive(Default)]
struct Builder {
    fonts: Vec<usize>,
    outlines: HashMap<(usize, u16), Arc<Shape>>,
    images: Vec<usize>,
    pixels: Vec<Arc<Pixmap>>,
    dash_count: usize,
    dash_source: usize,
}

impl Builder {
    fn compile(&mut self, page: &PageScene, items: &[Item]) -> Result<Vec<Command>, Error> {
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::Group {
                    transform: Affine([a, b, c, d, e, f]),
                    items,
                } => out.push(Command::Group(
                    Transform::from_row(*a, *b, *c, *d, *e, *f),
                    self.compile(page, items)?,
                )),
                Item::StyledStroke(shape, color, style) => {
                    out.push(Command::Stroke(path(shape)?, *color, stroke(*style)))
                }
                Item::DashedStroke(shape, color, style, dash) => {
                    // Charge raw input before constructing or cloning backend paths.
                    let verbs = match shape {
                        Path::Curve { segments, .. } => segments.len(),
                        Path::Circle { .. } => 6,
                        Path::Polyline { points, closed } => points
                            .len()
                            .checked_add(usize::from(*closed))
                            .ok_or(Error::Geometry)?,
                    };
                    charge(&mut self.dash_source, verbs, MAX_DASH_SOURCE)?;
                    let shape = path(shape)?;
                    let expanded = DashPath::new(&shape, dash)?;
                    out.push(Command::DashedStroke(Box::new(DashedCommand {
                        id: self.dash_count,
                        original: shape,
                        color: *color,
                        stroke: stroke(*style),
                        path: expanded,
                    })));
                    self.dash_count += 1;
                }
                Item::GradientFill(shape, gradient) => out.push(Command::GradientFill(Box::new(
                    GradientCommand::new(shape, gradient)?,
                ))),
                Item::Fill(shape, color) => out.push(Command::Fill(
                    Arc::new(path(shape)?),
                    *color,
                    Transform::identity(),
                    rule(shape),
                )),
                Item::Stroke(shape, color, width) => out.push(Command::Stroke(
                    path(shape)?,
                    *color,
                    Stroke {
                        width: *width,
                        ..Default::default()
                    },
                )),
                Item::Clip(shape, items) => out.push(Command::Clip(
                    path(shape)?,
                    rule(shape),
                    self.compile(page, items)?,
                )),
                Item::SmoothImage {
                    image,
                    origin,
                    size,
                }
                | Item::Image {
                    image,
                    origin,
                    size,
                } => {
                    let pix = &self.pixels[self.images[*image]];
                    let placement = Transform::from_translate(origin.0, origin.1)
                        .pre_scale(size.0 / pix.width() as f32, size.1 / pix.height() as f32);
                    let filter = if matches!(item, Item::SmoothImage { .. }) {
                        Sampling::Smooth
                    } else {
                        Sampling::Nearest
                    };
                    out.push(Command::Image(Arc::clone(pix), placement, filter));
                }
                Item::Glyphs {
                    font,
                    size,
                    color,
                    glyphs,
                } => {
                    let slot = self.fonts[*font];
                    let data = &page.fonts[slot];
                    let face = FontRef::from_index(&data.bytes, data.index)
                        .map_err(|_| Error::Font(*font))?;
                    // Reject the whole face if an outline could silently replace
                    // variable, color, SVG or embedded bitmap content.
                    if face.table_directory().table_records().iter().any(|r| {
                        matches!(
                            &r.tag().to_be_bytes(),
                            b"fvar" | b"COLR" | b"SVG " | b"sbix" | b"CBDT" | b"EBDT" | b"bdat"
                        )
                    }) {
                        return Err(Error::UnsupportedFont(*font));
                    }
                    let location = LocationRef::default();
                    let metrics = face.metrics(Size::unscaled(), location);
                    if metrics.units_per_em == 0 {
                        return Err(Error::Font(*font));
                    }
                    let s = size / f32::from(metrics.units_per_em);
                    let outlines = face.outline_glyphs();
                    if outlines.format().is_none() {
                        return Err(Error::Font(*font));
                    }
                    for g in glyphs {
                        let error = || Error::Glyph {
                            font: *font,
                            id: g.id,
                        };
                        if g.id == 0 || u32::from(g.id) >= metrics.glyph_count {
                            return Err(error());
                        }
                        let key = (slot, g.id);
                        let outline = match self.outlines.entry(key) {
                            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                let mut builder = Outline(PathBuilder::new());
                                let gid = GlyphId::new(u32::from(g.id));
                                let glyph = outlines.get(gid).ok_or_else(error)?;
                                glyph
                                    .draw(
                                        DrawSettings::unhinted(Size::unscaled(), location),
                                        &mut builder,
                                    )
                                    .map_err(|_| error())?;
                                // Only a successfully drawn, genuinely empty U+0020
                                // can be omitted. Placement is already absolute.
                                if builder.0.is_empty() && face.charmap().map(' ') == Some(gid) {
                                    continue;
                                }
                                e.insert(Arc::new(builder.0.finish().ok_or_else(error)?))
                            }
                        };
                        let (x, y) = g.baseline;
                        let placement = Transform::from_translate(x, y).pre_scale(s, -s);
                        out.push(Command::Glyph(GlyphCommand {
                            shape: Arc::clone(outline),
                            color: *color,
                            placement,
                            font: slot,
                            id: g.id,
                        }));
                    }
                }
            }
        }
        Ok(out)
    }
}

fn stroke(style: StrokeStyle) -> Stroke {
    Stroke {
        width: style.width,
        miter_limit: style.miter_limit,
        line_cap: match style.cap {
            Cap::Butt => tiny_skia::LineCap::Butt,
            Cap::Round => tiny_skia::LineCap::Round,
            Cap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match style.join {
            Join::Miter => tiny_skia::LineJoin::Miter,
            Join::Round => tiny_skia::LineJoin::Round,
            Join::Bevel => tiny_skia::LineJoin::Bevel,
        },
        dash: None,
    }
}

// These limits bound geometry independently of the explicit raster surfaces.
const MAX_DASH_SOURCE: usize = 16_384;
const MAX_DASH_WORK: usize = 262_144;
const MAX_DASH_LENGTH: f64 = 1_000_000.;
fn charge(used: &mut usize, amount: usize, limit: usize) -> Result<(), Error> {
    *used = used
        .checked_add(amount)
        .filter(|&n| n <= limit)
        .ok_or(Error::Dash("complexity budget exceeded"))?;
    Ok(())
}

struct Contour {
    path: Shape,
    length: f64,
    // For straight contours this reproduces tiny-skia's f32 length sum.
    linear_length: Option<f32>,
    curves: Vec<f64>,
    magnitude: f64,
}

pub(super) struct DashPath {
    contours: Vec<Contour>,
    pattern: tiny_skia::StrokeDash,
    period: f64,
    intervals: usize,
    min_positive: f64,
    initial_gap: Option<f64>,
    only_dots: bool,
}

fn distance(a: tiny_skia::Point, b: tiny_skia::Point) -> f64 {
    (f64::from(a.x) - f64::from(b.x)).hypot(f64::from(a.y) - f64::from(b.y))
}

impl DashPath {
    fn new(path: &Shape, dash: &Dash) -> Result<Self, Error> {
        use tiny_skia::PathSegment::*;
        let mut contours = Vec::new();
        let mut pb = PathBuilder::new();
        let mut last = tiny_skia::Point::from_xy(0., 0.);
        let mut first = last;
        let mut length = 0.;
        let mut linear = 0_f32;
        let mut curves = Vec::new();
        // Keep contours separate: one backend failure must never suppress later ink.
        let mut finish =
            |pb: &mut PathBuilder, length: &mut f64, linear: &mut f32, curves: &mut Vec<f64>| {
                if pb.is_empty() {
                    return Ok(());
                }
                let path = std::mem::take(pb)
                    .finish()
                    .ok_or(Error::Dash("invalid or excessive path expansion"))?;
                let magnitude = path
                    .points()
                    .iter()
                    .map(|p| f64::from(p.x.abs().max(p.y.abs())))
                    .fold(0., f64::max);
                if !(*length > 0. && *length <= MAX_DASH_LENGTH && magnitude <= 1_048_576.) {
                    return Err(Error::Dash("invalid or excessive path expansion"));
                }
                let linear_length = curves.is_empty().then_some(*linear);
                contours.push(Contour {
                    path,
                    length: *length,
                    linear_length,
                    curves: std::mem::take(curves),
                    magnitude,
                });
                *length = 0.;
                *linear = 0.;
                Ok(())
            };
        for seg in path.segments() {
            match seg {
                MoveTo(p) => {
                    finish(&mut pb, &mut length, &mut linear, &mut curves)?;
                    pb.move_to(p.x, p.y);
                    first = p;
                    last = p;
                }
                LineTo(p) => {
                    let edge = distance(last, p);
                    length += edge;
                    linear += last.distance(p);
                    pb.line_to(p.x, p.y);
                    last = p;
                }
                QuadTo(a, b) => {
                    let len = distance(last, a) + distance(a, b);
                    length += len;
                    curves.push(len);
                    pb.quad_to(a.x, a.y, b.x, b.y);
                    last = b;
                }
                CubicTo(a, b, c) => {
                    let len = distance(last, a) + distance(a, b) + distance(b, c);
                    length += len;
                    curves.push(len);
                    pb.cubic_to(a.x, a.y, b.x, b.y, c.x, c.y);
                    last = c;
                }
                Close => {
                    length += distance(last, first);
                    linear += last.distance(first);
                    pb.close();
                    last = first;
                }
            }
        }
        finish(&mut pb, &mut length, &mut linear, &mut curves)?;
        if contours.is_empty() {
            return Err(Error::Dash("invalid or excessive path expansion"));
        }
        let mut offset = dash.phase();
        let mut initial_gap = None;
        for (i, &v) in dash.intervals().iter().enumerate() {
            if offset > v || (offset == v && v != 0.) {
                offset -= v;
            } else {
                if i % 2 == 1 {
                    initial_gap = Some(f64::from(v - offset));
                }
                break;
            }
        }
        Ok(Self {
            contours,
            pattern: tiny_skia::StrokeDash::new(dash.intervals().to_vec(), dash.phase())
                .ok_or(Error::Dash("invalid or excessive path expansion"))?,
            period: f64::from(dash.period()),
            intervals: dash.intervals().len(),
            min_positive: dash
                .intervals()
                .iter()
                .copied()
                .filter(|v| *v > 0.)
                .map(f64::from)
                .fold(f64::INFINITY, f64::min),
            initial_gap,
            only_dots: dash.intervals().iter().step_by(2).all(|v| *v == 0.),
        })
    }

    /// Expand once at the full-page resolution, before allocating any raster
    /// target. Ordinary widths also prepare the final stroke outline here.
    /// No tile can restart the pattern or conceal a failed dash expansion.
    pub(super) fn expanded(
        &self,
        stroke: &Stroke,
        ts: Transform,
        work: &mut usize,
    ) -> Result<Option<DashDraw>, Error> {
        // Keep local stroker arithmetic bounded even if a tiny group transform
        // could make a huge local width fit in the device-space limits.
        if stroke.width * stroke.miter_limit > 1_048_576. {
            return Err(Error::Dash("local stroke width exceeds geometry limit"));
        }
        let resolution = tiny_skia::PathStroker::compute_resolution_scale(&ts);
        // Match the pinned tiny-skia 0.12 antialiased hairline threshold:
        // fast_len(width * basis axis) = max + min/2, independent of translation.
        // In that case retain the expanded centerline, with dash=None, to
        // preserve coverage modulation instead of filling a thin outline.
        let fast_len = |a: f32, b: f32| {
            let x = (a * stroke.width).abs();
            let y = (b * stroke.width).abs();
            x.max(y) + x.min(y) * 0.5
        };
        let hairline = fast_len(ts.sx, ts.ky) <= 1. && fast_len(ts.kx, ts.sy) <= 1.;
        let mut result = PathBuilder::new();
        for contour in &self.contours {
            let len = contour.length;
            // At least several representable f32 steps for each positive interval.
            if len > self.min_positive * 1_048_576. {
                return Err(Error::Dash("invalid or excessive path expansion"));
            }
            let cycles = (len / self.period).ceil() as usize;
            let steps = cycles
                .checked_add(2)
                .and_then(|n| n.checked_mul(self.intervals))
                .ok_or(Error::Dash("invalid or excessive path expansion"))?;
            // Reserve multiple units for each predicted transition before any
            // backend expansion; actual output verbs are charged as well.
            charge(
                work,
                steps
                    .checked_mul(4)
                    .ok_or(Error::Dash("complexity budget exceeded"))?,
                MAX_DASH_WORK,
            )?;
            charge(work, contour.path.len(), MAX_DASH_WORK)?;
            // tiny-skia recursively halves curves with 0.5/resolution tolerance.
            // A subdivided control polygon shrinks at least geometrically in
            // its maximum edge; budget a conservative power-of-two leaf count.
            // Refuse giant coordinates whose f32 rounding could dominate it.
            let tolerance = 0.5 / f64::from(resolution);
            if !contour.curves.is_empty()
                && contour.magnitude * f64::from(f32::EPSILON) * 32. >= tolerance * 0.5
            {
                return Err(Error::Dash("invalid or excessive path expansion"));
            }
            for &curve_len in &contour.curves {
                let leaves = (curve_len * 4. / tolerance).ceil().max(1.);
                if leaves > MAX_DASH_WORK as f64 {
                    return Err(Error::Dash("invalid or excessive path expansion"));
                }
                charge(work, (leaves as usize).next_power_of_two(), MAX_DASH_WORK)?;
            }
            if self.only_dots && stroke.line_cap == tiny_skia::LineCap::Butt {
                // A zero-length on interval with a butt cap has no ink.
                continue;
            }
            let Some(dashed) = contour.path.dash(&self.pattern, resolution) else {
                // None is also the backend's legitimate result for a contour
                // entirely in the starting gap. Prove it, rather than swallowing
                // an expansion error. Curves use the hull-length upper
                // bound with margin for repeated f32 measurement/addition;
                // if this cannot prove emptiness, report an error.
                let blank = self.initial_gap.is_some_and(|gap| {
                    contour
                        .linear_length
                        .map_or(len * 1.05 < gap, |l| f64::from(l) <= gap)
                });
                if blank {
                    continue;
                }
                return Err(Error::Dash("backend dash expansion failed"));
            };
            charge(work, dashed.len(), MAX_DASH_WORK)?;
            if hairline {
                // A backend hairline uses the validated path directly. The
                // stroke has no dash metadata and cannot redo expansion.
                result.push_path(&dashed);
                continue;
            }
            // Also check the actual outline: stroke_path otherwise logs an
            // internal failure and returns without an error. Fill the prepared
            // outline in each cell.
            let Some(outline) = dashed.stroke(stroke, resolution) else {
                // For mixed patterns a contour can contain only zero-length on
                // segments. Butt caps make those invisible, other failures
                // must be reported.
                let mut start = tiny_skia::Point::from_xy(0., 0.);
                let all_points = dashed.segments().all(|seg| match seg {
                    tiny_skia::PathSegment::MoveTo(p) => {
                        start = p;
                        true
                    }
                    tiny_skia::PathSegment::LineTo(p) => p == start,
                    _ => false,
                });
                if stroke.line_cap == tiny_skia::LineCap::Butt && all_points {
                    continue;
                }
                return Err(Error::Dash("backend stroke expansion failed"));
            };
            charge(work, outline.len(), MAX_DASH_WORK)?;
            result.push_path(&outline);
        }
        if result.is_empty() {
            Ok(None)
        } else {
            result
                .finish()
                .map(|s| {
                    Some(if hairline {
                        DashDraw::Hairline(s)
                    } else {
                        DashDraw::Outline(s)
                    })
                })
                .ok_or(Error::Dash("invalid prepared dash geometry"))
        }
    }
}
