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
