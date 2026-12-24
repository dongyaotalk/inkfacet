//! Independent, fixed-input experiments. Never link this tool into the CLI.
mod compare;
mod m0c;
mod measure;
mod profile;
mod replay;
mod viewport;
mod world;

use std::{fmt::Write, fs, path::Path};
use typst::{
    layout::{Frame, FrameItem, Point},
    text::TextItem,
    utils::Scalar,
};
use typst_layout::Page;

fn official(page: &Page, scale: f64) -> tiny_skia::Pixmap {
    typst_render::render(
        page,
        &typst_render::RenderOptions {
            pixel_per_pt: Scalar::new(scale),
            render_bleed: false,
        },
    )
}

// This closed fixture permits translation only. Refuse unexpected group semantics.
fn walk(frame: &Frame, origin: Point, visit: &mut impl FnMut(Point, &FrameItem)) {
    for (pos, item) in frame.items() {
        let at = origin + *pos;
        visit(at, item);
        if let FrameItem::Group(group) = item {
            assert!(group.transform.is_identity() && group.clip.is_none());
            walk(&group.frame, at, visit);
        }
    }
}

fn describe(text: &TextItem, mut pen: Point, report: &mut String) {
    let font = text.font.font();
    assert!(!text.font.ttf().is_variable());
    let name = font.post_script_name().unwrap();
    writeln!(
        report,
        "  {name} index={} size={:.4}pt {:?}",
        font.index(),
        text.size.to_pt(),
        text.text
    )
    .unwrap();
    for glyph in &text.glyphs {
        assert_ne!(glyph.id, 0, "missing glyph in {:?}", text.text);
        let x = pen.x + glyph.x_offset.at(text.size);
        let y = pen.y - glyph.y_offset.at(text.size);
        writeln!(
            report,
            "    {} {:?} {:.5} {:.5}",
            glyph.id,
            &text.text[glyph.range()],
            x.to_pt(),
            y.to_pt()
        )
        .unwrap();
        pen.x += glyph.x_advance.at(text.size);
        pen.y -= glyph.y_advance.at(text.size);
    }
}

fn manifest(page: &Page) -> String {
    let size = page.frame.size();
    let mut report = format!(
        "page 1 {} x {} pt, warnings 0\n",
        size.x.to_pt(),
        size.y.to_pt()
    );
    let mut counts = [0; 6];
    let mut glyphs = 0;
    walk(&page.frame, Point::zero(), &mut |at, item| {
        let index = match item {
            FrameItem::Group(_) => 0,
            FrameItem::Text(text) => {
                describe(text, at, &mut report);
                glyphs += text.glyphs.len();
                1
            }
            FrameItem::Shape(..) => 2,
            FrameItem::Image(..) => 3,
            FrameItem::Link(..) => 4,
            FrameItem::Tag(_) => 5,
        };
        if matches!(index, 2 | 3) {
            writeln!(
                report,
                "  {} {:.5} {:.5}",
                if index == 2 { "shape" } else { "image" },
                at.x.to_pt(),
                at.y.to_pt()
            )
            .unwrap();
        }
        counts[index] += 1;
    });
    writeln!(
        report,
        "group text shape image link tag = {counts:?}, glyphs = {glyphs}"
    )
    .unwrap();
    report
}

fn references(out: &Path) {
    let page = world::compile(world::CHORD);
    let report = manifest(&page);
    typst::comemo::evict(0);
    assert_eq!(report, manifest(&world::compile(world::CHORD)));
    print!("{report}");
    fs::write(out.join("manifest.txt"), report).unwrap();
    for scale in [1, 2, 4] {
        let pix = official(&page, scale.into());
        assert_eq!((pix.width(), pix.height()), (400 * scale, 200 * scale));
        pix.save_png(out.join(format!("official-{scale}.png")))
            .unwrap();
    }
    for (source, bg) in [
        (include_str!("../fixtures/dark.typ"), [17, 34, 51, 255]),
        (include_str!("../fixtures/clear.typ"), [0; 4]),
    ] {
        let pix = official(&world::compile(source), 1.);
        assert_eq!((pix.width(), pix.height()), (24, 16));
        assert_eq!(&pix.data()[..4], &bg);
        assert_eq!(
            pix.pixel(12, 8).unwrap(),
            tiny_skia::PremultipliedColorU8::from_rgba(255, 255, 255, 255).unwrap()
        );
    }
}

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--compare-m0c")) {
        let out = std::env::args_os().nth(2).expect("new output directory");
        compare::run(Path::new(&out));
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--profile-glyphs")) {
        let out = std::env::args_os().nth(2).expect("new output directory");
        profile::run(Path::new(&out));
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--m0c")) {
        let mut args = std::env::args().skip(2);
        m0c::run(&args.next().unwrap(), &args.next().unwrap());
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--measure")) {
        measure::run(&std::env::args().nth(2).expect("missing route"));
        return;
    }
    let dir = std::env::args_os()
        .nth(1)
        .expect("provide a new output directory");
    let out = Path::new(&dir);
    fs::create_dir(out).expect("output directory must be new");
    references(out);
    replay::experiment(out);
    viewport::experiment(out);
}

#[test]
fn official_page_keeps_the_diagram_and_all_three_faces() {
    let page = world::compile(world::CHORD);
    let mut faces = std::collections::BTreeSet::new();
    walk(&page.frame, Point::zero(), &mut |_, item| {
        if let FrameItem::Text(text) = item {
            faces.insert(text.font.font().info().family.to_string());
        }
    });
    assert_eq!(faces.len(), 3, "{faces:?}");
    // Sample inside strokes at high resolution, independently of the saved PNG.
    let pix = official(&page, 4.);
    let sample = |x: u32, y: u32| pix.pixel(x * 4u32, y * 4u32).unwrap();
    let opaque = |r, g, b| tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    assert_eq!(sample(318, 40), opaque(0, 120, 117));
    assert_eq!(sample(300, 136), opaque(184, 66, 34));
    assert_eq!(sample(300, 120), opaque(255, 255, 255));
    assert!(sample(317, 99).red() > 200 && sample(317, 99).blue() < 100);
}
