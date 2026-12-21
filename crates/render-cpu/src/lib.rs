//! CPU drawing for trusted, in-memory scenes.
mod grid;
use inkfacet_scene::{Color, Error, Item, PageScene, Path, Point, Request};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use tiny_skia::{FillRule, Mask, Paint, PathBuilder, Pixmap, PixmapRef, Stroke, Transform};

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

/// Explicit CPU surfaces, excluding source resources and backend scratch memory.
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
    mut observe: impl FnMut(Surface, u32, u32),
) -> Result<Raster, Error> {
    let r = request.target(page.size)?;
    let full = Request {
        region: None,
        max_pixels: u64::MAX,
        ..request
    }
    .target(page.size)?;
    observe(Surface::Target, r.width, r.height);
    let mut target = Pixmap::new(r.width, r.height).ok_or(Error::Geometry)?;
    for cell in grid::cells(full, r) {
        let area = cell.surface;
        if area == r && r == full && r.width <= 256 && r.height <= 256 {
            draw_cell(&mut target, page, request, r, &mut observe)?;
        } else {
            observe(Surface::Tile, area.width, area.height);
            let mut tile = Pixmap::new(area.width, area.height).ok_or(Error::Geometry)?;
            draw_cell(&mut tile, page, request, area, &mut observe)?;
            cell.copy(&tile, &mut target, r);
        }
    }
    Ok(Raster(target))
}

fn draw_cell(
    canvas: &mut Pixmap,
    page: &PageScene,
    request: Request,
    r: inkfacet_scene::Region,
    observe: &mut impl FnMut(Surface, u32, u32),
) -> Result<(), Error> {
    let [red, green, blue, alpha] = page.background;
    canvas.fill(tiny_skia::Color::from_rgba8(red, green, blue, alpha));
    let transform = Transform::from_row(
        request.scale,
        0.0,
        0.0,
        request.scale,
        -(r.x as f32),
        -(r.y as f32),
    );
    draw(canvas, page, &page.items, transform, None, 0, observe)?;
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

fn path(input: &Path) -> Result<tiny_skia::Path, Error> {
    match input {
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

fn draw(
    canvas: &mut Pixmap,
    page: &PageScene,
    items: &[Item],
    transform: Transform,
    mask: Option<&Mask>,
    depth: u8,
    observe: &mut impl FnMut(Surface, u32, u32),
) -> Result<(), Error> {
    for item in items {
        match item {
            Item::Fill(shape, color) => canvas.fill_path(
                &path(shape)?,
                &paint(*color),
                FillRule::Winding,
                transform,
                mask,
            ),
            Item::Stroke(shape, color, width) => {
                if !width.is_finite() || *width <= 0.0 {
                    return Err(Error::Geometry);
                }
                let stroke = Stroke {
                    width: *width,
                    ..Default::default()
                };
                canvas.stroke_path(&path(shape)?, &paint(*color), &stroke, transform, mask);
            }
            Item::Clip(shape, children) => {
                if depth >= 8 {
                    return Err(Error::ClipDepth);
                }
                let clip = path(shape)?;
                observe(Surface::Mask, canvas.width(), canvas.height());
                let mut next = Mask::new(canvas.width(), canvas.height()).ok_or(Error::Geometry)?;
                next.fill_path(&clip, FillRule::Winding, true, transform);
                if let Some(parent) = mask {
                    for (dst, &src) in next.data_mut().iter_mut().zip(parent.data()) {
                        *dst = ((u16::from(*dst) * u16::from(src) + 127) / 255) as u8;
                    }
                }
                draw(
                    canvas,
                    page,
                    children,
                    transform,
                    Some(&next),
                    depth + 1,
                    observe,
                )?;
            }
            Item::Glyphs {
                font,
                size,
                color,
                glyphs,
            } => {
                let face = page
                    .fonts
                    .get(*font)
                    .and_then(|f| FontRef::from_index(&f.bytes, f.index).ok())
                    .ok_or(Error::Font(*font))?;
                if !size.is_finite() || *size <= 0.0 {
                    return Err(Error::Geometry);
                }
                let location = LocationRef::default();
                let metrics = face.metrics(Size::unscaled(), location);
                if metrics.units_per_em == 0 {
                    return Err(Error::Font(*font));
                }
                let s = size / f32::from(metrics.units_per_em);
                let outlines = face.outline_glyphs();
                for glyph in glyphs {
                    if !finite(glyph.baseline) {
                        return Err(Error::Geometry);
                    }
                    let error = || Error::Glyph {
                        font: *font,
                        id: glyph.id,
                    };
                    if glyph.id == 0 || u32::from(glyph.id) >= metrics.glyph_count {
                        return Err(error());
                    }
                    let mut builder = Outline(PathBuilder::new());
                    let entry = outlines
                        .get(GlyphId::new(u32::from(glyph.id)))
                        .ok_or_else(error)?;
                    let settings = DrawSettings::unhinted(Size::unscaled(), location);
                    entry.draw(settings, &mut builder).map_err(|_| error())?;
                    let outline = builder.0.finish().ok_or_else(error)?;
                    let (x, y) = glyph.baseline;
                    // The baseline is already in page coordinates. Only the font outline is Y-up.
                    let placement = transform.pre_translate(x, y).pre_scale(s, -s);
                    canvas.fill_path(&outline, &paint(*color), FillRule::Winding, placement, mask);
                }
            }
            Item::Image {
                image,
                origin,
                size,
            } => {
                let src = page.images.get(*image).ok_or(Error::Image(*image))?;
                if !finite(*origin) || !finite(*size) || size.0 <= 0.0 || size.1 <= 0.0 {
                    return Err(Error::Geometry);
                }
                let pixels = PixmapRef::from_bytes(&src.pixels, src.width, src.height)
                    .ok_or(Error::Image(*image))?;
                if (u64::from(src.width) * u64::from(src.height)).checked_mul(4)
                    != Some(src.pixels.len() as u64)
                    || src
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[..3].iter().any(|&v| v > p[3]))
                {
                    return Err(Error::Image(*image));
                }
                let ts = transform
                    .pre_translate(origin.0, origin.1)
                    .pre_scale(size.0 / src.width as f32, size.1 / src.height as f32);
                canvas.draw_pixmap(0, 0, pixels, &Default::default(), ts, mask);
            }
        }
    }
    Ok(())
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
