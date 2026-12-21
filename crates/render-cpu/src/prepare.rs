//! Resolve sources once. Compiled commands contain no borrows into a caller's scene.
use super::*;
use std::{collections::HashMap, sync::Arc};
use tiny_skia::Path as Shape;

pub(super) enum Command {
    Fill(Arc<Shape>, Color, Transform),
    Stroke(Shape, Color, f32),
    Clip(Shape, Vec<Command>),
    Image(Arc<Pixmap>, Transform),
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
}

impl Builder {
    fn compile(&mut self, page: &PageScene, items: &[Item]) -> Result<Vec<Command>, Error> {
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::Fill(shape, color) => out.push(Command::Fill(
                    Arc::new(path(shape)?),
                    *color,
                    Transform::identity(),
                )),
                Item::Stroke(shape, color, width) => {
                    out.push(Command::Stroke(path(shape)?, *color, *width))
                }
                Item::Clip(shape, items) => {
                    out.push(Command::Clip(path(shape)?, self.compile(page, items)?))
                }
                Item::Image {
                    image,
                    origin,
                    size,
                } => {
                    let pix = &self.pixels[self.images[*image]];
                    let placement = Transform::from_translate(origin.0, origin.1)
                        .pre_scale(size.0 / pix.width() as f32, size.1 / pix.height() as f32);
                    out.push(Command::Image(Arc::clone(pix), placement));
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
                    let location = LocationRef::default();
                    let metrics = face.metrics(Size::unscaled(), location);
                    if metrics.units_per_em == 0 {
                        return Err(Error::Font(*font));
                    }
                    let s = size / f32::from(metrics.units_per_em);
                    let outlines = face.outline_glyphs();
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
                                let glyph = outlines
                                    .get(GlyphId::new(u32::from(g.id)))
                                    .ok_or_else(error)?;
                                glyph
                                    .draw(
                                        DrawSettings::unhinted(Size::unscaled(), location),
                                        &mut builder,
                                    )
                                    .map_err(|_| error())?;
                                e.insert(Arc::new(builder.0.finish().ok_or_else(error)?))
                            }
                        };
                        let (x, y) = g.baseline;
                        let placement = Transform::from_translate(x, y).pre_scale(s, -s);
                        out.push(Command::Fill(Arc::clone(outline), *color, placement));
                    }
                }
            }
        }
        Ok(out)
    }
}
