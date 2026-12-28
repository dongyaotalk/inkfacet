use crate::{
    Error,
    import::{Builder, Location},
};
use inkfacet_scene::{
    Affine, Cap, Color, Dash, Gradient as SceneGradient, GradientKind, GradientStop, Item, Join,
    Path, Rule, Segment, StrokeStyle,
};
use typst::{
    layout::{Point, Ratio, Size, Transform},
    visualize::{
        Color as TypstColor, ColorSpace, Curve, CurveItem, FillRule, Geometry, Gradient,
        GradientStop as TypstStop, LineCap, LineJoin, Paint, ProcessColorSpace, RatioOrAngle,
        RelativeTo, Shape,
    },
};

pub fn size(s: Size) -> (f32, f32) {
    (s.x.to_pt() as f32, s.y.to_pt() as f32)
}
pub fn point(p: Point) -> (f32, f32) {
    (p.x.to_pt() as f32, p.y.to_pt() as f32)
}

pub fn solid(p: &Paint, at: &Location) -> Result<Color, Error> {
    match p {
        Paint::Solid(typst::visualize::Color::Process(c)) => {
            let (r, g, b, a) = c.to_rgb().into_format::<u8, u8>().into_components();
            Ok([r, g, b, a])
        }
        Paint::Solid(_) => Err(at.unsupported("spot color")),
        Paint::Gradient(_) => Err(at.unsupported("gradient")),
        Paint::Tiling(_) => Err(at.unsupported("tiling")),
    }
}

/// Nearest hard frame: a local frame maps into its containing hard frame.
/// Soft groups preserve that container; hard groups reset size and map.
#[derive(Clone, Copy)]
pub(super) struct Container {
    size: Size,
    to_parent: Transform,
}
impl Container {
    pub fn new(size: Size) -> Self {
        Self {
            size,
            to_parent: Transform::identity(),
        }
    }
    pub fn child(self, transform: Transform) -> Self {
        Self {
            to_parent: self.to_parent.pre_concat(transform),
            ..self
        }
    }
}

fn rgba(color: &TypstColor, at: &Location) -> Result<[f32; 4], Error> {
    let TypstColor::Process(c) = color else {
        return Err(at.unsupported("spot-color gradient"));
    };
    let (r, g, b, a) = c.to_rgb().into_components();
    let color = [r, g, b, a];
    if color.iter().all(|&v| (0. ..=1.).contains(&v)) {
        Ok(color)
    } else {
        Err(at.unsupported("invalid gradient color"))
    }
}

fn normalized_stops(
    g: &Gradient,
    space: &ColorSpace,
    at: &Location,
) -> Result<Vec<GradientStop>, Error> {
    use ProcessColorSpace::{Oklab, Srgb};
    let space = match space {
        ColorSpace::Process(space @ (Srgb | Oklab)) => space,
        ColorSpace::Spot(_) => return Err(at.unsupported("spot-color gradient")),
        _ => return Err(at.unsupported("gradient mixing space")),
    };
    let input = g.stops_ref();
    if !(2..=SceneGradient::MAX_STOPS).contains(&input.len())
        || input.windows(2).any(|w| w[1].1.get() <= w[0].1.get())
    {
        return Err(at.unsupported("discontinuous or excessive gradient stops"));
    }
    if input
        .iter()
        .any(|(c, r)| !matches!(c, TypstColor::Process(_)) || !(0. ..=1.).contains(&r.get()))
        || input.first().unwrap().1.get() != 0.
        || input.last().unwrap().1.get() != 1.
    {
        return Err(at.unsupported("invalid or spot-color gradient stops"));
    }
    let mut out = Vec::new();
    let mut push = |c: &TypstColor, r: Ratio| -> Result<(), Error> {
        if out.len() == SceneGradient::MAX_STOPS {
            return Err(at.unsupported("gradient subdivision stop budget"));
        }
        out.push(GradientStop {
            rgba: rgba(c, at)?,
            offset: r.get() as f32,
        });
        Ok(())
    };
    push(&input[0].0, input[0].1)?;
    for w in input.windows(2) {
        if *space == Oklab {
            let a = TypstStop::new(w[0].0.clone(), w[0].1);
            let b = TypstStop::new(w[1].0.clone(), w[1].1);
            for (color, offset) in g.generate_intermediate_stops_for_rgb_interpolation(&a, &b) {
                push(&color, offset)?;
            }
        }
        push(&w[1].0, w[1].1)?;
    }
    // The upstream generator bounds midpoint premultiplied RGB deviation.
    // Recheck quarter/midpoint samples including alpha after f32 conversion.
    // This is a sampled approximation gate, not a proof for every t.
    if *space == Oklab {
        for w in out.windows(2) {
            for f in [0.25_f32, 0.5, 0.75] {
                let t = w[0].offset + (w[1].offset - w[0].offset) * f;
                let exact = rgba(&g.sample(RatioOrAngle::Ratio(Ratio::new(f64::from(t)))), at)?;
                let mix: [f32; 4] =
                    std::array::from_fn(|i| w[0].rgba[i] * (1. - f) + w[1].rgba[i] * f);
                if (exact[3] - mix[3]).abs() > 2. / 255.
                    || (0..3).any(|i| (exact[i] * exact[3] - mix[i] * mix[3]).abs() > 2. / 255.)
                {
                    return Err(at.unsupported("gradient color approximation exceeds tolerance"));
                }
            }
        }
    }
    Ok(out)
}

