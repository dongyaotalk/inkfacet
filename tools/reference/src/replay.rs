//! Only the text column of the fixed A1 page, including the radical rule.
use crate::{walk, world};
use inkfacet_render_cpu::render;
use inkfacet_scene::{Font, Glyph, Item, PageScene, Path, Region, Request};
use std::{fmt::Write, fs};
use tiny_skia::Pixmap;
use typst::{
    layout::{FrameItem, Point},
    visualize::{Color, Geometry, Paint},
};
use typst_layout::Page;

const BLACK: [u8; 4] = [0, 0, 0, 255];

/// The cursor is in points, with Y up until projected onto the page.
fn position(pen: &mut [f64; 2], base: [f64; 2], offset: [f64; 2], advance: [f64; 2]) -> (f32, f32) {
    let origin = (
        (base[0] + pen[0] + offset[0]) as f32,
        (base[1] - pen[1] - offset[1]) as f32,
    );
    pen[0] += advance[0];
    pen[1] += advance[1];
    origin
}

pub fn extract(page: &Page) -> PageScene {
    assert_eq!(page.fill_or_white(), Some(Paint::Solid(Color::WHITE)));
    let mut scene = PageScene {
        size: (
            page.frame.width().to_pt() as f32,
            page.frame.height().to_pt() as f32,
        ),
        background: [255; 4],
        fonts: vec![],
        images: vec![],
        items: vec![],
    };
    let mut diagram = 0;
    walk(&page.frame, Point::zero(), &mut |at, item| {
        let base = [at.x.to_pt(), at.y.to_pt()];
        match item {
            FrameItem::Text(text) => {
                assert_eq!(text.fill, Paint::Solid(Color::BLACK));
                assert!(text.stroke.is_none() && !text.font.ttf().is_variable());
                let face = text.font.font();
                let font = scene
                    .fonts
                    .iter()
                    .position(|f| f.index == face.index() && f.bytes == face.data().as_slice())
                    .unwrap_or_else(|| {
                        scene.fonts.push(Font {
                            index: face.index(),
                            bytes: face.data().as_slice().to_vec(),
                        });
                        scene.fonts.len() - 1
                    });
                let mut pen = [0.; 2];
                let mut glyphs = vec![];
                for g in &text.glyphs {
                    let offset = [
                        g.x_offset.at(text.size).to_pt(),
                        g.y_offset.at(text.size).to_pt(),
                    ];
                    let advance = [
                        g.x_advance.at(text.size).to_pt(),
                        g.y_advance.at(text.size).to_pt(),
                    ];
                    let baseline = position(&mut pen, base, offset, advance);
                    assert_ne!(g.id, 0);
                    // Only the known blank from InkFacet Sample has no ink.
                    if &text.text[g.range()] == " " {
                        assert_eq!((font, g.id), (0, 1));
                        continue;
                    }
                    glyphs.push(Glyph { id: g.id, baseline });
                }
                scene.items.push(Item::Glyphs {
                    font,
                    size: text.size.to_pt() as f32,
                    color: BLACK,
                    glyphs,
                });
            }
            FrameItem::Shape(shape, _) if base[0] < 200. => {
                let Geometry::Line(delta) = &shape.geometry else {
                    panic!("expected radical rule")
                };
                let stroke = shape.stroke.as_ref().unwrap();
                assert_eq!(stroke.paint, Paint::Solid(Color::BLACK));
                assert!(shape.fill.is_none() && stroke.dash.is_none());
                let end = at + *delta;
                let points = vec![
                    (base[0] as f32, base[1] as f32),
                    (end.x.to_pt() as f32, end.y.to_pt() as f32),
                ];
                scene.items.push(Item::Stroke(
                    Path::Polyline {
                        points,
                        closed: false,
                    },
                    BLACK,
                    stroke.thickness.to_pt() as f32,
                ));
            }
            FrameItem::Shape(..) | FrameItem::Image(..) => diagram += 1,
            FrameItem::Group(_) | FrameItem::Tag(_) | FrameItem::Link(..) => {}
        }
    });
    assert_eq!((diagram, scene.fonts.len(), scene.items.len()), (6, 3, 18));
    scene
}

pub fn column(s: u32) -> Region {
    Region {
        x: 12 * s,
        y: 12 * s,
        width: 224 * s,
        height: 150 * s,
    }
}

pub fn crop(pix: &Pixmap, r: Region) -> Pixmap {
    pix.clone_rect(
        tiny_skia::IntRect::from_xywh(r.x as i32, r.y as i32, r.width, r.height).unwrap(),
    )
    .unwrap()
}

fn replay(scene: &PageScene, scale: u32) -> Pixmap {
    let region = column(scale);
    let raster = render(
        scene,
        Request {
            scale: scale as f32,
            region: Some(region),
            ..Default::default()
        },
    )
    .unwrap();
    Pixmap::from_vec(
        raster.pixels().to_vec(),
        tiny_skia::IntSize::from_wh(region.width, region.height).unwrap(),
    )
    .unwrap()
}

