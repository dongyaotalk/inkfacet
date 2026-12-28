//! Per-request bounds in full-page pixels. Keep the original paint order.
//! Each entry spans a subtree, so a skipped group skips its entire index range.
use super::*;

#[derive(Clone, Copy)]
struct Entry {
    rect: tiny_skia::Rect,
    end: usize,
}

#[derive(Default)]
pub(super) struct Index(Vec<Entry>, Vec<Option<prepare::DashDraw>>);

pub(super) fn enabled(items: &[Command], parent_indexed: bool) -> bool {
    parent_indexed || items.len() >= 32
}

impl Index {
    pub fn checked(items: &[Command], scale: Transform) -> Result<Self, Error> {
        let mut index = Self::default();
        index.visit(items, scale, 0., false, &mut 0)?;
        Ok(index)
    }

    fn visit(
        &mut self,
        items: &[Command],
        ts: Transform,
        error: f32,
        parent_indexed: bool,
        dash_work: &mut usize,
    ) -> Result<Option<tiny_skia::Rect>, Error> {
        // Small lists already have cheap sequential traversal. A long list
        // indexes all descendants to skip entire groups, including their masks.
        let indexed = enabled(items, parent_indexed);
        let mut combined: Option<tiny_skia::Rect> = None;
        for item in items {
            let start = self.0.len();
            if indexed {
                self.0.push(Entry {
                    rect: tiny_skia::Rect::from_xywh(0., 0., 0., 0.).unwrap(),
                    end: 0,
                });
            }
            let mut pad = 0.;
            let mut rounding = error;
            let rect = match item {
                Command::Group(local, children) => {
                    let t = ts.pre_concat(*local);
                    let det = t.sx * t.sy - t.kx * t.ky;
                    if !t.is_valid() || !det.is_finite() || det == 0. {
                        return Err(Error::Geometry);
                    }
                    let child = self.visit(children, t, error + slack(t), indexed, dash_work)?;
                    if !indexed {
                        continue;
                    }
                    child.unwrap_or(self.0[start].rect)
                }
                Command::Fill(shape, _, placement, _) => {
                    let t = ts.pre_concat(*placement);
                    rounding += slack(t);
                    bounds(shape, t)?
                }
                Command::GradientFill(command) => {
                    // The full-page shader map will receive only an integer
                    // tile-origin translation at draw time.
                    let inverse =
                        prepare::checked_gradient_transform(ts.pre_concat(command.transform))?;
                    let rect = bounds(&command.shape, ts)?;
                    // Ensure both the forward and inverse mappings of the
                    // potentially sampled shape remain representable.
                    // A visible cell's origin is at most one grid tile plus
                    // gutters from the shape. Include a conservative margin
                    // so the inverse translation is safe after origin removal.
                    let cell_bounds = tiny_skia::Rect::from_ltrb(
                        rect.left() - 512.,
                        rect.top() - 512.,
                        rect.right() + 512.,
                        rect.bottom() + 512.,
                    )
                    .ok_or(Error::Gradient("invalid shader sample bounds"))?;
                    let mapped = cell_bounds
                        .transform(inverse)
                        .ok_or(Error::Gradient("invalid shader sample bounds"))?;
                    if [mapped.left(), mapped.right(), mapped.top(), mapped.bottom()]
                        .into_iter()
                        .any(|v| !v.is_finite() || v.abs() > inkfacet_scene::Gradient::MAX_COORD)
                    {
                        return Err(Error::Gradient("excessive shader sample bounds"));
                    }
                    rounding += slack(ts);
                    rect
                }
                Command::Glyph(glyph) => {
                    let t = ts.pre_concat(glyph.placement);
                    rounding += slack(t);
                    bounds(&glyph.shape, t)?
                }
                Command::DashedStroke(command) => {
                    let (sx, sy) = ts.get_scale();
                    let extent = command.stroke.width * sx.max(sy) * command.stroke.miter_limit;
                    if !extent.is_finite() || extent > 16777216. {
                        return Err(Error::Geometry);
                    }
                    pad = extent * 2.;
                    let original = bounds(&command.original, ts)?;
                    let expanded = command.path.expanded(&command.stroke, ts, dash_work)?;
                    let rect = if let Some(ref draw) = expanded {
                        original
                            .join(&bounds(draw.shape(), ts)?)
                            .ok_or(Error::Geometry)?
                    } else {
                        original
                    };
                    // Traversal order is fixed; IDs are assigned in preparation order.
                    if command.id != self.1.len() {
                        return Err(Error::Geometry);
                    }
                    self.1.push(expanded);
                    rect
                }
                Command::Stroke(shape, _, style) => {
                    let (sx, sy) = ts.get_scale();
                    let extent = style.width * sx.max(sy) * style.miter_limit;
                    if !extent.is_finite() || extent > 16777216. {
                        return Err(Error::Geometry);
                    }
                    // Cover joins, square caps and backend hairline expansion.
                    pad = extent * 2.;
                    bounds(shape, ts)?
                }
                Command::Clip(shape, _, children) => {
                    self.visit(children, ts, error, indexed, dash_work)?;
                    bounds(shape, ts)?
                }
                Command::Image(src, placement, _) => {
                    let t = ts.pre_concat(*placement);
                    if !t.is_valid() {
                        return Err(Error::Geometry);
                    }
                    rounding += slack(t);
                    tiny_skia::Rect::from_xywh(0., 0., src.width() as f32, src.height() as f32)
                        .and_then(|b| b.transform(t))
                        .ok_or(Error::Geometry)?
                }
            };
            let group = matches!(item, Command::Group(..));
            if !group
                && [rect.left(), rect.right(), rect.top(), rect.bottom()]
                    .iter()
                    .any(|x| x.abs() > 16777216.)
            {
                return Err(Error::Geometry);
            }
            if indexed {
                let r = if group {
                    rect
                } else {
                    let d = (pad + rounding + 3.).min(33554432.);
                    tiny_skia::Rect::from_ltrb(
                        rect.left() - d,
                        rect.top() - d,
                        rect.right() + d,
                        rect.bottom() + d,
                    )
                    .ok_or(Error::Geometry)?
                };
                self.0[start] = Entry {
                    rect: r,
                    end: self.0.len(),
                };
                combined = Some(if let Some(b) = combined {
                    b.join(&r).ok_or(Error::Geometry)?
                } else {
                    r
                });
            }
        }
        Ok(combined)
    }

    pub fn dash_draw(&self, id: usize) -> Option<&prepare::DashDraw> {
        self.1[id].as_ref()
    }

    pub fn cursor(&self, area: inkfacet_scene::Region) -> Cursor<'_> {
        Cursor {
            entries: &self.0,
            pos: 0,
            area,
        }
    }
}

// The tile origin is subtracted before local transforms. Allow translation
// roundoff at each level, including large cancelling translations.
fn slack(t: Transform) -> f32 {
    4. * f32::EPSILON * (t.tx.abs().max(t.ty.abs()) + 16777216.)
}

pub(super) struct Cursor<'a> {
    entries: &'a [Entry],
    pos: usize,
    area: inkfacet_scene::Region,
}

impl Cursor<'_> {
    pub fn skip(&mut self) -> bool {
        let entry = self.entries[self.pos];
        let b = entry.rect;
        let a = self.area;
        if b.right() < a.x as f32
            || b.bottom() < a.y as f32
            || b.left() > (a.x + a.width) as f32
            || b.top() > (a.y + a.height) as f32
        {
            self.pos = entry.end;
            true
        } else {
            self.pos += 1;
            false
        }
    }
}
