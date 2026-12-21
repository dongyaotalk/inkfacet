//! Original long-page workload. Times exclude fixture generation, checksums and PNG.
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::*;
use std::{hint::black_box, time::Instant};

fn fixture() -> PageScene {
    let mut items = vec![];
    for i in 0..512 {
        let y = 32. + i as f32 * 80.;
        let ink = [30, 60 + (i % 120) as u8, 100, 255];
        let glyphs = (0..32)
            .map(|j| Glyph {
                id: [108, 102, 109, 45][j % 4],
                baseline: (16. + j as f32 * 18., 26.),
            })
            .collect();
        let mark = Path::Circle {
            center: (595., 22.),
            radius: 12.,
        };
        items.push(Item::Group {
            transform: Affine([1., 0., 0., 1., 0., y]),
            items: vec![
                Item::Glyphs {
                    font: 0,
                    size: 15.,
                    glyphs,
                    color: ink,
                },
                Item::Stroke(
                    Path::Polyline {
                        points: vec![(12., 48.), (310., 39.), (611., 50.)],
                        closed: false,
                    },
                    ink,
                    0.8,
                ),
                Item::Clip(
                    mark,
                    vec![Item::Image {
                        image: 0,
                        origin: (579., 6.),
                        size: (32., 32.),
                    }],
                ),
            ],
        });
    }
    PageScene {
        size: (640., 41000.),
        items,
        background: [255; 4],
        fonts: vec![Font {
            bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
            index: 0,
        }],
        images: vec![Image {
            width: 2,
            height: 1,
            pixels: vec![100, 0, 50, 128, 0, 90, 0, 128],
        }],
    }
}

fn main() {
    let page = fixture();
    let start = Instant::now();
    let scene = PreparedPage::new(black_box(&page)).unwrap();
    let prep = start.elapsed().as_nanos();
    drop(page);
    let mut view = scene.view(Default::default(), 4 << 20);
    let output = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let mut sample = |kind: &str, i: usize, scale: f32, y: f32| {
        let req = Request {
            scale,
            region: Some(Region {
                x: (110. * scale) as u32,
                y: (y * scale) as u32,
                width: 512,
                height: 512,
            }),
            ..Default::default()
        };
        let start = Instant::now();
        let r = view.render(black_box(req)).unwrap();
        let elapsed = start.elapsed().as_nanos();
        let sum = r
            .pixels()
            .iter()
            .fold(0u64, |h, &b| h.wrapping_mul(31).wrapping_add(u64::from(b)));
        println!("{kind}\t{i}\t{prep}\t{elapsed}\t{sum}");
        if let Some(dir) = &output {
            std::fs::write(dir.join(format!("{kind}-{i}.rgba")), r.pixels()).unwrap();
            if kind == "cold" || (kind == "zoom" && i == 19) {
                std::fs::write(dir.join(format!("{kind}.png")), r.png().unwrap()).unwrap();
            }
        }
    };
    sample("cold", 0, 1., 13.);
    for i in 0..20 {
        sample("jump", i, 1., (i * 17471 % 40000) as f32 + 315.);
    }
    for i in 0..20 {
        sample("zoom", i, 1.05 + i as f32 * 0.05, 18310.);
    }
}
