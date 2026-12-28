//! Compare the same physical page through two separate renderers. No writes
//! into fixture directories. The caller must provide a new output directory.
use crate::{m0c::document, official};
use inkfacet_render_cpu::{PreparedPage, Raster};
use inkfacet_scene::{Region, Request};
use std::{fmt::Write, fs, path::Path};
use tiny_skia::Pixmap;

fn quarters(page: &PreparedPage, req: Request, r: &Raster) -> usize {
    let (w, h) = r.size();
    let (cx, cy) = (w / 2 + 1, h / 2 - 3);
    let mut different = 0;
    for (x, width) in [(0, cx), (cx, w - cx)] {
        for (y, height) in [(0, cy), (cy, h - cy)] {
            let tile = page
                .render(Request {
                    region: Some(Region {
                        x,
                        y,
                        width,
                        height,
                    }),
                    ..req
                })
                .unwrap();
            for (dy, row) in tile.pixels().chunks_exact(width as usize * 4).enumerate() {
                let start = ((y as usize + dy) * w as usize + x as usize) * 4;
                let original = &r.pixels()[start..start + row.len()];
                different += row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(original.as_chunks::<4>().0)
                    .filter(|(a, b)| a != b)
                    .count();
            }
        }
    }
    different
}

#[derive(Default)]
struct Delta {
    count: usize,
    max: u8,
    rgb: u64,
    ink: u64,
    missing: usize,
    extra: usize,
}

fn compare(a: &[[u8; 4]], b: &[[u8; 4]], w: usize, [x, y, width, height]: [usize; 4]) -> Delta {
    let mut d = Delta::default();
    let h = a.len() / w;
    let dark = |p: &[u8; 4]| 255 - p[0].min(p[1]).min(p[2]);
    let absent = |image: &[[u8; 4]], x: usize, y: usize| {
        (y.saturating_sub(1)..(y + 2).min(h)).all(|row| {
            (x.saturating_sub(1)..(x + 2).min(w)).all(|col| dark(&image[row * w + col]) < 16)
        })
    };
    for row in y..y + height {
        for col in x..x + width {
            let i = row * w + col;
            assert_eq!((a[i][3], b[i][3]), (255, 255));
            d.count += usize::from(a[i] != b[i]);
            for channel in 0..3 {
                let error = a[i][channel].abs_diff(b[i][channel]);
                d.max = d.max.max(error);
                d.rgb += u64::from(error);
                d.ink += u64::from(255 - a[i][channel]);
            }
            if dark(&a[i]) >= 96 && absent(b, col, row) {
                d.missing += 1
            }
            if dark(&b[i]) >= 96 && absent(a, col, row) {
                d.extra += 1
            }
        }
    }
    d
}

fn diagnostics(out: &Path, reference: &Pixmap, own: &Raster) {
    let mut diff = reference.clone();
    let mut overlay = reference.clone();
    for (i, (a, b)) in reference
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(own.pixels().as_chunks::<4>().0)
        .enumerate()
    {
        let g = |p: &[u8; 4]| ((u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])) / 3) as u8;
        let (l, r) = (g(a), g(b));
        let error = l.abs_diff(r).saturating_mul(4);
        diff.data_mut()[4 * i..4 * i + 4].copy_from_slice(&[error, error, error, 255]);
        overlay.data_mut()[4 * i..4 * i + 4].copy_from_slice(&[r, l, l, 255]);
    }
    diff.save_png(out.join("m0c-diff.png")).unwrap();
    overlay.save_png(out.join("m0c-overlay.png")).unwrap();
    reference.save_png(out.join("m0c-chapter.png")).unwrap();
}