fn affine(ts: Transform) -> Affine {
    Affine([
        ts.sx.get() as f32,
        ts.ky.get() as f32,
        ts.kx.get() as f32,
        ts.sy.get() as f32,
        ts.tx.to_pt() as f32,
        ts.ty.to_pt() as f32,
    ])
}

impl Builder {
    fn gradient(
        &mut self,
        g: &Gradient,
        s: &Shape,
        pos: Point,
        container: Container,
        at: &Location,
    ) -> Result<SceneGradient, Error> {
        if !g.anti_alias() {
            return Err(at.unsupported("sharp gradient"));
        }
        let space = match g {
            Gradient::Linear(x) => &x.space,
            Gradient::Radial(x) => &x.space,
            Gradient::Conic(_) => return Err(at.unsupported("conic gradient")),
        };
        let (dimensions, transform) = match g.unwrap_relative(false) {
            RelativeTo::Self_ => {
                let bbox = s.bbox(false);
                let mut origin = pos + bbox.min;
                let dims = bbox.size();
                let mut sx = dims.x.to_pt();
                let mut sy = dims.y.to_pt();
                // Typst's rectangle geometry mirrors negative dimensions.
                // Use a signed map from its actual start corner.
                if let Geometry::Rect(rect) = s.geometry {
                    if rect.x.to_pt() < 0. {
                        origin.x = pos.x;
                        sx = -sx;
                    }
                    if rect.y.to_pt() < 0. {
                        origin.y = pos.y;
                        sy = -sy;
                    }
                }
                (
                    dims,
                    Transform::translate(origin.x, origin.y)
                        .pre_concat(Transform::scale(Ratio::new(sx), Ratio::new(sy))),
                )
            }
            RelativeTo::Parent => {
                let dims = container.size;
                let p = container.to_parent;
                let det = p.sx.get() * p.sy.get() - p.kx.get() * p.ky.get();
                if !det.is_finite() || det == 0. {
                    return Err(at.unsupported("invalid gradient parent transform"));
                }
                let inverse = p
                    .invert()
                    .ok_or_else(|| at.unsupported("invalid gradient parent transform"))?;
                (
                    dims,
                    inverse.pre_concat(Transform::scale(
                        Ratio::new(dims.x.to_pt()),
                        Ratio::new(dims.y.to_pt()),
                    )),
                )
            }
        };
        let (w, h) = (dimensions.x.to_pt(), dimensions.y.to_pt());
        if !(w > 0. && h > 0. && w.is_finite() && h.is_finite()) {
            return Err(at.unsupported("degenerate gradient container"));
        }
        let kind = match g {
            Gradient::Linear(linear) => {
                // Typst sample_at projects normalized x/y along the
                // aspect-corrected angle, normalized by |cos|+|sin|.
                let angle = Gradient::correct_aspect_ratio(linear.angle, Ratio::new(w / h));
                let (cos, sin) = (angle.cos(), angle.sin());
                let start = (
                    if cos < 0. { 1. } else { 0. },
                    if sin < 0. { 1. } else { 0. },
                );
                let factor = cos.abs() + sin.abs();
                GradientKind::Linear {
                    start: (start.0 as f32, start.1 as f32),
                    end: (
                        (start.0 + cos * factor) as f32,
                        (start.1 + sin * factor) as f32,
                    ),
                }
            }
            Gradient::Radial(r) => {
                let center = (r.center.x.get() as f32, r.center.y.get() as f32);
                let focus = (r.focal_center.x.get() as f32, r.focal_center.y.get() as f32);
                let fr = r.focal_radius.get() as f32;
                // Typst's raster sampler uses ray distance from the focal
                // center. The backend two-circle equation agrees for a point
                // focus and for concentric circles, not general offset disks.
                if r.focal_center != r.center && r.focal_radius.get() != 0. {
                    return Err(at.unsupported("offset radial focal disk"));
                }
                GradientKind::Radial {
                    focus,
                    focal_radius: fr,
                    center,
                    radius: r.radius.get() as f32,
                }
            }
            Gradient::Conic(_) => unreachable!(),
        };
        let stops = normalized_stops(g, space, at)?;
        let gradient = SceneGradient {
            kind,
            transform: affine(transform),
            stops,
        };
        gradient
            .validate()
            .map_err(|e| at.error(crate::Problem::Invalid(e.to_string())))?;
        at.charge(
            "gradient stops",
            &mut self.gradient_stops,
            gradient.stop_count(),
            SceneGradient::MAX_PAGE_STOPS,
        )?;
        let bytes = gradient
            .stop_count()
            .checked_mul(std::mem::size_of::<GradientStop>())
            .ok_or_else(|| at.unsupported("gradient stop storage overflow"))?;
        at.charge(
            "resource bytes",
            &mut self.counts.resource_bytes,
            bytes,
            self.limits.resource_bytes,
        )?;
        Ok(gradient)
    }

