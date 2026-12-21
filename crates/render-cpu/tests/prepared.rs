use inkfacet_render_cpu::{render, render_observed};
use inkfacet_scene::*;

fn blank() -> PageScene {
    PageScene {
        size: (10.5, 9.5),
        background: [40, 80, 120, 255],
        items: vec![],
        images: vec![],
        fonts: vec![],
    }
}
#[test]
fn dimensions_and_blank_backgrounds() {
    for (width, expected) in [(0.01, 1), (10.49999, 10), (10.5, 11), (10.50001, 11)] {
        for (bg, expected_rgba) in [
            ([255; 4], [255; 4]),
            ([40, 80, 120, 255], [40, 80, 120, 255]),
            ([40, 80, 120, 0], [0; 4]),
        ] {
            let page = PageScene {
                size: (width, 9.5),
                background: bg,
                ..blank()
            };
            let raster = render(&page, Request::default()).unwrap();
            assert_eq!(raster.size(), (expected, 10));
            assert!(
                raster
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == expected_rgba)
            );
        }
    }
}
#[test]
fn invalid_items_never_reach_target() {
    let mut nested = vec![];
    for _ in 0..9 {
        nested = vec![Item::Clip(
            Path::Circle {
                center: (3., 5.),
                radius: 1.,
            },
            nested,
        )];
    }
    for (bad, error) in [
        (nested.pop().unwrap(), Error::ClipDepth),
        (
            Item::Image {
                image: 3,
                origin: (0., 0.),
                size: (1., 1.),
            },
            Error::Image(3),
        ),
        (
            Item::Fill(
                Path::Circle {
                    center: (f32::NAN, 0.),
                    radius: 2.,
                },
                [255; 4],
            ),
            Error::Geometry,
        ),
        (
            Item::Fill(
                Path::Circle {
                    center: (0., 0.),
                    radius: f32::MAX,
                },
                [255; 4],
            ),
            Error::Geometry,
        ),
        (
            Item::Stroke(
                Path::Circle {
                    center: (3., 3.),
                    radius: 1.,
                },
                [0; 4],
                f32::INFINITY,
            ),
            Error::Geometry,
        ),
    ] {
        let p = PageScene {
            items: vec![bad],
            ..blank()
        };
        let actual = render_observed(&p, Request::default(), |_, _, _| panic!("premature target"));
        assert_eq!(actual.err(), Some(error));
    }
}

use inkfacet_render_cpu::{Limits, PreparedPage, Resources};

#[test]
fn budgets_include_the_largest_cell_and_live_clip_stack_once() {
    let clip = Path::Circle {
        center: (512., 512.),
        radius: 10.,
    };
    let page = PageScene {
        size: (1024., 1024.),
        items: vec![Item::Clip(clip.clone(), vec![Item::Clip(clip, vec![])])],
        ..blank()
    };
    let scene = PreparedPage::new(&page).unwrap();
    let request = Request {
        region: Some(Region {
            x: 510,
            y: 510,
            width: 4,
            height: 4,
        }),
        max_pixels: 16,
        ..Default::default()
    };
    let cell = 304 * 304;
    let mut limits = Limits {
        max_surface_bytes: cell * 4,
        max_work_bytes: 64 + 6 * cell,
    };
    for _ in 0..2 {
        assert_eq!(
            scene
                .render_with(request, limits, |_, _, _| {})
                .unwrap()
                .size(),
            (4, 4)
        );
    }
    limits.max_work_bytes -= 1;
    let reject = |limits| {
        scene
            .render_with(request, limits, |_, _, _| panic!("premature surface"))
            .err()
            .unwrap()
    };
    assert_eq!(
        reject(limits),
        Error::WorkBudget {
            requested: 64 + 6 * cell,
            limit: 63 + 6 * cell
        }
    );
    limits.max_surface_bytes -= 1;
    assert_eq!(
        reject(limits),
        Error::SurfaceBudget {
            requested: 4 * cell,
            limit: 4 * cell - 1
        }
    );
    let huge = PageScene {
        size: (1e10, 5.),
        ..blank()
    };
    assert_eq!(
        render_observed(&huge, request, |_, _, _| panic!()).err(),
        Some(Error::Geometry)
    );
}

#[test]
fn snapshot_owns_and_reuses_outlines_and_images() {
    let font = || Font {
        index: 0,
        bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
    };
    let image = || Image {
        width: 1,
        height: 1,
        pixels: vec![0, 128, 0, 128],
    };
    let mut page = PageScene {
        size: (50., 40.),
        fonts: vec![font(), font()],
        images: vec![image(), image()],
        ..blank()
    };
    for slot in 0..2 {
        let x = slot as f32 * 20.;
        page.items.push(Item::Glyphs {
            font: slot,
            size: 18.,
            color: [0, 0, 0, 255],
            glyphs: vec![Glyph {
                id: 108,
                baseline: (x, 22.),
            }],
        });
        page.items.push(Item::Image {
            image: slot,
            origin: (x, 26.),
            size: (12., 12.),
        });
    }
    let prepared = PreparedPage::new(&page).unwrap();
    assert_eq!(
        prepared.resources(),
        Resources {
            fonts: 1,
            outlines: 1,
            images: 1
        }
    );
    let first = render(&page, Request::default()).unwrap();
    drop(page);
    for scale in [1., 4., 1.] {
        let r = prepared
            .render(Request {
                scale,
                ..Request::default()
            })
            .unwrap();
        if scale == 1. {
            assert_eq!(r.pixels(), first.pixels())
        }
        assert!(r.pixels().as_chunks::<4>().0.iter().any(|p| p[1] > 150));
    }
}

#[test]
fn panning_reuses_only_visible_cells_within_remaining_budget() {
    use inkfacet_render_cpu::Surface;
    let scene = PreparedPage::new(&PageScene {
        size: (1024., 1024.),
        items: vec![Item::Fill(
            Path::Circle {
                center: (256., 130.),
                radius: 96.,
            },
            [200, 30, 50, 200],
        )],
        ..blank()
    })
    .unwrap();
    let mut view = scene.view(Limits::default(), 1 << 20);
    for (x, scale, tiles) in [
        (1, 1., 2),
        (10, 1., 0),
        (270, 1., 1),
        (10, 1., 1),
        (10, 2., 2),
        (10, 1., 2),
    ] {
        let req = Request {
            region: Some(Region {
                x,
                y: 0,
                width: 256,
                height: 240,
            }),
            scale,
            ..Default::default()
        };
        let mut count = 0;
        let pixels = view
            .render_observed(req, |kind, _, _| {
                if kind == Surface::Tile {
                    count += 1
                }
            })
            .unwrap();
        assert_eq!(count, tiles);
        assert!(pixels.pixels() == scene.render(req).unwrap().pixels());
        assert!(view.retained_bytes() <= 1 << 20);
    }
    let req = Request {
        region: Some(Region {
            x: 260,
            y: 260,
            width: 4,
            height: 4,
        }),
        ..Default::default()
    };
    let limits = Limits {
        max_work_bytes: 64 + 304 * 304 * 4,
        ..Limits::default()
    };
    let mut tight = scene.view(limits, 1 << 20);
    tight.render(req).unwrap();
    assert_eq!(tight.retained_bytes(), 0);
}
