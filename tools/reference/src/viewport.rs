//! Object-level full/crop checks and a bounded large-page probe.
use crate::{official, replay, world};
use inkfacet_render_cpu::{Surface, render, render_observed};
use inkfacet_scene::{Error, Font, Glyph, Image, Item, PageScene, Path, Region, Request};
use std::{fmt::Write, fs};
use tiny_skia::Pixmap;
use typst::layout::{Abs, Frame, Point, Size};
use typst_layout::Page;

pub fn window(page: &Page, r: Region, s: f64) -> Page {
    let pt = |v: u32| Abs::pt(f64::from(v) / s);
    let mut frame = Frame::hard(Size::new(pt(r.width), pt(r.height)));
    frame.push_frame(Point::new(-pt(r.x), -pt(r.y)), page.frame.clone());
    Page {
        frame,
        ..page.clone()
    }
}

pub fn fixture(large: bool, layer: &str) -> PageScene {
    let offset = if large { 2000. } else { 0. };
    let point = |x: f32, y: f32| (x + offset, y + offset);
    let side = if large { 4096. } else { 192. };
    let mut items = vec![];
    if layer == "simple" {
        items.push(Item::Fill(
            Path::Polyline {
                points: vec![
                    point(8., 48.),
                    point(184., 48.),
                    point(184., 52.),
                    point(8., 52.),
                ],
                closed: true,
            },
            [0, 0, 0, 255],
        ));
    }
    if matches!(layer, "lines" | "all") {
        for (a, b) in [
            (point(4., 8.), point(188., 180.)),
            (point(4., 148.), point(188., 76.)),
        ] {
            items.push(Item::Stroke(
                Path::Polyline {
                    points: vec![a, b],
                    closed: false,
                },
                [20, 40, 140, 255],
                0.5,
            ));
        }
    }
    if matches!(layer, "text" | "all") {
        items.push(Item::Glyphs {
            font: 0,
            size: 36.,
            color: [0, 0, 0, 255],
            glyphs: vec![
                Glyph {
                    id: 108,
                    baseline: point(20., 90.),
                },
                Glyph {
                    id: 109,
                    baseline: point(145., 90.),
                },
            ],
        });
    }
    if matches!(layer, "image" | "all") {
        items.push(Item::Clip(
            Path::Circle {
                center: point(145., 145.),
                radius: 34.,
            },
            vec![Item::Image {
                image: 0,
                origin: point(100., 108.),
                size: (88., 80.),
            }],
        ));
    }
    PageScene {
        size: (side, side),
        background: [255; 4],
        items,
        fonts: vec![Font {
            index: 0,
            bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        }],
        images: vec![Image {
            width: 2,
            height: 2,
            pixels: vec![
                128, 0, 0, 128, 0, 128, 0, 128, 0, 0, 128, 128, 128, 64, 0, 128,
            ],
        }],
    }
}

fn pix(r: &inkfacet_render_cpu::Raster) -> Pixmap {
    let (w, h) = r.size();
    Pixmap::from_vec(
        r.pixels().to_vec(),
        tiny_skia::IntSize::from_wh(w, h).unwrap(),
    )
    .unwrap()
}

fn difference(a: &Pixmap, b: &Pixmap, label: &str, log: &mut String) -> Pixmap {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let mut diff = a.clone();
    let (mut changed, mut edge, mut max) = (0u32, 0u32, 0u8);
    for (i, (p, q)) in a
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.data().as_chunks::<4>().0)
        .enumerate()
    {
        if p != q {
            changed += 1;
            let (x, y) = (i as u32 % a.width(), i as u32 / a.width());
            if x == 0 || y == 0 || x + 1 == a.width() || y + 1 == a.height() {
                edge += 1;
            }
        }
        assert_eq!(p[3], q[3]);
        for c in 0..3 {
            let v = p[c].abs_diff(q[c]);
            diff.data_mut()[i * 4 + c] = v.saturating_mul(16);
            max = max.max(v);
        }
    }
    writeln!(
        log,
        "{label} {}x{} changed={changed} edge={edge} max={max}",
        a.width(),
        a.height()
    )
    .unwrap();
    // Gross displacement guard for these particular opaque fixtures only.
    assert!(
        changed * 100 < a.width() * a.height() * 3 && max <= 64,
        "{log}"
    );
    diff
}

fn small(out: &std::path::Path, log: &mut String) {
    for scale in [1.25, 2.] {
        let px = |pt: f32| (pt * scale) as u32;
        let region = Region {
            x: px(32.),
            y: px(32.),
            width: px(128.),
            height: px(128.),
        };
        for layer in ["simple", "lines", "text", "image", "all"] {
            let scene = fixture(false, layer);
            let draw = |region| {
                pix(&render(
                    &scene,
                    Request {
                        scale,
                        region,
                        ..Default::default()
                    },
                )
                .unwrap())
            };
            let expected = replay::crop(&draw(None), region);
            let actual = draw(Some(region));
            let diff = difference(&expected, &actual, &format!("{scale} {layer}"), log);
            assert!(actual.data().iter().any(|&c| c < 200));
            assert!(
                actual.data() == expected.data(),
                "{scale} {layer} crop mismatch"
            );
            if layer == "all" {
                for margin in [8, 24] {
                    let padded = Region {
                        x: region.x - margin,
                        y: region.y - margin,
                        width: region.width + margin * 2,
                        height: region.height + margin * 2,
                    };
                    let inner = replay::crop(
                        &draw(Some(padded)),
                        Region {
                            x: margin,
                            y: margin,
                            ..region
                        },
                    );
                    assert!(expected.data() == inner.data());
                    difference(&expected, &inner, &format!("{scale} padded {margin}"), log);
                }
                if scale == 1.25 {
                    actual.save_png(out.join("small.png")).unwrap();
                    diff.save_png(out.join("crop-diff.png")).unwrap();
                }
            }
        }
    }
}

