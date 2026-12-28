//! Copy one complete physical page. All upstream handles stay in this module.
use crate::{Document, Error, geometry::Container};
use inkfacet_scene::{self as scene, Affine, Item, PageScene, Rule};
use std::collections::HashMap;
use typst::{
    foundations::Bytes,
    layout::{Frame, FrameItem, FrameKind, Point, Transform},
    text::{Font, TextItem},
};

#[derive(Clone, Copy, Debug)]
pub struct ImportLimits {
    pub items: usize,
    pub glyphs: usize,
    pub segments: usize,
    pub resource_bytes: usize,
    pub depth: usize,
}
impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            items: 100_000,
            glyphs: 500_000,
            segments: 1_000_000,
            resource_bytes: 128 << 20,
            depth: 32,
        }
    }
}

#[derive(Default, Debug)]
pub struct Counts {
    pub items: usize,
    pub groups: usize,
    pub clips: usize,
    pub text_runs: usize,
    pub glyphs: usize,
    pub shapes: usize,
    pub images: usize,
    pub links: usize,
    pub tags: usize,
    pub segments: usize,
    pub resource_bytes: usize,
}

pub struct Imported {
    pub scene: PageScene,
    pub counts: Counts,
}

#[derive(Debug)]
pub enum Problem {
    Unsupported(&'static str),
    Invalid(String),
    Limit {
        kind: &'static str,
        requested: usize,
        limit: usize,
    },
}

pub(super) struct Location {
    page: usize,
    path: String,
}
impl Location {
    pub fn error(&self, problem: Problem) -> Error {
        Error::Import {
            page: self.page,
            path: self.path.clone(),
            problem,
        }
    }
    pub fn unsupported(&self, what: &'static str) -> Error {
        self.error(Problem::Unsupported(what))
    }
    pub fn charge(
        &self,
        kind: &'static str,
        used: &mut usize,
        amount: usize,
        limit: usize,
    ) -> Result<(), Error> {
        let n = used.checked_add(amount);
        if n.is_none_or(|n| n > limit) {
            return Err(self.error(Problem::Limit {
                kind,
                requested: n.unwrap_or(usize::MAX),
                limit,
            }));
        }
        *used += amount;
        Ok(())
    }
}

pub(super) struct Builder {
    pub counts: Counts,
    pub limits: ImportLimits,
    pub scene: PageScene,
    fonts: HashMap<Font, usize>,
    pub images: HashMap<Bytes, usize>,
    pub gradient_stops: usize,
}

impl Document {
    /// Import a one-based physical page, preserving the original paint sequence.
    pub fn import(&self, physical: usize, limits: ImportLimits) -> Result<Imported, Error> {
        let page = self.page(physical)?;
        let root = Location {
            page: physical,
            path: "page".into(),
        };
        let background = match page.fill_or_white() {
            Some(typst::visualize::Paint::Gradient(_)) => {
                return Err(root.unsupported("page background gradient"));
            }
            Some(p) => crate::geometry::solid(&p, &root)?,
            None => [0; 4],
        };
        let mut b = Builder {
            scene: PageScene {
                size: crate::geometry::size(page.frame.size()),
                background,
                items: vec![],
                fonts: vec![],
                images: vec![],
            },
            limits,
            counts: Counts::default(),
            fonts: HashMap::new(),
            images: HashMap::new(),
            gradient_stops: 0,
        };
        b.scene.items = b.walk(&page.frame, &root, 0, 0, Container::new(page.frame.size()))?;
        b.scene
            .validate()
            .map_err(|e| root.error(Problem::Invalid(e.to_string())))?;
        Ok(Imported {
            scene: b.scene,
            counts: b.counts,
        })
    }
}

impl Builder {
    fn walk(
        &mut self,
        frame: &Frame,
        parent: &Location,
        depth: usize,
        clips: usize,
        container: Container,
    ) -> Result<Vec<Item>, Error> {
        let mut out = Vec::new();
        for (i, (pos, item)) in frame.items().enumerate() {
            let at = Location {
                page: parent.page,
                path: format!("{}/{}", parent.path, i),
            };
            at.charge("items", &mut self.counts.items, 1, self.limits.items)?;
            match item {
                FrameItem::Group(g) => {
                    let limit = self.limits.depth.min(32);
                    if depth >= limit {
                        return Err(at.error(Problem::Limit {
                            kind: "group depth",
                            requested: depth + 1,
                            limit,
                        }));
                    }
                    self.counts.groups += 1;
                    let t = g.transform;
                    let transform = Affine([
                        t.sx.get() as f32,
                        t.ky.get() as f32,
                        t.kx.get() as f32,
                        t.sy.get() as f32,
                        (pos.x + t.tx).to_pt() as f32,
                        (pos.y + t.ty).to_pt() as f32,
                    ]);
                    let child_container = match g.frame.kind() {
                        FrameKind::Hard => Container::new(g.frame.size()),
                        FrameKind::Soft => {
                            container.child(Transform::translate(pos.x, pos.y).pre_concat(t))
                        }
                    };
                    let items = if let Some(clip) = &g.clip {
                        if clips >= 8 {
                            return Err(at.error(Problem::Limit {
                                kind: "clip depth",
                                requested: clips + 1,
                                limit: 8,
                            }));
                        }
                        self.counts.clips += 1;
                        let path = self.curve(clip, Point::zero(), Rule::NonZero, &at)?;
                        vec![Item::Clip(
                            path,
                            self.walk(&g.frame, &at, depth + 1, clips + 1, child_container)?,
                        )]
                    } else {
                        self.walk(&g.frame, &at, depth + 1, clips, child_container)?
                    };
                    out.push(Item::Group { transform, items });
                }
                FrameItem::Text(t) => out.push(self.text(t, *pos, &at)?),
                FrameItem::Shape(s, _) => self.shape(s, *pos, container, &at, &mut out)?,
                FrameItem::Image(img, dimensions, _) => {
                    out.push(self.image(img, *pos, *dimensions, &at)?)
                }
                FrameItem::Link(..) => self.counts.links += 1,
                FrameItem::Tag(_) => self.counts.tags += 1,
            }
        }
        Ok(out)
    }

