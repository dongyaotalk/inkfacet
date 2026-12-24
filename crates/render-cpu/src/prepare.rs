//! Resolve sources once. Compiled commands contain no borrows into a caller's scene.
use super::glyph::Cache;
use super::*;
use inkfacet_scene::{Affine, Cap, Join};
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
    Glyph(GlyphCommand),
    Stroke(Shape, Color, Stroke),
    Clip(Shape, FillRule, Vec<Command>),
    Image(Arc<Pixmap>, Transform, Sampling),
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
                    let stroke = Stroke {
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
                    };
                    out.push(Command::Stroke(path(shape)?, *color, stroke))
                }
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