// Measure ink within independent windows from A1. Coordinates are full-page pixels.
fn compare(a: &Pixmap, b: &Pixmap, s: u32, report: &mut String) {
    assert_eq!(a.data().len(), b.data().len());
    for (label, [x0, y0, x1, y1]) in [
        ("圆", [22, 17, 48, 48]),
        ("弦15", [67, 67, 82, 86]),
        ("L", [55, 100, 65, 116]),
        ("root", [82, 133, 102, 161]),
        ("rule", [105, 133, 175, 137]),
        ("r", [102, 144, 114, 159]),
        ("power", [114, 137, 124, 151]),
    ] {
        let mut bounds = [[u32::MAX, u32::MAX, 0, 0]; 2];
        let mut delta = 0u64;
        let mut ink = 0u64;
        for y in y0 * s..y1 * s {
            for x in x0 * s..x1 * s {
                let sample = |p: &Pixmap| 255 - p.pixel(x - 12 * s, y - 12 * s).unwrap().red();
                let values = [sample(a), sample(b)];
                ink += u64::from(values[0]);
                delta += u64::from(values[0].abs_diff(values[1]));
                for (v, bb) in values.into_iter().zip(&mut bounds) {
                    if v >= 32 {
                        bb[0] = bb[0].min(x);
                        bb[1] = bb[1].min(y);
                        bb[2] = bb[2].max(x);
                        bb[3] = bb[3].max(y);
                    }
                }
            }
        }
        writeln!(
            report,
            "{s}x {label} official={:?} owned={:?} abs_error={delta} reference_ink={ink}",
            bounds[0], bounds[1]
        )
        .unwrap();
        assert!(bounds.iter().all(|b| b[0] != u32::MAX), "{report}");
        assert!(
            bounds[0]
                .iter()
                .zip(bounds[1])
                .all(|(x, y)| x.abs_diff(y) <= 1),
            "{report}"
        );
        assert!(delta * 5 < ink, "{report}");
    }
}

pub fn experiment(out: &std::path::Path) {
    let scene = {
        let page = world::compile(world::CHORD);
        extract(&page)
    };
    typst::comemo::evict(0);
    let first = replay(&scene, 1);
    let zoom = replay(&scene, 4);
    assert_eq!(first.data(), replay(&scene, 1).data());
    let mut report = format!(
        "Owned font bytes {}. Replay 1,4,1 identical at 1.\n",
        scene.fonts.iter().map(|f| f.bytes.len()).sum::<usize>()
    );
    for (scale, owned) in [(1, first), (4, zoom)] {
        owned
            .save_png(out.join(format!("owned-{scale}.png")))
            .unwrap();
        let reference = crop(
            &Pixmap::load_png(out.join(format!("official-{scale}.png"))).unwrap(),
            column(scale),
        );
        let mut diff = owned.clone();
        let mut overlay = owned.clone();
        for (i, (&a, &b)) in reference.data().iter().zip(owned.data()).enumerate() {
            if i % 4 != 3 {
                diff.data_mut()[i] = a.abs_diff(b);
                overlay.data_mut()[i] = if i % 4 == 0 { b } else { a };
            }
        }
        overlay
            .save_png(out.join(format!("overlay-{scale}.png")))
            .unwrap();
        diff.save_png(out.join(format!("diff-{scale}.png")))
            .unwrap();
        compare(&reference, &owned, scale, &mut report);
    }
    fs::write(out.join("replay.txt"), report).unwrap();
}

#[test]
fn vertical_advance_affects_only_the_following_glyph() {
    let mut p = [0.; 2];
    assert_eq!(
        position(&mut p, [10., 20.], [1., 3.], [6., -4.]),
        (11., 17.)
    );
    assert_eq!(
        position(&mut p, [10., 20.], [-2., 1.], [0., 0.]),
        (14., 23.)
    );
}

#[test]
fn selected_origins_follow_the_reviewed_a1_manifest() {
    let scene = extract(&world::compile(world::CHORD));
    let mut origins = vec![];
    for item in &scene.items {
        if let Item::Glyphs {
            font, size, glyphs, ..
        } = item
        {
            for g in glyphs {
                origins.push((*font, g.id, *size, g.baseline));
            }
        }
    }
    assert_eq!(origins.len(), 37);
    let mut rest = origins.iter();
    // Sequential lookup checks reading order as well as font-local IDs.
    for (slot, id, pt, x, y) in [
        (0, 108, 26., 22., 40.954),
        (0, 109, 15., 67., 81.935),
        (1, 45, 15., 55.84, 112.935),
        (2, 1001, 24., 82.34933, 135.3584),
        (2, 3566, 24., 102.34133, 156.392),
        (2, 5533, 16.8, 113.47733, 149.456),
        (2, 3553, 24., 153.7192, 156.392),
        (2, 5533, 16.8, 166.7752, 149.456),
    ] {
        let (_, _, _, (bx, by)) = rest
            .find(|&&(f, g, s, _)| (f, g, s) == (slot, id, pt))
            .unwrap();
        assert!((bx - x).abs() < 0.0001 && (by - y).abs() < 0.0001);
    }
}