pub fn run(out: &Path) {
    fs::create_dir(out).expect("new output directory required");
    let mut report = String::from(
        "case\tpage\tscale\twindow\tx\ty\tw\th\tchanged_px\tmax_channel\trgb_abs\tref_ink\tmissing_px\textra_px\tseam_px\n",
    );
    for (name, path, count) in [
        ("chord", "chord.typ", 1),
        ("chapter", "chapter/chapter.typ", 5),
        ("plate", "chapter/plate.typ", 1),
    ] {
        let doc = document(path);
        for number in 1..=count {
            let page = doc.page(number).unwrap();
            let imported = doc.import(number, Default::default()).unwrap();
            let prepared = PreparedPage::new(&imported.scene).unwrap();
            for (step, scale) in [1., 1.25, 2., 4.].into_iter().enumerate() {
                let reference = official(page, scale);
                let req = Request {
                    scale: scale as f32,
                    ..Default::default()
                };
                let own = prepared.render(req).unwrap();
                let (w, h) = own.size();
                assert_eq!((w, h), (reference.width(), reference.height()));
                let seams = quarters(&prepared, req, &own);
                assert_eq!(seams, 0);
                if scale == 2. && number == 4 {
                    diagnostics(out, &reference, &own)
                }
                if scale == 2. && name == "plate" {
                    reference.save_png(out.join("m0c-formula.png")).unwrap()
                }
                let mut windows = vec![("page", [0, 0, w as usize, h as usize])];
                let area = |bounds: [usize; 4]| bounds.map(|v| (v as f64 * scale).round() as usize);
                if name == "chord" {
                    windows.push(("png", area([312, 94, 12, 12])));
                    windows.push(("chord", area([270, 133, 96, 6])));
                } else if name == "plate" {
                    windows.push(("math", area([110, 48, 244, 88])));
                    windows.push(("clip", area([93, 181, 86, 54])));
                } else if number == 4 {
                    windows.push(("math", area([118, 175, 180, 50])));
                }
                for (label, bounds) in windows {
                    let d = compare(
                        reference.data().as_chunks::<4>().0,
                        own.pixels().as_chunks::<4>().0,
                        w as usize,
                        bounds,
                    );
                    // Frozen after the first four-scale capture. See decision 0011.
                    let percent = match (name, label) {
                        (_, "chord" | "clip") => [0; 4],
                        (_, "math") => [10, 9, 7, 4],
                        (_, "png") => [0, 18, 11, 11],
                        ("plate", "page") => [3, 2, 2, 1],
                        ("chapter", "page") => [18, 15, 10, 6],
                        ("chord", "page") => [10, 8, 6, 3],
                        _ => unreachable!(),
                    }[step];
                    let case = format!("{name} page {number} at {scale}x, {label}");
                    assert!(
                        d.ink > 0 && d.rgb * 100 <= d.ink * percent,
                        "{case}: {}/{}",
                        d.rgb,
                        d.ink
                    );
                    assert_eq!((d.missing, d.extra), (0, 0), "{case}");
                    let [x, y, width, height] = bounds;
                    let seam = if label == "page" {
                        seams.to_string()
                    } else {
                        String::from("-")
                    };
                    writeln!(report,"{name}\t{number}\t{scale}\t{label}\t{x}\t{y}\t{width}\t{height}\t{}\t{}\t{}\t{}\t{}\t{}\t{seam}",d.count,d.max,d.rgb,d.ink,d.missing,d.extra).unwrap();
                }
            }
        }
    }
    fs::write(out.join("m0c-compare.tsv"), report).unwrap();
}

