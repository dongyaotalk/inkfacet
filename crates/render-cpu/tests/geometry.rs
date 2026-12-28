use Segment::*;
use inkfacet_render_cpu::{Raster, render, render_observed};
use inkfacet_scene::*;

const RED: Color = [240, 0, 0, 255];
const GREEN: Color = [0, 180, 0, 255];
const WHITE: Color = [255; 4];
fn rect(x: f32, y: f32, w: f32, h: f32) -> Path {
    Path::Polyline {
        points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
        closed: true,
    }
}
fn scene(items: Vec<Item>) -> PageScene {
    PageScene {
        size: (300., 200.),
        items,
        fonts: vec![],
        images: vec![],
        background: WHITE,
    }
}
fn pixel(p: &Raster, x: u32, y: u32) -> Color {
    p.pixels().as_chunks::<4>().0[(p.size().0 * y + x) as usize]
}
fn group(matrix: [f32; 6], items: Vec<Item>) -> Item {
    Item::Group {
        transform: Affine(matrix),
        items,
    }
}

#[test]
fn rotated_child_intersects_parent_and_both_restore() {
    // Parent doubles and translates. Child turns (x,y) into (10-y,x).
    // Parent clip [0,8]x[0,8], child clip [4,10]x[2,10] in parent space.
    // Page intersection therefore [18,26]x[9,21].
    let page = scene(vec![
        group(
            [2., 0., 0., 2., 10., 5.],
            vec![Item::Clip(
                rect(0., 0., 8., 8.),
                vec![
                    group(
                        [0., 1., -1., 0., 10., 0.],
                        vec![Item::Clip(
                            rect(2., 0., 8., 6.),
                            vec![Item::Fill(rect(-10., -10., 40., 40.), RED)],
                        )],
                    ),
                    Item::Fill(rect(1., 1., 2., 2.), GREEN),
                ],
            )],
        ),
        Item::Fill(rect(40., 16., 4., 4.), RED),
    ]);
    let p = render(
        &page,
        Request {
            scale: 2.,
            region: Some(Region {
                x: 20,
                y: 10,
                width: 80,
                height: 48,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    for (x, y, c) in [
        (20, 12, RED),
        (10, 12, WHITE),
        (34, 12, WHITE),
        (20, 34, WHITE),
        (4, 4, GREEN),
        (64, 26, RED),
    ] {
        assert_eq!(pixel(&p, x, y), c, "{x},{y}");
    }
}
fn ring(rule: Rule) -> Path {
    Path::Curve {
        rule,
        segments: vec![
            Move((10., 10.)),
            Line((90., 10.)),
            Line((90., 90.)),
            Line((10., 90.)),
            Close,
            Move((30., 30.)),
            Line((70., 30.)),
            Line((70., 70.)),
            Line((30., 70.)),
            Close,
        ],
    }
}
#[test]
fn holes_apply_to_ink_and_masks_and_curves_reach_their_extrema() {
    let curve = Path::Curve {
        rule: Rule::NonZero,
        segments: vec![
            Move((100., 60.)),
            Quad((120., 0.), (140., 60.)),
            Cubic((140., 100.), (100., 100.), (100., 60.)),
            Close,
        ],
    };
    let p = render(
        &scene(vec![
            Item::Fill(ring(Rule::EvenOdd), RED),
            Item::Fill(curve, GREEN),
            group(
                [1., 0., 0., 1., 150., 0.],
                vec![Item::Clip(
                    ring(Rule::EvenOdd),
                    vec![Item::Fill(rect(0., 0., 100., 100.), GREEN)],
                )],
            ),
            group(
                [1., 0., 0., 1., 0., 100.],
                vec![Item::Fill(ring(Rule::NonZero), RED)],
            ),
        ]),
        Request::default(),
    )
    .unwrap();
    for (x, y, c) in [
        (20, 50, RED),
        (50, 50, WHITE),
        (170, 50, GREEN),
        (200, 50, WHITE),
        (50, 150, RED),
        (120, 31, GREEN),
        (120, 28, WHITE),
        (120, 88, GREEN),
        (120, 92, WHITE),
    ] {
        assert_eq!(pixel(&p, x, y), c, "{x},{y}");
    }
}

#[test]
fn alpha_png_scales_under_rotation_without_double_premultiplication() {
    let mut src = tiny_skia::Pixmap::new(2, 1).unwrap();
    src.data_mut()
        .copy_from_slice(&[128, 0, 0, 128, 0, 0, 0, 0]);
    let png = src.encode_png().unwrap();
    let decoded = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let mut page = scene(vec![
        Item::Fill(rect(0., 0., 40., 40.), [0, 0, 255, 255]),
        group(
            [0., 1., -1., 0., 30., 10.],
            vec![Item::Image {
                image: 0,
                origin: (0., 0.),
                size: (20., 10.),
            }],
        ),
    ]);
    page.images.push(Image {
        width: 2,
        height: 1,
        pixels: decoded.take(),
    });
    let r = render(&page, Request::default()).unwrap();
    assert_eq!(pixel(&r, 25, 15), [128, 0, 127, 255]);
    assert_eq!(pixel(&r, 25, 24), [0, 0, 255, 255]);
    assert_eq!(pixel(&r, 19, 15), [0, 0, 255, 255]);
}

#[test]
fn invalid_geometry_stops_before_allocating() {
    for item in [
        group([1., 1., 1., 1., 0., 0.], vec![]),
        group([f32::NAN, 0., 0., 1., 0., 0.], vec![]),
        group(
            [1e25, 0., 0., 1., 0., 0.],
            vec![Item::Fill(rect(3., 0., 2., 1.), RED)],
        ),
        Item::Fill(
            Path::Curve {
                rule: Rule::NonZero,
                segments: vec![Line((0., 0.))],
            },
            RED,
        ),
        Item::Fill(
            Path::Curve {
                rule: Rule::NonZero,
                segments: vec![Move((0., 0.)), Quad((0., 1.), (f32::INFINITY, 0.))],
            },
            RED,
        ),
    ] {
        assert_eq!(
            render_observed(&scene(vec![item]), Request::default(), |_, _, _| panic!(
                "premature allocation"
            ))
            .err(),
            Some(Error::Geometry)
        );
    }
}

fn curved_stroke() -> PageScene {
    let wave = Path::Curve {
        rule: Rule::NonZero,
        segments: vec![
            Move((0., 0.)),
            Cubic((40., -60.), (130., 60.), (200., 0.)),
            Line((230., 15.)),
        ],
    };
    let stroke = |cap, join| {
        Item::StyledStroke(
            wave.clone(),
            RED,
            StrokeStyle {
                width: 8.,
                cap,
                join,
                miter_limit: 4.,
            },
        )
    };
    scene(vec![
        group(
            [1., 0., 0., 1., 20., 50.],
            vec![stroke(Cap::Butt, Join::Bevel)],
        ),
        group(
            [1., 0., 0., 1., 20., 105.],
            vec![stroke(Cap::Round, Join::Round)],
        ),
        group(
            [1., 0., 0., 1., 20., 160.],
            vec![stroke(Cap::Square, Join::Miter)],
        ),
    ])
}

#[test]
fn stroke_caps_and_curved_joins_survive_a_cell_boundary() {
    let page = curved_stroke();
    for scale in [1.25, 2.] {
        let request = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, request).unwrap();
        let region = Region {
            x: 139,
            y: 12,
            width: 185,
            height: 197,
        };
        let sub = render(
            &page,
            Request {
                region: Some(region),
                ..request
            },
        )
        .unwrap();
        for y in 0..region.height {
            for x in 0..region.width {
                assert_eq!(pixel(&sub, x, y), pixel(&full, x + region.x, y + region.y));
            }
        }
        // At the initial tangent (40,-60) a butt cap stops at x=20 on the baseline.
        for (y, c) in [(50., WHITE), (105., RED), (160., RED)] {
            assert_eq!(pixel(&full, (17. * scale) as u32, (y * scale) as u32), c);
        }
        for x in 252..260 {
            assert!((0..full.size().1).any(|y| pixel(&full, x, y) == RED));
        }
    }
}

#[test]
fn transform_and_clip_depth_are_independent() {
    let nested = |n| {
        (0..n).fold(
            vec![Item::Fill(rect(10., 10., 20., 20.), RED)],
            |items, _| vec![group([1., 0., 0., 1., 0., 0.], items)],
        )
    };
    assert_eq!(scene(nested(32)).validate(), Ok(0));
    assert_eq!(scene(nested(33)).validate(), Err(Error::GroupDepth));
}

fn dash_style(cap: Cap) -> StrokeStyle {
    StrokeStyle {
        width: 4.,
        cap,
        join: Join::Round,
        miter_limit: 4.,
    }
}
fn dash_line(y: f32, cap: Cap, intervals: &[f32], phase: f32) -> Item {
    Item::DashedStroke(
        Path::Polyline {
            points: vec![(20., y), (250., y)],
            closed: false,
        },
        RED,
        dash_style(cap),
        Dash::new(intervals, phase).unwrap(),
    )
}

#[test]
fn visible_dashes_have_expected_intervals_phases_and_caps() {
    let page = scene(vec![
        dash_line(20., Cap::Butt, &[12., 8.], 0.),
        dash_line(40., Cap::Butt, &[12., 8.], 5.),
        dash_line(60., Cap::Butt, &[12., 8.], -5.),
        dash_line(80., Cap::Butt, &[8., 4., 12.], 0.),
        dash_line(100., Cap::Round, &[0., 12.], 0.),
        dash_line(120., Cap::Square, &[0., 12.], 0.),
        dash_line(140., Cap::Butt, &[0., 12.], 0.),
        dash_line(160., Cap::Round, &[8., 12.], 0.),
        dash_line(180., Cap::Butt, &[8., 0.], 0.),
    ]);
    for scale in [1.25, 2.] {
        let output = render(
            &page,
            Request {
                scale,
                ..Default::default()
            },
        )
        .unwrap();
        let at = |x: f32, y: f32| pixel(&output, (x * scale) as u32, (y * scale) as u32);
        for (y, samples) in [
            (
                20.,
                &[
                    (23., RED),
                    (30., RED),
                    (35., WHITE),
                    (43., RED),
                    (55., WHITE),
                ][..],
            ),
            (
                40.,
                &[(23., RED), (29., WHITE), (36., RED), (49., WHITE)][..],
            ),
            (
                60.,
                &[(22., WHITE), (27., RED), (39., WHITE), (47., RED)][..],
            ),
            (
                80.,
                &[
                    (23., RED),
                    (30., WHITE),
                    (35., RED),
                    (46., WHITE),
                    (54., RED),
                    (64., WHITE),
                ][..],
            ),
            (
                100.,
                &[(20., RED), (32., RED), (26., WHITE), (44., RED)][..],
            ),
            (
                120.,
                &[(20., RED), (32., RED), (26., WHITE), (44., RED)][..],
            ),
            (140., &[(20., WHITE), (32., WHITE), (26., WHITE)][..]),
            (
                160.,
                &[(19., RED), (29., RED), (34., WHITE), (41., RED)][..],
            ),
            (180., &[(23., RED), (31., RED), (36., RED)][..]),
        ] {
            for &(x, expected) in samples {
                assert_eq!(at(x, y), expected, "scale {scale}, {x},{y}");
            }
        }
        // A square dot covers its corner; a round dot only its disk.
        let x = (33.65 * scale) as u32; // near the edge of the dot at x=32
        let round = pixel(&output, x, (101.65 * scale) as u32);
        let square = pixel(&output, x, (121.65 * scale) as u32);
        assert!(square[1] <= round[1]);
    }
}

#[test]
fn blank_starting_gap_does_not_hide_a_later_contour() {
    let path = Path::Curve {
        rule: Rule::NonZero,
        segments: vec![
            Move((10., 20.)),
            Line((19., 20.)),
            Move((10., 60.)),
            Quad((15., 61.), (19., 60.)),
            Move((10., 100.)),
            Line((80., 100.)),
        ],
    };
    let page = scene(vec![Item::DashedStroke(
        path,
        RED,
        dash_style(Cap::Butt),
        Dash::new(&[8., 32.], 12.).unwrap(),
    )]);
    let raster = render(&page, Request::default()).unwrap();
    assert_eq!(pixel(&raster, 15, 20), WHITE);
    assert_eq!(pixel(&raster, 15, 60), WHITE);
    assert_eq!(pixel(&raster, 40, 100), RED);
    assert_eq!(pixel(&raster, 52, 100), WHITE);
    let blank = scene(vec![Item::DashedStroke(
        Path::Polyline {
            points: vec![(10., 20.), (38., 20.)],
            closed: false,
        },
        RED,
        dash_style(Cap::Round),
        Dash::new(&[8., 32.], 12.).unwrap(),
    )]);
    assert!(
        render(&blank, Request::default())
            .unwrap()
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == WHITE)
    );
}

#[test]
fn excessive_dash_work_is_rejected_before_surfaces_even_offscreen() {
    let too_long = Item::DashedStroke(
        Path::Polyline {
            points: vec![(0., 1000.), (100_000., 1000.)],
            closed: false,
        },
        RED,
        dash_style(Cap::Round),
        Dash::new(&[0.02, 0.02], 0.).unwrap(),
    );
    let too_many = Item::DashedStroke(
        Path::Polyline {
            points: (0..16_385).map(|n| (n as f32, 10.)).collect(),
            closed: false,
        },
        RED,
        dash_style(Cap::Round),
        Dash::new(&[10., 10.], 0.).unwrap(),
    );
    let collapsed = Item::DashedStroke(
        Path::Polyline {
            points: vec![(10., 10.), (10., 10.)],
            closed: false,
        },
        RED,
        dash_style(Cap::Round),
        Dash::new(&[0., 10.], 0.).unwrap(),
    );
    for item in [too_long, too_many, collapsed] {
        assert!(matches!(
            render_observed(&scene(vec![item]), Request::default(), |_, _, _| panic!(
                "dash preflight allocated a surface"
            )),
            Err(Error::Dash(_) | Error::Geometry)
        ));
    }
    let large_curve = Item::DashedStroke(
        Path::Curve {
            rule: Rule::NonZero,
            segments: vec![
                Move((0., 0.)),
                Cubic((0., 20000.), (20000., 0.), (20000., 20000.)),
            ],
        },
        RED,
        dash_style(Cap::Round),
        Dash::new(&[200., 200.], 0.).unwrap(),
    );
    assert!(matches!(
        render_observed(
            &scene(vec![large_curve]),
            Request {
                scale: 2.,
                ..Default::default()
            },
            |_, _, _| panic!("curve budget allocated")
        ),
        Err(Error::Dash(_))
    ));
}

#[test]
fn dash_budget_is_page_wide_and_independent_of_surface_budget() {
    use inkfacet_render_cpu::{Limits, PreparedPage, Surface};
    let item = || {
        Item::DashedStroke(
            Path::Polyline {
                points: vec![(5., 30.), (2505., 30.)],
                closed: false,
            },
            RED,
            dash_style(Cap::Round),
            Dash::new(&[1., 1.], 0.).unwrap(),
        )
    };
    // Individual paths fit, but the request cannot sum unlimited
    // expansions, even if its target fits anywhere on the page.
    let one = scene(vec![item()]);
    assert!(render(&one, Request::default()).is_ok());
    let many = scene((0..25).map(|_| item()).collect());
    assert!(matches!(
        render_observed(&many, Request::default(), |_, _, _| panic!(
            "aggregate budget allocated"
        )),
        Err(Error::Dash(_))
    ));
    let page = scene(vec![dash_line(20., Cap::Round, &[12., 8.], 0.)]);
    let prepared = PreparedPage::new(&page).unwrap();
    let req = Request {
        region: Some(Region {
            x: 16,
            y: 16,
            width: 64,
            height: 64,
        }),
        max_pixels: 4096,
        ..Default::default()
    };
    // One 64x64 target + one standard 256x200 tile with a 2px gutter.
    let mut allocation = Vec::new();
    let full = prepared
        .render_with(req, Limits::default(), |kind, w, h| {
            allocation.push((kind, w, h))
        })
        .unwrap();
    let bytes: u64 = allocation
        .iter()
        .map(|(_, w, h)| u64::from(*w) * u64::from(*h) * 4)
        .sum();
    let single = allocation
        .iter()
        .map(|(_, w, h)| u64::from(*w) * u64::from(*h) * 4)
        .max()
        .unwrap();
    assert_eq!(
        allocation
            .iter()
            .filter(|(kind, _, _)| *kind == Surface::Tile)
            .count(),
        1
    );
    assert_eq!(
        prepared
            .render_with(
                req,
                Limits {
                    max_surface_bytes: single,
                    max_work_bytes: bytes
                },
                |_, _, _| {}
            )
            .unwrap()
            .pixels(),
        full.pixels()
    );
    assert!(matches!(
        prepared.render_with(
            req,
            Limits {
                max_surface_bytes: single,
                max_work_bytes: bytes - 1
            },
            |_, _, _| panic!("work budget allocated")
        ),
        Err(Error::WorkBudget { .. })
    ));
}

#[test]
fn thin_dots_keep_caps_at_fractional_zoom() {
    let item = Item::DashedStroke(
        Path::Polyline {
            points: vec![(20., 50.), (250., 50.)],
            closed: false,
        },
        RED,
        StrokeStyle {
            width: 0.5,
            ..dash_style(Cap::Round)
        },
        Dash::new(&[0., 12.], 0.).unwrap(),
    );
    let page = scene(vec![item]);
    for scale in [1.25, 2.] {
        let r = render(
            &page,
            Request {
                scale,
                ..Default::default()
            },
        )
        .unwrap();
        let nearby_ink = |x: f32| {
            let (x, y) = ((x * scale) as u32, (50. * scale) as u32);
            (x - 2..=x + 2).any(|a| (y - 2..=y + 2).any(|b| pixel(&r, a, b) != WHITE))
        };
        assert!(nearby_ink(32.), "thin dotted stroke vanished at {scale}");
        assert!(!nearby_ink(38.), "unexpected ink in gap at {scale}");
    }
}