    pub fn curve(
        &mut self,
        c: &Curve,
        origin: Point,
        rule: Rule,
        at: &Location,
    ) -> Result<Path, Error> {
        at.charge(
            "segments",
            &mut self.counts.segments,
            c.0.len(),
            self.limits.segments,
        )?;
        let xy = |p| point(origin + p);
        let segments =
            c.0.iter()
                .map(|s| match *s {
                    CurveItem::Move(p) => Segment::Move(xy(p)),
                    CurveItem::Line(p) => Segment::Line(xy(p)),
                    CurveItem::Cubic(p, q, r) => Segment::Cubic(xy(p), xy(q), xy(r)),
                    CurveItem::Close => Segment::Close,
                })
                .collect();
        Ok(Path::Curve { segments, rule })
    }

    pub fn shape(
        &mut self,
        s: &Shape,
        pos: Point,
        container: Container,
        at: &Location,
        out: &mut Vec<Item>,
    ) -> Result<(), Error> {
        self.counts.shapes += 1;
        let rule = match s.fill_rule {
            FillRule::NonZero => Rule::NonZero,
            FillRule::EvenOdd => Rule::EvenOdd,
        };
        let path = match &s.geometry {
            Geometry::Rect(size) => self.curve(&Curve::rect(*size), pos, rule, at)?,
            Geometry::Curve(c) => self.curve(c, pos, rule, at)?,
            Geometry::Line(delta) => {
                at.charge(
                    "segments",
                    &mut self.counts.segments,
                    2,
                    self.limits.segments,
                )?;
                Path::Polyline {
                    points: vec![point(pos), point(pos + *delta)],
                    closed: false,
                }
            }
        };
        let stroke = s.stroke.as_ref().filter(|v| v.thickness.to_pt() != 0.);
        if let Some(fill) = &s.fill {
            let fill_item = |shape, this: &mut Self| -> Result<Item, Error> {
                match fill {
                    Paint::Gradient(g) => Ok(Item::GradientFill(
                        shape,
                        this.gradient(g, s, pos, container, at)?,
                    )),
                    _ => Ok(Item::Fill(shape, solid(fill, at)?)),
                }
            };
            if stroke.is_none() {
                out.push(fill_item(path, self)?);
                return Ok(());
            }
            out.push(fill_item(path.clone(), self)?);
        }
        if let Some(stroke) = stroke {
            let cap = match stroke.cap {
                LineCap::Butt => Cap::Butt,
                LineCap::Square => Cap::Square,
                LineCap::Round => Cap::Round,
            };
            let join = match stroke.join {
                LineJoin::Miter => Join::Miter,
                LineJoin::Bevel => Join::Bevel,
                LineJoin::Round => Join::Round,
            };
            let style = StrokeStyle {
                cap,
                join,
                width: stroke.thickness.to_pt() as f32,
                miter_limit: stroke.miter_limit.get() as f32,
            };
            if matches!(stroke.paint, Paint::Gradient(_)) {
                return Err(at.unsupported("stroke gradient"));
            }
            let color = solid(&stroke.paint, at)?;
            if let Some(dash) = &stroke.dash {
                // Bound input before allocating a second copy of Typst's array.
                if dash.array.len() > Dash::MAX_INTERVALS {
                    return Err(at.unsupported("dash interval count"));
                }
                let lengths: Vec<_> = dash.array.iter().map(|v| v.to_pt() as f32).collect();
                let dash = Dash::new(&lengths, dash.phase.to_pt() as f32)
                    .map_err(|_| at.unsupported("invalid or excessive dash pattern"))?;
                out.push(Item::DashedStroke(path, color, style, dash));
            } else {
                out.push(Item::StyledStroke(path, color, style));
            }
        }
        Ok(())
    }
}