pub fn large_region(pan: bool) -> Region {
    Region {
        x: 8128 + if pan { 48 } else { 0 },
        y: 8128 + if pan { 32 } else { 0 },
        width: 512,
        height: 512,
    }
}

pub const LARGE: Request = Request {
    scale: 4.,
    max_pixels: 8 * 1024 * 1024,
    region: None,
};

fn large(out: &std::path::Path, log: &mut String) {
    let page = fixture(true, "all");
    let rejected = render_observed(&page, LARGE, |_, _, _| panic!("allocated before rejection"));
    let Err(Error::PixelBudget {
        requested: 268435456,
        limit: 8388608,
    }) = rejected
    else {
        panic!("expected rejection")
    };
    writeln!(
        log,
        "16384x16384 target=1073741824 limit=33554432 rejected, surface requests=0"
    )
    .unwrap();
    let small = fixture(false, "all");
    let full = pix(&render(
        &small,
        Request {
            scale: 4.,
            ..Default::default()
        },
    )
    .unwrap());
    let mut previous: Option<Pixmap> = None;
    for pan in [false, true] {
        let r = large_region(pan);
        let mut events = vec![];
        let result = render_observed(
            &page,
            Request {
                region: Some(r),
                ..LARGE
            },
            |k, w, h| events.push((k, w, h)),
        )
        .unwrap();
        assert_eq!(events[0], (Surface::Target, 512, 512));
        assert_eq!(events.len(), 19);
        for &pair in events[1..].as_chunks::<2>().0 {
            assert_eq!(pair, [(Surface::Tile, 304, 304), (Surface::Mask, 304, 304)]);
        }
        assert_eq!(result.pixels().len(), 1048576);
        let actual = pix(&result);
        let expected = replay::crop(
            &full,
            Region {
                x: r.x - 8000,
                y: r.y - 8000,
                ..r
            },
        );
        let label = if pan { "pan" } else { "large" };
        writeln!(
            log,
            "{label} origin=({}, {}) target=1048576 cells=9 tile=369664 mask=92416 peak=1510656",
            r.x, r.y
        )
        .unwrap();
        difference(&expected, &actual, label, log);
        // The same world-space image samples land at different local positions.
        let sample = |x: u32, y: u32| {
            actual
                .pixel(8000 + x * 4 - r.x, 8000 + y * 4 - r.y)
                .unwrap()
        };
        assert_eq!(sample(132, 132).red(), 255);
        assert_eq!(sample(132, 132).green(), 127);
        assert_eq!(sample(150, 136).green(), 255);
        assert_eq!(sample(150, 136).red(), 127);
        assert_eq!(sample(112, 112).green(), 255);
        actual.save_png(out.join(format!("{label}.png"))).unwrap();
        if let Some(first) = &previous {
            let left = replay::crop(
                first,
                Region {
                    x: 48,
                    y: 32,
                    width: 464,
                    height: 480,
                },
            );
            let right = replay::crop(
                &actual,
                Region {
                    x: 0,
                    y: 0,
                    width: 464,
                    height: 480,
                },
            );
            assert!(left.data() == right.data());
            difference(&left, &right, "pan overlap", log);
        }
        previous = Some(actual);
    }
}

pub fn experiment(out: &std::path::Path) {
    let mut log = String::new();
    small(out, &mut log);
    large(out, &mut log);
    let page = world::compile(world::CHORD);
    for s in [1, 2, 4] {
        let scale = f64::from(s);
        let full = official(&page, scale);
        assert_eq!(full.data(), official(&page, scale).data());
        for (label, r) in [
            ("column", replay::column(s)),
            (
                "diagram",
                Region {
                    x: 318 * s,
                    y: 98 * s,
                    width: 48 * s,
                    height: 48 * s,
                },
            ),
        ] {
            let expected = replay::crop(&full, r);
            let actual = official(&window(&page, r, scale), scale);
            let diff = difference(
                &expected,
                &actual,
                &format!("official {s} {label}"),
                &mut log,
            );
            if label == "diagram" && s == 2 {
                diff.save_png(out.join("window-diff.png")).unwrap();
            }
        }
    }
    fs::write(out.join("viewport.txt"), log).unwrap();
}

#[test]
fn translated_frame_preserves_background_and_crossing_rect() {
    for source in [
        include_str!("../fixtures/dark.typ"),
        include_str!("../fixtures/clear.typ"),
    ] {
        let page = world::compile(source);
        let r = Region {
            x: 20,
            y: 4,
            width: 18,
            height: 16,
        };
        let expected = replay::crop(&official(&page, 2.), r);
        let actual = official(&window(&page, r, 2.), 2.);
        assert_eq!(expected.data(), actual.data());
        assert_ne!(actual.pixel(0, 0), actual.pixel(0, 8));
    }
}
