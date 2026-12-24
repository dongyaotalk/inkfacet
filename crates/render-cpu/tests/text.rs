//! Hand-positioned samples using only the bundled OFL subset.
use inkfacet_render_cpu::{Limits, PreparedPage, Raster, render_observed};
use inkfacet_scene::*;
use skrifa::{FontRef, MetadataProvider};

const FONT: &[u8] = include_bytes!("../../../examples/fonts/InkFacetSample.otf");
const BLACK: Color = [0, 0, 0, 255];

fn id(ch: char) -> u16 {
    FontRef::new(FONT)
        .unwrap()
        .charmap()
        .map(ch)
        .unwrap()
        .to_u32()
        .try_into()
        .unwrap()
}

fn run(size: f32, entries: &[(char, Point)]) -> Item {
    Item::Glyphs {
        font: 0,
        size,
        color: BLACK,
        glyphs: entries
            .iter()
            .map(|&(ch, baseline)| Glyph {
                id: id(ch),
                baseline,
            })
            .collect(),
    }
}

fn page(items: Vec<Item>) -> PageScene {
    PageScene {
        size: (180., 90.),
        background: [255; 4],
        fonts: vec![Font {
            bytes: FONT.to_vec(),
            index: 0,
        }],
        images: vec![],
        items,
    }
}

#[test]
fn a_verified_space_has_no_ink_or_cached_outline() {
    assert_eq!((id('圆'), id(' '), id('L')), (108, 1, 45));
    let scene = page(vec![run(24., &[(' ', (15., 30.))])]);
    let prepared = PreparedPage::new(&scene).unwrap();
    assert_eq!(prepared.resources().outlines, 0);
    assert!(
        prepared
            .render(Request::default())
            .unwrap()
            .pixels()
            .iter()
            .all(|&c| c == 255)
    );
}

fn rejected(scene: &PageScene, expected: Error) {
    let result = render_observed(scene, Request::default(), |_, _, _| {
        panic!("premature allocation")
    });
    assert_eq!(result.err(), Some(expected));
}

#[test]
fn blank_does_not_hide_missing_glyphs_or_bad_fonts() {
    for id in [0, u16::MAX] {
        let mut item = run(24., &[(' ', (12., 30.))]);
        if let Item::Glyphs { glyphs, .. } = &mut item {
            glyphs.push(Glyph {
                id,
                baseline: (20., 30.),
            });
        }
        rejected(&page(vec![item]), Error::Glyph { font: 0, id });
    }
    let mut scene = page(vec![run(24., &[(' ', (12., 30.))])]);
    scene.fonts[0].index = 1;
    rejected(&scene, Error::Font(0));
    scene.fonts[0].index = 0;
    scene.fonts[0].bytes.truncate(8);
    rejected(&scene, Error::Font(0));
    scene.fonts.clear();
    rejected(&scene, Error::Font(0));
}

#[test]
fn unsupported_table_is_distinct_from_corrupt_font() {
    // Simulate an advertised color table without adding another font fixture.
    let mut p = page(vec![run(24., &[('L', (15., 30.))])]);
    let bytes = &mut p.fonts[0].bytes;
    let count = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    let record = bytes[12..12 + count * 16]
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .find(|r| &r[..4] == b"name")
        .unwrap();
    record[..4].copy_from_slice(b"COLR");
    rejected(&p, Error::UnsupportedFont(0));
}

fn formula() -> PageScene {
    // r = sqrt(L^2 + 4d^2) / 2 for a chord of length L at distance d.
    let line = |points: Vec<Point>| {
        Item::Stroke(
            Path::Polyline {
                points,
                closed: false,
            },
            BLACK,
            0.8,
        )
    };
    let mut p = page(vec![
        run(
            26.,
            &[
                ('圆', (9., 54.)),
                (' ', (37., 54.)),
                ('r', (54., 54.)),
                ('=', (76., 54.)),
            ],
        ),
        run(66., &[('(', (104., 66.)), (')', (276., 66.))]),
        line(vec![
            (138., 29.),
            (144., 26.),
            (150., 40.),
            (158., 10.),
            (267., 10.),
        ]),
        run(
            24.,
            &[
                ('L', (163., 38.)),
                ('+', (191., 38.)),
                ('4', (213., 38.)),
                ('d', (230., 38.)),
            ],
        ),
        run(15., &[('2', (179., 28.)), ('2', (247., 28.))]),
        line(vec![(134., 46.), (270., 46.)]),
        run(24., &[('2', (194., 72.))]),
    ]);
    p.size = (310., 90.);
    p
}

fn ink(r: &Raster, x: u32, y: u32) -> bool {
    r.pixels()[((r.size().0 * y + x) * 4) as usize] < 245
}

