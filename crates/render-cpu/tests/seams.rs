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