#[test]
fn analytic_shape_gradient_fixture_matches_independent_typst_sampling() {
    // Original source, no committed reference regenerated. The upstream
    // renderer uses container pixmaps; only small fixtures use it.
    const SOURCE: &str = r##"
#set page(width:420pt,height:435pt,margin:0pt,fill:none)
#let linear(a)=gradient.linear(black,white,space:color.rgb,angle:a)
#place(top+left,dx:10pt,dy:10pt,rect(width:120pt,height:60pt,fill:linear(0deg)))
#place(top+left,dx:150pt,dy:10pt,rect(width:120pt,height:60pt,fill:linear(45deg)))
#place(top+left,dx:290pt,dy:10pt,rect(width:120pt,height:60pt,fill:linear(90deg)))
#place(top+left,dx:10pt,dy:100pt,rect(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb)))
#place(top+left,dx:150pt,dy:100pt,rect(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb,focal-center:(25%,50%))))
#place(top+left,dx:290pt,dy:100pt,rect(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb,focal-radius:10%)))
#place(top+left,dx:10pt,dy:190pt,rect(width:120pt,height:60pt,fill:gradient.linear(rgb("#ff0000"),rgb("#0000ff"),space:color.oklab)))
#place(top+left,dx:150pt,dy:190pt,rect(width:120pt,height:60pt,fill:gradient.linear(rgb("#ff000000"),rgb("#0000ff"),space:color.rgb)))
#place(top+left,dx:290pt,dy:190pt,rect(width:120pt,height:60pt,fill:gradient.linear(rgb("#ff000040"),rgb("#0000ffcc"),space:color.oklab)))
#let parent=gradient.linear(black,white,space:color.rgb,relative:"parent")
#place(top+left,dx:10pt,dy:280pt,rect(width:90pt,height:40pt,fill:parent))
#place(top+left,dx:310pt,dy:280pt,rect(width:90pt,height:40pt,fill:parent))
#place(top+left,dx:210pt,dy:275pt,rotate(90deg,origin:top+left,rect(width:50pt,height:30pt,fill:parent)))
#place(top+left,dx:20pt,dy:345pt,box(width:160pt,height:80pt,clip:true)[
  #place(top+left,dx:10pt,dy:10pt,rect(width:40pt,height:40pt,fill:parent))
  #place(top+left,dx:110pt,dy:10pt,rect(width:70pt,height:40pt,fill:parent))
])
"##;
    let dir = std::env::temp_dir().join(format!(
        "inkfacet-gradient-reference-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("fixture.typ");
    fs::write(&input, SOURCE).unwrap();
    let doc = inkfacet_import_typst::compile(&input, &Default::default()).unwrap();
    fs::remove_file(input).unwrap();
    fs::remove_dir(dir).unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    let scene = doc.import(1, Default::default()).unwrap();
    let page = PreparedPage::new(&scene.scene).unwrap();
    for scale in [1.25_f32, 2.] {
        let req = Request {
            scale,
            ..Default::default()
        };
        let actual = page.render(req).unwrap();
        let reference = official(doc.page(1).unwrap(), scale.into());
        assert_eq!(actual.size(), (reference.width(), reference.height()));
        assert_eq!(quarters(&page, req, &actual), 0);
        let (w, h) = actual.size();
        let a = actual.pixels().as_chunks::<4>().0;
        let b = reference.data().as_chunks::<4>().0;
        let changed = a.iter().zip(b).filter(|(x, y)| x != y).count();
        let (max_index, max_all) = a
            .iter()
            .zip(b)
            .enumerate()
            .map(|(i, (x, y))| {
                (
                    i,
                    x.iter().zip(y).map(|(c, d)| c.abs_diff(*d)).max().unwrap(),
                )
            })
            .max_by_key(|&(_, error)| error)
            .unwrap();
        eprintln!(
            "max whole difference at ({},{}): candidate {:?}, reference {:?}",
            max_index % w as usize,
            max_index / w as usize,
            a[max_index],
            b[max_index]
        );
        let mut max_inner = 0_u8;
        let mut total = 0_u64;
        let mut count = 0_u64;
        // Stay away from path edges where the official rectangle disables
        // AA and samples integer texels; compare true interior colors.
        let mut areas = vec![];
        for row in [10., 100., 190.] {
            for col in [10., 150., 290.] {
                areas.push((col + 8., row + 8., col + 112., row + 52.));
            }
        }
        areas.extend([
            (20., 290., 90., 310.),
            (320., 290., 390., 310.),
            (186., 286., 204., 318.),
            (36., 362., 64., 388.),
            (137., 362., 176., 388.),
        ]);
        for (x0, y0, x1, y1) in areas {
            for y in (y0 * scale) as u32..(y1 * scale) as u32 {
                for x in (x0 * scale) as u32..(x1 * scale) as u32 {
                    let i = (y * w + x) as usize;
                    for k in 0..4 {
                        let error = a[i][k].abs_diff(b[i][k]);
                        max_inner = max_inner.max(error);
                        total += u64::from(error);
                        count += 1;
                    }
                }
            }
        }
        eprintln!(
            "gradient reference {scale}x {w}x{h}: changed {changed}, max all {max_all}, interior max {max_inner}, mean {:.4}, seam 0",
            total as f64 / count as f64
        );
        assert!(
            max_inner <= 8,
            "interior gradient color error exceeds tolerance {max_inner}"
        );
        assert!(total < 3 * count, "excessive average gradient color error");
    }
}

#[cfg(feature = "peak_alloc")]
#[test]
fn large_gradient_viewport_heap_and_surfaces() {
    use inkfacet_render_cpu::{Limits, Surface};
    use inkfacet_scene::{Affine, Gradient, GradientKind, GradientStop, Item, PageScene, Path};
    let rect = |x, y, w, h| Path::Polyline {
        points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
        closed: true,
    };
    let scene = PageScene {
        size: (4096., 4096.),
        background: [255; 4],
        fonts: vec![],
        images: vec![],
        items: vec![Item::Clip(
            rect(0., 0., 4096., 4096.),
            vec![Item::Clip(
                rect(1000., 1000., 2000., 2000.),
                vec![Item::GradientFill(
                    rect(0., 0., 4096., 4096.),
                    Gradient {
                        kind: GradientKind::Linear {
                            start: (0., 0.),
                            end: (1., 0.),
                        },
                        transform: Affine([4096., 0., 0., 4096., 0., 0.]),
                        stops: vec![
                            GradientStop {
                                offset: 0.,
                                rgba: [0., 0., 0., 1.],
                            },
                            GradientStop {
                                offset: 1.,
                                rgba: [1., 1., 1., 1.],
                            },
                        ],
                    },
                )],
            )],
        )],
    };
    let heap = peak_alloc::PeakAlloc;
    let base = heap.current_usage();
    heap.reset_peak_usage();
    let page = PreparedPage::new(&scene).unwrap();
    let after_prepare = heap.current_usage();
    let req = Request {
        scale: 4.,
        region: Some(Region {
            x: 8192,
            y: 8192,
            width: 512,
            height: 512,
        }),
        max_pixels: 512 * 512,
    };
    let explicit = 512 * 512 * 4 + 304 * 304 * 4 + 2 * 304 * 304;
    let mut events = [0; 3];
    let r = page
        .render_with(
            req,
            Limits {
                max_surface_bytes: 512 * 512 * 4,
                max_work_bytes: explicit,
            },
            |kind, w, h| match kind {
                Surface::Target => {
                    assert_eq!((w, h), (512, 512));
                    events[0] += 1;
                }
                Surface::Tile => {
                    assert_eq!((w, h), (304, 304));
                    events[1] += 1;
                }
                Surface::Mask => {
                    assert_eq!((w, h), (304, 304));
                    events[2] += 1;
                }
            },
        )
        .unwrap();
    let peak = heap.peak_usage().saturating_sub(base);
    assert_eq!(events, [1, 4, 8]);
    assert_eq!(r.pixels().len(), 512 * 512 * 4);
    assert_eq!(r.pixels().as_chunks::<4>().0[256 * 512][0], 128);
    eprintln!(
        "large analytic gradient: 4096pt 4x 512px viewport, stops={} B, prepare live delta={} B, surfaces {events:?}, explicit peak={explicit} B, additional Rust heap peak={peak} B",
        2 * std::mem::size_of::<GradientStop>(),
        after_prepare.saturating_sub(base)
    );
    assert!(
        peak < 4 * 1024 * 1024,
        "unexpected container-sized allocation {peak}"
    );
}
