use inkfacet_render_cpu::{PreparedPage, Surface, render_observed};
use inkfacet_scene::*;

fn page(n: usize) -> PageScene {
    let items = (0..n)
        .map(|i| {
            let circle = Path::Circle {
                center: (0., 0.),
                radius: 21.,
            };
            Item::Group {
                transform: Affine([0., 1., -1., 0., 255., (i as f32) * 66. + 15.]),
                items: vec![
                    Item::Clip(circle.clone(), vec![Item::Fill(circle, [200, 10, 50, 190])]),
                    Item::Stroke(
                        Path::Polyline {
                            points: vec![(-30., 0.), (31., 0.)],
                            closed: false,
                        },
                        [0, 80, 130, 200],
                        1.5,
                    ),
                ],
            }
        })
        .collect();
    PageScene {
        size: (600., 8500.),
        background: [255; 4],
        items,
        fonts: vec![],
        images: vec![],
    }
}

#[test]
fn distant_jumps_and_fractional_zoom_skip_invisible_masks() {
    let prepared = PreparedPage::new(&page(128)).unwrap();
    let mut view = prepared.view(Default::default(), 2 << 20);
    for (row, scale) in [
        (0usize, 1.),
        (114, 1.),
        (3, 1.25),
        (90, 1.375),
        (111, 2.),
        (0, 1.),
    ] {
        let mut local = page(128);
        local.items = local.items.drain(row.saturating_sub(2)..row + 5).collect();
        let request = Request {
            scale,
            region: Some(Region {
                x: (180. * scale) as u32,
                y: (row as f32 * 66. * scale) as u32,
                width: 224,
                height: 161,
            }),
            ..Default::default()
        };
        let mut masks = 0;
        let out = view
            .render_observed(request, |s, _, _| {
                if s == Surface::Mask {
                    masks += 1
                }
            })
            .unwrap();
        let expected = inkfacet_render_cpu::render(&local, request).unwrap();
        assert_eq!(out.pixels(), expected.pixels());
        assert!((1..32).contains(&masks), "unexpected mask count {masks}");
        assert!(view.retained_bytes() <= 2 << 20);
    }
}

#[test]
fn invisible_geometry_still_undergoes_preflight() {
    let mut p = page(128);
    p.items.push(Item::Fill(
        Path::Circle {
            center: (0., 20_000_000.),
            radius: 10.,
        },
        [0; 4],
    ));
    let req = Request {
        region: Some(Region {
            x: 0,
            y: 0,
            width: 5,
            height: 5,
        }),
        ..Default::default()
    };
    assert_eq!(
        render_observed(&p, req, |_, _, _| panic!("allocated")).err(),
        Some(Error::Geometry)
    );
}

#[test]
fn nested_index_preserves_strokes_paint_order_and_sibling_state() {
    let make = |count| {
        let mut p = page(count);
        // The centerline misses the padded cell, but the stroke reaches its core.
        p.items.push(Item::Stroke(
            Path::Polyline {
                points: vec![(290., 0.), (290., 120.)],
                closed: false,
            },
            [10, 0, 200, 180],
            100.,
        ));
        p.items = vec![
            Item::Group {
                transform: Affine([1., 0., 0., 1., 0., 0.]),
                items: p.items,
            },
            Item::Fill(
                Path::Circle {
                    center: (233., 24.),
                    radius: 12.,
                },
                [200, 0, 30, 150],
            ),
        ];
        p
    };
    let req = Request {
        region: Some(Region {
            x: 210,
            y: 0,
            width: 46,
            height: 110,
        }),
        ..Default::default()
    };
    let expected = inkfacet_render_cpu::render(&make(4), req).unwrap();
    let actual = inkfacet_render_cpu::render(&make(128), req).unwrap();
    assert_eq!(expected.pixels(), actual.pixels());
    assert!(
        actual
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[2] > p[0])
    );
}