#[test]
fn hand_positioned_formula_survives_scale_changes() {
    let prepared = PreparedPage::new(&formula()).unwrap();
    let draw = |s: u32| {
        prepared
            .render(Request {
                scale: s as f32,
                ..Default::default()
            })
            .unwrap()
    };
    let first = draw(1);
    for s in [1, 4] {
        let r = draw(s);
        for (x0, x1, y0, y1) in [
            (9, 35, 30, 54),
            (53, 72, 35, 54),
            (75, 98, 35, 54),
            (141, 154, 26, 38),
            (162, 178, 19, 38),
            (179, 189, 15, 28),
            (191, 210, 20, 38),
            (212, 228, 20, 38),
            (230, 246, 20, 38),
            (247, 257, 15, 28),
            (194, 209, 54, 72),
        ] {
            assert!(
                (x0 * s..x1 * s).any(|x| (y0 * s..y1 * s).any(|y| ink(&r, x, y))),
                "missing ink near {x0},{y0}"
            );
        }
        assert!((37 * s..52 * s).all(|x| (25 * s..60 * s).all(|y| !ink(&r, x, y))));
        for (x0, x1, y) in [(159, 267, 10), (134, 270, 46)] {
            for x in x0 * s..x1 * s {
                assert!(
                    (y * s - 1..=y * s).any(|row| ink(&r, x, row)),
                    "broken rule {x},{y}"
                );
            }
        }
        for (x0, x1) in [(107, 133), (272, 300)] {
            for y in 16 * s..70 * s {
                assert!(
                    (x0 * s..x1 * s).any(|x| ink(&r, x, y)),
                    "broken delimiter near {x0},{y}"
                );
            }
        }
    }
    assert_eq!(first.pixels(), draw(1).pixels());
}

const DIRECT_WORK: u64 = 180 * 90 * 4;

fn render_limits(prepared: &PreparedPage, max_work_bytes: u64) -> Result<Raster, Error> {
    prepared.render_with(
        Request::default(),
        Limits {
            max_work_bytes,
            ..Default::default()
        },
        |_, _, _| {},
    )
}

fn has_ink(r: &Raster) -> bool {
    r.pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| *p != [255, 255, 255, 255])
}

#[test]
fn rotated_sheared_mirrored_and_oversized_glyphs_fall_back_exactly() {
    let (cx, cy) = (90f32, 45f32);
    let (sin, cos) = 0.35f32.sin_cos();
    let around_center = |a: f32, b: f32, c: f32, d: f32| {
        Affine([a, b, c, d, cx - a * cx - c * cy, cy - b * cx - d * cy])
    };
    let transforms = [
        around_center(cos, sin, -sin, cos),
        Affine([1., 0., 0.2, 1., -7., 0.]),
        Affine([-1., 0., 0., 1., 180., 0.]),
    ];
    let make_run = || {
        run(
            26.,
            &[('圆', (24., 44.)), ('L', (62., 44.)), ('圆', (96., 62.))],
        )
    };
    for transform in transforms {
        let scene = page(vec![Item::Group {
            transform,
            items: vec![make_run()],
        }]);
        let prepared = PreparedPage::new(&scene).unwrap();
        let cached = prepared.render(Request::default()).unwrap();
        let direct = render_limits(&prepared, DIRECT_WORK).unwrap();
        assert!(has_ink(&cached));
        assert_eq!(cached.pixels(), direct.pixels());
    }
    let oversized = page(vec![Item::Glyphs {
        font: 0,
        size: 160.,
        color: BLACK,
        glyphs: vec![Glyph {
            id: id('圆'),
            baseline: (90., 80.),
        }],
    }]);
    let prepared = PreparedPage::new(&oversized).unwrap();
    let cached = prepared.render(Request::default()).unwrap();
    let direct = render_limits(&prepared, DIRECT_WORK).unwrap();
    assert!(has_ink(&cached));
    assert_eq!(cached.pixels(), direct.pixels());
}

#[test]
fn repeated_translucent_glyphs_hit_the_cache_and_match_direct_phase() {
    let glyphs = Item::Glyphs {
        font: 0,
        size: 28.,
        color: [25, 100, 180, 140],
        glyphs: [('圆', 20.), ('圆', 36.), ('L', 84.), ('L', 100.)]
            .into_iter()
            .map(|(ch, x)| Glyph {
                id: id(ch),
                baseline: (x, 48.),
            })
            .collect(),
    };
    let outer = Path::Polyline {
        points: vec![(8., 10.), (172., 14.), (170., 82.), (12., 76.)],
        closed: true,
    };
    let inner = Path::Polyline {
        points: vec![(18., 18.), (162., 22.), (158., 72.), (22., 68.)],
        closed: true,
    };
    let scene = page(vec![Item::Clip(
        outer,
        vec![Item::Clip(inner, vec![glyphs])],
    )]);
    let prepared = PreparedPage::new(&scene).unwrap();
    let first = prepared.render(Request::default()).unwrap();
    let second = prepared.render(Request::default()).unwrap();
    assert!(has_ink(&first));
    assert_eq!(first.pixels(), second.pixels());
    let clipped_work = DIRECT_WORK + 2 * 180 * 90;
    let direct = render_limits(&prepared, clipped_work).unwrap();
    assert_eq!(
        first.pixels(),
        direct.pixels(),
        "integer full-page phases should match outline filling exactly"
    );
}

#[test]
fn zero_byte_phase_budget_falls_back_to_direct_drawing() {
    let scene = page(vec![run(28., &[('圆', (20.3, 48.7)), ('L', (78.6, 48.7))])]);
    let prepared = PreparedPage::new(&scene).unwrap();
    let bounds = render_limits(&prepared, DIRECT_WORK - 1);
    assert_eq!(
        bounds.err(),
        Some(Error::WorkBudget {
            requested: DIRECT_WORK,
            limit: DIRECT_WORK - 1,
        })
    );
    let zero = render_limits(&prepared, DIRECT_WORK).unwrap();
    let one = render_limits(&prepared, DIRECT_WORK + 1).unwrap();
    assert!(has_ink(&zero));
    assert_eq!(zero.pixels(), one.pixels());
    let cached = prepared.render(Request::default()).unwrap();
    assert_eq!(cached.size(), zero.size());
    assert!(has_ink(&cached));
}
