use inkfacet_render_cpu::render;
use inkfacet_scene::*;

fn page() -> PageScene {
    let line = |a, b| {
        Item::Stroke(
            Path::Polyline {
                points: vec![a, b],
                closed: false,
            },
            [25, 18, 55, 255],
            0.5,
        )
    };
    let clip = |x| Path::Circle {
        center: (x, 172.),
        radius: 98.,
    };
    PageScene {
        size: (411.5, 309.5),
        background: [0; 4],
        fonts: vec![Font {
            index: 0,
            bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        }],
        images: vec![Image {
            width: 2,
            height: 1,
            pixels: vec![120, 0, 0, 128, 0, 120, 0, 128],
        }],
        items: vec![
            Item::Clip(
                clip(193.),
                vec![Item::Clip(
                    clip(218.),
                    vec![Item::Image {
                        image: 0,
                        origin: (80., 62.),
                        size: (270., 225.),
                    }],
                )],
            ),
            line((2., 5.), (403., 273.)),
            line((24., 280.), (399., 32.)),
            Item::Glyphs {
                font: 0,
                size: 68.,
                glyphs: vec![Glyph {
                    id: 108,
                    baseline: (174., 174.),
                }],
                color: [0, 0, 0, 255],
            },
            line((0., 41.), (411., 41.)),
        ],
    }
}

#[test]
fn asymmetric_quarters_reassemble_exactly_across_ink() {
    for scale in [1.25, 2.] {
        let page = page();
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, req).unwrap();
        let (w, h) = full.size();
        let mut assembled = vec![0; full.pixels().len()];
        let (sx, sy) = ((205. * scale) as u32, (151. * scale) as u32);
        for (x, width) in [(0, sx), (sx, w - sx)] {
            for (y, height) in [(0, sy), (sy, h - sy)] {
                let view = render(
                    &page,
                    Request {
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..req
                    },
                )
                .unwrap();
                for (i, row) in view.pixels().chunks_exact(4 * width as usize).enumerate() {
                    let start = ((y as usize + i) * w as usize + x as usize) * 4;
                    assembled[start..start + row.len()].copy_from_slice(row);
                }
            }
        }
        let different = assembled
            .as_chunks::<4>()
            .0
            .iter()
            .zip(full.pixels().as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(different, 0, "scale={scale}");
        let row = (41. * scale) as u32;
        for x in 1..w - 2 {
            assert!(
                assembled[((row * w + x) * 4 + 3) as usize] > 0,
                "gap at {x}"
            );
        }
    }
}

fn glyph_page() -> PageScene {
    let black = [0, 0, 0, 255];
    let translucent = [20, 60, 180, 128];
    let make_run = |entries: &[(u16, f32, f32, Color)]| Item::Glyphs {
        font: 0,
        size: 30.,
        color: black,
        glyphs: entries
            .iter()
            .map(|&(id, x, y, _)| Glyph {
                id,
                baseline: (x, y),
            })
            .collect(),
    };
    let outer = Path::Polyline {
        points: vec![(60., 180.), (360., 110.), (390., 260.), (90., 300.)],
        closed: true,
    };
    let inner = Path::Polyline {
        points: vec![(160., 210.), (240., 135.), (310., 230.), (225., 295.)],
        closed: true,
    };
    let mut clipped = make_run(&[
        (108, 200.3, 170.7, black),
        (45, 236.25, 170.7, black),
        (108, 200.3, 246.4, black),
        (45, 236.25, 246.4, black),
    ]);
    if let Item::Glyphs { color, .. } = &mut clipped {
        *color = translucent;
    }
    let clipped_glyphs = clipped;
    let unclipped = Item::Glyphs {
        font: 0,
        size: 30.,
        color: black,
        glyphs: vec![
            Glyph {
                id: 108,
                baseline: (320.3, 170.7),
            },
            Glyph {
                id: 45,
                baseline: (330.25, 260.6),
            },
            Glyph {
                id: 108,
                baseline: (330.25, 260.6),
            },
        ],
    };
    PageScene {
        size: (420., 330.),
        background: [255; 4],
        fonts: vec![Font {
            index: 0,
            bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        }],
        images: vec![],
        items: vec![
            Item::Clip(outer, vec![Item::Clip(inner, vec![clipped_glyphs])]),
            unclipped,
        ],
    }
}

#[test]
fn glyph_cache_quarters_and_nested_rotated_clips_reassemble_exactly() {
    for scale in [1.25, 2.] {
        let page = glyph_page();
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, req).unwrap();
        assert!(
            full.pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| *p != [255, 255, 255, 255])
        );
        let (w, h) = full.size();
        let (sx, sy) = (w / 2 + 1, h / 2 - 3);
        let mut assembled = vec![0; full.pixels().len()];
        for (x, width) in [(0, sx), (sx, w - sx)] {
            for (y, height) in [(0, sy), (sy, h - sy)] {
                let view = render(
                    &page,
                    Request {
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..req
                    },
                )
                .unwrap();
                for (i, row) in view.pixels().chunks_exact(4 * width as usize).enumerate() {
                    let start = ((y as usize + i) * w as usize + x as usize) * 4;
                    assembled[start..start + row.len()].copy_from_slice(row);
                }
            }
        }
        let different = assembled
            .as_chunks::<4>()
            .0
            .iter()
            .zip(full.pixels().as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(different, 0, "scale={scale}");
    }
}