    fn text(&mut self, t: &TextItem, pos: Point, at: &Location) -> Result<Item, Error> {
        self.counts.text_runs += 1;
        at.charge(
            "glyphs",
            &mut self.counts.glyphs,
            t.glyphs.len(),
            self.limits.glyphs,
        )?;
        if t.stroke.is_some() {
            return Err(at.unsupported("text stroke"));
        }
        if matches!(t.fill, typst::visualize::Paint::Gradient(_)) {
            return Err(at.unsupported("text gradient"));
        }
        let color = crate::geometry::solid(&t.fill, at)?;
        let face = t.font.ttf();
        let source = t.font.font();
        let font = if let Some(&id) = self.fonts.get(source) {
            id
        } else {
            if face.is_variable() {
                return Err(at.unsupported("variable font"));
            }
            let tables = face.tables();
            if face.raw_face().table_records.into_iter().any(|record| {
                matches!(
                    &record.tag.0.to_be_bytes(),
                    b"COLR" | b"SVG " | b"sbix" | b"CBDT" | b"EBDT" | b"bdat"
                )
            }) {
                return Err(at.unsupported("color, SVG or bitmap font"));
            }
            if tables.cff.is_none() && tables.glyf.is_none() {
                return Err(at.unsupported("font without static outlines"));
            }
            let bytes = source.data().as_slice();
            at.charge(
                "resource bytes",
                &mut self.counts.resource_bytes,
                bytes.len(),
                self.limits.resource_bytes,
            )?;
            let id = self.scene.fonts.len();
            self.scene.fonts.push(scene::Font {
                index: source.index(),
                bytes: bytes.to_vec(),
            });
            self.fonts.insert(source.clone(), id);
            id
        };
        let mut pen = pos;
        let mut glyphs = Vec::with_capacity(t.glyphs.len());
        for (i, g) in t.glyphs.iter().enumerate() {
            if g.id == 0 || g.id >= face.number_of_glyphs() {
                return Err(at.error(Problem::Invalid(format!(
                    "missing glyph {i} (id {}, font {font})",
                    g.id
                ))));
            }
            let x = pen.x + g.x_offset.at(t.size);
            let y = pen.y - g.y_offset.at(t.size);
            glyphs.push(scene::Glyph {
                id: g.id,
                baseline: (x.to_pt() as f32, y.to_pt() as f32),
            });
            pen.x += g.x_advance.at(t.size);
            pen.y -= g.y_advance.at(t.size);
        }
        Ok(Item::Glyphs {
            font,
            size: t.size.to_pt() as f32,
            color,
            glyphs,
        })
    }
}

#[cfg(test)]
mod gradient_negative_rect {
    use super::*;
    use typst::{
        foundations::Smart,
        layout::{Abs, Angle, Ratio, Size},
        visualize::{
            Color, ColorSpace, Geometry, Gradient, LinearGradient, Paint, ProcessColorSpace,
            RelativeTo,
        },
    };
    #[test]
    fn resolved_negative_rect_mirrors_self_gradient_from_original_corner() {
        let mut b = Builder {
            counts: Counts::default(),
            limits: ImportLimits::default(),
            scene: PageScene {
                size: (120., 80.),
                background: [255; 4],
                items: vec![],
                fonts: vec![],
                images: vec![],
            },
            fonts: HashMap::new(),
            images: HashMap::new(),
            gradient_stops: 0,
        };
        let g = Gradient::Linear(std::sync::Arc::new(LinearGradient {
            stops: vec![(Color::BLACK, Ratio::zero()), (Color::WHITE, Ratio::one())],
            angle: Angle::zero(),
            space: ColorSpace::Process(ProcessColorSpace::Srgb),
            relative: Smart::Custom(RelativeTo::Self_),
            anti_alias: true,
        }));
        let shape =
            Geometry::Rect(Size::new(Abs::pt(-80.), Abs::pt(40.))).filled(Paint::Gradient(g));
        let mut items = vec![];
        b.shape(
            &shape,
            Point::new(Abs::pt(100.), Abs::pt(20.)),
            Container::new(Size::new(Abs::pt(120.), Abs::pt(80.))),
            &Location {
                page: 1,
                path: "raw rect".into(),
            },
            &mut items,
        )
        .unwrap();
        let Item::GradientFill(_, mapped) = &items[0] else {
            panic!("gradient lost");
        };
        assert_eq!(mapped.transform.0, [-80., 0., 0., 40., 100., 20.]);
        b.scene.items = items;
        let page = inkfacet_render_cpu::PreparedPage::new(&b.scene).unwrap();
        for scale in [1.25, 2.] {
            let r = page
                .render(scene::Request {
                    scale,
                    ..Default::default()
                })
                .unwrap();
            let at = |x: f32| {
                r.pixels().as_chunks::<4>().0
                    [(40. * scale) as usize * r.size().0 as usize + (x * scale) as usize][0]
            };
            assert!(at(80.).abs_diff(64) <= 3);
            assert!(at(40.).abs_diff(191) <= 3);
        }
    }
}
