use crate::{
    Error,
    import::{Builder, Location},
};
use inkfacet_scene::{Cap, Color, Dash, Item, Join, Path, Rule, Segment, StrokeStyle};
use typst::{
    layout::{Point, Size},
    visualize::{Curve, CurveItem, FillRule, Geometry, LineCap, LineJoin, Paint, Shape},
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

impl Builder {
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
            let color = solid(fill, at)?;
            if stroke.is_none() {
                out.push(Item::Fill(path, color));
                return Ok(());
            }
            out.push(Item::Fill(path.clone(), color));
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
