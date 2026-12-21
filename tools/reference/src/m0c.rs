//! Each route and scale sequence starts in a new process. Heap instrumentation
//! runs separately, since tracking reallocations changes allocator behaviour.
use crate::{official, replay, viewport};
use inkfacet_import_typst::{Document, Options, compile};
use inkfacet_render_cpu::{PreparedPage, Surface};
use inkfacet_scene::{Region, Request};
use std::{hint::black_box, path::Path};

#[cfg(feature = "peak_alloc")]
#[global_allocator]
static HEAP: peak_alloc::PeakAlloc = peak_alloc::PeakAlloc;

#[cfg(feature = "peak_alloc")]
fn current() -> usize {
    HEAP.current_usage()
}
#[cfg(not(feature = "peak_alloc"))]
fn current() -> usize {
    0
}

// In a heap build the reported value is additional peak live bytes.
// In the normal build it is elapsed nanoseconds.
fn measure<T>(f: impl FnOnce() -> T) -> (T, u128) {
    #[cfg(feature = "peak_alloc")]
    {
        let baseline = current();
        HEAP.reset_peak_usage();
        let value = black_box(f());
        (value, HEAP.peak_usage().saturating_sub(baseline) as u128)
    }
    #[cfg(not(feature = "peak_alloc"))]
    {
        let now = std::time::Instant::now();
        let value = black_box(f());
        (value, now.elapsed().as_nanos())
    }
}

fn resident() -> u64 {
    if !cfg!(feature = "peak_alloc") {
        return 0;
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap()
        * 1024
}

pub fn document(source: &str) -> Document {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let path = if source == "scroll.typ" {
        Path::new(source).to_owned()
    } else {
        examples.join(source)
    };
    let options = Options {
        font_dir: (source != "chord.typ").then(|| examples.join("chapter")),
        ..Default::default()
    };
    let doc = compile(&path, &options).unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    doc
}

fn list(values: &[u128]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

// No PNG or disk I/O between the first and twentieth draw.
fn series<T>(
    mut draw: impl FnMut(usize) -> T,
    encode: impl Fn(&T) -> Vec<u8>,
) -> (String, String, u128) {
    let mut batch = [0; 20];
    for (i, v) in batch.iter_mut().enumerate() {
        *v = measure(|| drop(black_box(draw(i)))).1;
    }
    for i in 0..5 {
        drop(black_box(draw(i)))
    }
    let warm: [u128; 50] = std::array::from_fn(|i| measure(|| drop(black_box(draw(i)))).1);
    let frame = draw(0);
    let (bytes, png) = measure(|| encode(&frame));
    assert!(!bytes.is_empty());
    (list(&batch), list(&warm), png)
}

pub fn run(route: &str, mode: &str) {
    let (source, physical) = match route {
        "chapter" | "official-chapter" => ("chapter/chapter.typ", 4),
        "scroll" => ("scroll.typ", 1),
        "giant" => ("chapter/plate.typ", 2),
        "official" | "owned" | "crop" | "window" | "region" => ("chord.typ", 1),
        _ => panic!("unknown fixed workload"),
    };
    let owned = matches!(route, "chapter" | "owned" | "region" | "scroll" | "giant");
    assert!(matches!(mode, "fixed" | "zoom"));
    let initial = current();
    let (doc, compile) = measure(|| document(source));
    let width = doc.page(physical).unwrap().frame.width().to_pt();
    let height = doc.page(physical).unwrap().frame.height().to_pt();
    if route == "scroll" {
        assert_eq!(doc.pages(), 1);
        assert!(height > 1800.)
    }
    let compiled = current();
    let mut copy = 0;
    let prepare;
    let mut resources = 0;
    let mut glyphs = 0;
    let mut surfaces = 0;
    let mut first_size = (0, 0);
    let drop_cost;
    let setup_peak;
    let live;
    let rss;
    let scale = |i: usize| {
        if route == "giant" {
            4
        } else if mode == "fixed" {
            2
        } else {
            [2, 1, 4, 2][i % 4]
        }
    };
    let (batch, warm, png) = if owned {
        let (imported, c) = measure(|| doc.import(physical, Default::default()).unwrap());
        copy = c;
        let copy_peak = compiled + c as usize;
        resources = imported.counts.resource_bytes;
        glyphs = imported.counts.glyphs;
        let size = imported.scene.size;
        let baseline = current();
        let (page, p) = measure(|| PreparedPage::new(&imported.scene).unwrap());
        prepare = p;
        setup_peak = copy_peak.max(baseline + p as usize);
        drop_cost = measure(|| {
            drop((imported, doc));
            typst::comemo::evict(0);
        })
        .1;
        live = current();
        rss = resident();
        series(
            |i| {
                let s = scale(i);
                let mut req = Request {
                    scale: if route == "scroll" && s == 1 {
                        1.25
                    } else {
                        s as f32
                    },
                    ..Default::default()
                };
                req.region = match route {
                    "region" => Some(replay::column(s)),
                    "giant" => Some(Region {
                        x: 7936,
                        y: 7936,
                        width: 512,
                        height: 512,
                    }),
                    "scroll" => {
                        let full = req.target(size).unwrap();
                        let side = 512;
                        assert!(full.width >= side);
                        Some(Region {
                            x: (full.width - side) / 2,
                            y: if i % 2 == 0 { 0 } else { full.height - 512 },
                            width: side,
                            height: 512,
                        })
                    }
                    _ => None,
                };
                // These source pages have depth zero, except giant (one mask).
                let mut largest = [0; 3];
                let frame = page
                    .render_with(req, Default::default(), |kind, w, h| {
                        let (index, channels) = match kind {
                            Surface::Target => (0, 4),
                            Surface::Tile => (1, 4),
                            Surface::Mask => (2, 1),
                        };
                        largest[index] = largest[index].max(u64::from(w) * u64::from(h) * channels);
                    })
                    .unwrap();
                if i == 0 {
                    surfaces = largest.iter().sum::<u64>();
                    first_size = frame.size()
                }
                frame
            },
            |r| r.png().unwrap(),
        )
    } else {
        let (page, snapshot) = measure(|| doc.page(physical).unwrap().clone());
        prepare = snapshot;
        setup_peak = compiled + snapshot as usize;
        drop_cost = measure(|| {
            drop(doc);
            typst::comemo::evict(0);
        })
        .1;
        live = current();
        rss = resident();
        series(
            |i| {
                let s = scale(i);
                let r = replay::column(s);
                let pix = match route {
                    "crop" => replay::crop(&official(&page, s.into()), r),
                    "window" => official(&viewport::window(&page, r, s.into()), s.into()),
                    _ => official(&page, s.into()),
                };
                if i == 0 {
                    first_size = (pix.width(), pix.height())
                }
                pix
            },
            |pix| pix.encode_png().unwrap(),
        )
    };
    let (w, h) = first_size;
    if cfg!(feature = "peak_alloc") {
        let compile = compile + initial as u128;
        println!("{compile}\t{setup_peak}\t{live}\t{rss}\t{batch}\t{warm}\t{png}");
    } else {
        println!(
            "{width:.3}\t{height:.3}\t{w}\t{h}\t{resources}\t{glyphs}\t{surfaces}\t{compile}\t{copy}\t{prepare}\t{drop_cost}\t{batch}\t{warm}\t{png}"
        );
    }
}
