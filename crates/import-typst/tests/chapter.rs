use inkfacet_import_typst::{Document, Options, compile};
use inkfacet_render_cpu::{Limits, PreparedPage, Raster, Surface};
use inkfacet_scene::{Error, Item, Region, Request};
use std::path::Path;
use typst::layout::{Frame, FrameItem, Point};

fn book(name: &str) -> Document {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chapter");
    let doc = compile(
        &dir.join(name),
        &Options {
            font_dir: Some(dir),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    doc
}

fn quarters(page: &PreparedPage, scale: f32, w: u32, h: u32, x: u32, y: u32) -> Raster {
    let req = Request {
        scale,
        ..Default::default()
    };
    let full = page.render(req).unwrap();
    assert_eq!(full.size(), (w, h));
    let mut view = page.view(Default::default(), 2 << 20);
    for (left, width) in [(0, x), (x, w - x)] {
        for (top, height) in [(0, y), (y, h - y)] {
            let r = Region {
                x: left,
                y: top,
                width,
                height,
            };
            let tile = view
                .render(Request {
                    region: Some(r),
                    max_pixels: u64::from(width) * u64::from(height),
                    ..req
                })
                .unwrap();
            assert_eq!(tile.size(), (width, height));
            for (i, row) in tile.pixels().chunks_exact(width as usize * 4).enumerate() {
                let offset = ((top as usize + i) * w as usize + left as usize) * 4;
                assert!(
                    row == &full.pixels()[offset..offset + row.len()],
                    "seam at {left},{} scale {scale}",
                    top as usize + i
                );
            }
        }
    }
    full
}

// This flowing chapter uses translation-only groups. Compare every positioned
// glyph to Typst before dropping the document, including fraction components.
fn upstream(frame: &Frame, offset: Point, out: &mut Vec<(u16, f64, f64)>) {
    for (p, item) in frame.items() {
        let p = offset + *p;
        match item {
            FrameItem::Group(g) => {
                assert!(g.transform.is_identity());
                upstream(&g.frame, p, out);
            }
            FrameItem::Text(t) => {
                let mut pen = p;
                for g in &t.glyphs {
                    out.push((
                        g.id,
                        (pen.x + g.x_offset.at(t.size)).to_pt(),
                        (pen.y - g.y_offset.at(t.size)).to_pt(),
                    ));
                    pen.x += g.x_advance.at(t.size);
                    pen.y -= g.y_advance.at(t.size);
                }
            }
            _ => {}
        }
    }
}

fn verify(items: &[Item], x: f64, y: f64, expected: &mut impl Iterator<Item = (u16, f64, f64)>) {
    for item in items {
        match item {
            Item::Group { transform, items } => {
                let [a, b, c, d, tx, ty] = transform.0;
                assert_eq!([a, b, c, d], [1., 0., 0., 1.]);
                verify(items, x + f64::from(tx), y + f64::from(ty), expected);
            }
            Item::Glyphs { glyphs, .. } => {
                for g in glyphs {
                    let (id, bx, by) = expected.next().unwrap();
                    assert_eq!(g.id, id);
                    assert!((x + f64::from(g.baseline.0) - bx).abs() < 0.0001);
                    assert!((y + f64::from(g.baseline.1) - by).abs() < 0.0001);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn natural_pagination_and_fractional_views() {
    let doc = book("chapter.typ");
    assert_eq!(doc.pages(), 5);
    let mut pages = vec![];
    for n in 1..=doc.pages() {
        let mut source = vec![];
        upstream(&doc.page(n).unwrap().frame, Point::zero(), &mut source);
        let p = doc.import(n, Default::default()).unwrap();
        assert_eq!(p.counts.glyphs, source.len());
        assert_eq!(
            (p.counts.glyphs, p.counts.shapes),
            [(669, 0), (528, 8), (581, 2), (610, 2), (270, 0)][n - 1]
        );
        assert_eq!(
            p.scene.fonts[0].bytes,
            include_bytes!("../../../examples/chapter/InkFacetChapter.otf").as_slice()
        );
        let mut expected = source.into_iter();
        verify(&p.scene.items, 0., 0., &mut expected);
        assert!(expected.next().is_none());
        pages.push(PreparedPage::new(&p.scene).unwrap());
    }
    drop(doc);
    typst::comemo::evict(0);
    for page in pages {
        let first = quarters(&page, 1.25, 521, 681, 257, 339);
        quarters(&page, 2., 833, 1089, 413, 511);
        let again = page
            .render(Request {
                scale: 1.25,
                ..Default::default()
            })
            .unwrap();
        assert!(first.pixels() == again.pixels());
    }
}

fn at(r: &Raster, x: u32, y: u32) -> [u8; 4] {
    r.pixels().as_chunks::<4>().0[(y * r.size().0 + x) as usize]
}

#[test]
fn page_exceeds_budget_but_local_clip_and_glyph_fit() {
    let p = book("plate.typ").import(2, Default::default()).unwrap();
    assert_eq!(p.scene.size, (4096., 4096.));
    assert_eq!(p.counts.clips, 1);
    let page = PreparedPage::new(&p.scene).unwrap();
    let full = Request {
        scale: 4.,
        max_pixels: 32 * 1024 * 1024 / 4,
        region: None,
    };
    let never = |_, _, _| panic!("allocated a surface before rejecting request");
    assert!(matches!(
        page.render_with(full, Default::default(), never),
        Err(Error::PixelBudget {
            requested: 268435456,
            ..
        })
    ));
    let req = Request {
        region: Some(Region {
            x: 7936,
            y: 7936,
            width: 512,
            height: 512,
        }),
        ..full
    };
    let peak = 512 * 512 * 4 + 304 * 304 * 5;
    let limits = Limits {
        max_surface_bytes: 1 << 20,
        max_work_bytes: peak,
    };
    assert!(
        matches!(page.render_with(req,Limits{max_work_bytes:peak-1,..limits},never),
        Err(Error::WorkBudget{requested,..}) if requested==peak)
    );
    let mut events = vec![];
    let r = page
        .render_with(req, limits, |k, w, h| events.push((k, w, h)))
        .unwrap();
    assert_eq!(events[0], (Surface::Target, 512, 512));
    assert!(
        events[1..]
            .iter()
            .all(|&(k, w, h)| k != Surface::Target && w <= 304 && h <= 304)
    );
    assert!(events.contains(&(Surface::Mask, 304, 304)));
    assert_eq!(at(&r, 447, 96), [0, 136, 102, 255]);
    assert_eq!(at(&r, 448, 96), [255; 4]);
    assert!((144..240).any(|x| (144..240).any(|y| at(&r, x, y)[1] < 20)));
}

#[test]
fn thin_strokes_and_display_math_cross_cuts() {
    let p = book("plate.typ").import(1, Default::default()).unwrap();
    let page = PreparedPage::new(&p.scene).unwrap();
    for (s, w, h, x, y) in [(1.25, 521, 361, 256, 160), (2., 833, 577, 410, 256)] {
        let r = quarters(&page, s, w, h, x, y);
        let px = |v: f32| (s * v).round() as u32;
        let red = |x, y| {
            let c = at(&r, x, y);
            c[0].saturating_sub(c[1]) > 30
        };
        for i in px(21.)..px(391.) {
            assert!(red(i, y - 1) || red(i, y), "horizontal gap at {i}")
        }
        for j in px(137.)..px(275.) {
            assert!(red(x - 1, j) || red(x, j), "vertical gap at {j}")
        }
        for (start, end, row) in [(180., 347., 51.), (182., 192., 83.)] {
            for i in px(start)..px(end) {
                assert!(
                    (px(row) - 2..=px(row) + 2).any(|j| at(&r, i, j)[0] < 210),
                    "rule gap at {i}"
                )
            }
        }
        // Numerator, denominator, sum, its two limits, both delimiters and exponent.
        for (l, t, bottom, right) in [
            (182., 59., 76., 192.),
            (181., 92., 106., 194.),
            (198., 68., 98., 229.),
            (207., 55., 67., 222.),
            (200., 100., 113., 226.),
            (233., 70., 97., 241.),
            (330., 70., 97., 338.),
            (338., 59., 80., 348.),
        ] {
            assert!(
                (px(l)..px(right)).any(|i| (px(t)..px(bottom)).any(|j| at(&r, i, j)[0] < 130)),
                "empty math window {l},{t}"
            );
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Fault {
    Glyph,
    Gap,
    Shift,
    Clip,
}

fn damage(items: &mut [Item], kind: Fault) -> bool {
    use inkfacet_scene::{Affine, Path as Shape};
    for item in items {
        match item {
            Item::Glyphs { glyphs, size, .. } if kind == Fault::Glyph && *size == 24. => {
                assert_eq!(glyphs.len(), 1);
                glyphs.remove(0);
            }
            Item::StyledStroke(Shape::Polyline { points, .. }, [206, 56, 32, 255], style)
                if kind == Fault::Gap && points[0].1 == points[1].1 =>
            {
                let (start, end) = (points[0], points[1]);
                let stroke = |a, b| {
                    Item::StyledStroke(
                        Shape::Polyline {
                            points: vec![a, b],
                            closed: false,
                        },
                        [206, 56, 32, 255],
                        *style,
                    )
                };
                let mid = (start.0 + end.0) / 2.;
                *item = Item::Group {
                    transform: Affine([1., 0., 0., 1., 0., 0.]),
                    items: vec![
                        stroke(start, (mid, start.1)),
                        stroke((mid + 0.5, start.1), end),
                    ],
                };
            }
            Item::Fill(_, [35, 69, 138, 255]) if kind == Fault::Shift => {
                let old = std::mem::replace(
                    item,
                    Item::Group {
                        transform: Affine([1., 0., 0., 1., 0.5, 0.]),
                        items: vec![],
                    },
                );
                if let Item::Group { items, .. } = item {
                    items.push(old)
                }
            }
            Item::Clip(_, inner) if kind == Fault::Clip => {
                *item = Item::Group {
                    transform: Affine([1., 0., 0., 1., 0., 0.]),
                    items: std::mem::take(inner),
                };
            }
            Item::Group { items, .. } | Item::Clip(_, items) => {
                if damage(items, kind) {
                    return true;
                }
                continue;
            }
            _ => continue,
        }
        return true;
    }
    false
}

fn defects(r: &Raster) -> Vec<Fault> {
    let mut failures = vec![];
    if (40..88)
        .flat_map(|x| (30..82).map(move |y| at(r, x, y)[0]))
        .filter(|&v| v < 100)
        .count()
        < 100
    {
        failures.push(Fault::Glyph)
    }
    if (42..782).any(|x| {
        (255..257).all(|y| {
            let c = at(r, x, y);
            c[0].saturating_sub(c[1]) < 30
        })
    }) {
        failures.push(Fault::Gap)
    }
    if (639..=720).any(|x| {
        at(r, x, 400)
            != if (640..720).contains(&x) {
                [35, 69, 138, 255]
            } else {
                [255; 4]
            }
    }) {
        failures.push(Fault::Shift)
    }
    if at(r, 287, 400) != [0, 136, 102, 255] || at(r, 288, 400) != [255; 4] {
        failures.push(Fault::Clip)
    }
    failures
}

#[test]
fn each_corrupted_scene_trips_only_its_own_detector() {
    let doc = book("plate.typ");
    for fault in [
        None,
        Some(Fault::Glyph),
        Some(Fault::Gap),
        Some(Fault::Shift),
        Some(Fault::Clip),
    ] {
        let mut scene = doc.import(1, Default::default()).unwrap().scene;
        if let Some(kind) = fault {
            assert!(damage(&mut scene.items, kind), "{kind:?}")
        }
        let r = inkfacet_render_cpu::render(
            &scene,
            Request {
                scale: 2.,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(defects(&r), fault.as_slice());
    }
}
