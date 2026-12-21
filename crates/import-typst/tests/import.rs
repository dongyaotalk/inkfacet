use inkfacet_import_typst::{Document, Error, ImportLimits, Problem, compile};
use inkfacet_render_cpu::{PreparedPage, Raster};
use inkfacet_scene::{Affine, Item, Request};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

#[test]
fn original_marker() {
    let mut mark = tiny_skia::Pixmap::new(12, 12).unwrap();
    for (i, p) in mark.pixels_mut().iter_mut().enumerate() {
        if (i % 12).abs_diff(5) + (i / 12).abs_diff(5) < 6 {
            *p = tiny_skia::PremultipliedColorU8::from_rgba(192, 96, 0, 192).unwrap();
        }
    }
    assert_eq!(
        mark.data(),
        tiny_skia::Pixmap::decode_png(include_bytes!("../../../examples/mark.png"))
            .unwrap()
            .data()
    );
}

fn chord() -> Document {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chord.typ");
    let doc = compile(&p, &Default::default()).unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    doc
}

fn fixture(text: &str) -> Document {
    project(text, |_| {})
}
fn project(text: &str, setup: impl FnOnce(&Path)) -> Document {
    static ID: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "inkfacet-import-{}-{}",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("mark.png"),
        include_bytes!("../../../examples/mark.png"),
    )
    .unwrap();
    fs::write(dir.join("page.typ"), text).unwrap();
    setup(&dir);
    let opts = inkfacet_import_typst::Options {
        font_dir: dir.join("color.otf").exists().then(|| dir.clone()),
        ..Default::default()
    };
    let doc = compile(&dir.join("page.typ"), &opts).unwrap();
    fs::remove_dir_all(dir).unwrap();
    doc
}

fn pixel(r: &Raster, x: u32, y: u32) -> [u8; 4] {
    r.pixels().as_chunks::<4>().0[(r.size().0 * y + x) as usize]
}
fn origins(items: &[Item], x: f32, y: f32, out: &mut Vec<(usize, u16, f32, f32)>) {
    for item in items {
        match item {
            Item::Group {
                transform: Affine([a, b, c, d, tx, ty]),
                items,
            } => {
                assert_eq!((*a, *b, *c, *d), (1., 0., 0., 1.));
                origins(items, x + tx, y + ty, out);
            }
            Item::Glyphs { font, glyphs, .. } => out.extend(
                glyphs
                    .iter()
                    .map(|g| (*font, g.id, g.baseline.0 + x, g.baseline.1 + y)),
            ),
            _ => {}
        }
    }
}

#[test]
fn whole_chord_page_outlives_the_compiler() {
    let imported = chord().import(1, ImportLimits::default()).unwrap();
    typst::comemo::evict(0);
    let c = &imported.counts;
    assert_eq!(
        (c.groups, c.text_runs, c.shapes, c.images, c.links, c.tags),
        (3, 17, 6, 1, 0, 24)
    );
    assert_eq!((c.glyphs, c.items), (44, 51));
    let scene = imported.scene;
    assert_eq!(scene.size, (400., 200.));
    assert_eq!((scene.fonts.len(), scene.images.len()), (3, 1));
    assert_eq!(c.resource_bytes, 1663988 + 12 * 12 * 4);
    let mut glyphs = vec![];
    origins(&scene.items, 0., 0., &mut glyphs);
    assert_eq!(glyphs.len(), 44);
    // Independent A1 inventory, including seven positioned spaces.
    let mut slot = 0;
    let mut actual = glyphs.into_iter();
    for line in include_str!("../../../tools/reference/evidence/manifest.txt").lines() {
        if let Some((name, _)) = line.split_once(" index=") {
            slot = match name.trim() {
                "InkFacetSample-Regular" => 0,
                "LibertinusSerif-Regular" => 1,
                "NewCMMath-Regular" => 2,
                _ => panic!("{line}"),
            };
        } else if line.starts_with("    ") {
            let mut fields = line.split_whitespace();
            let id = fields.next().unwrap().parse::<u16>().unwrap();
            let y = fields.next_back().unwrap().parse::<f32>().unwrap();
            let x = fields.next_back().unwrap().parse::<f32>().unwrap();
            let (font, gid, bx, by) = actual.next().unwrap();
            assert_eq!((font, gid), (slot, id));
            assert!((x - bx).abs() < 0.0001 && (y - by).abs() < 0.0001, "{line}");
        }
    }
    assert!(actual.next().is_none());
    let page = PreparedPage::new(&scene).unwrap();
    drop(scene);
    let draw = |scale| {
        page.render(Request {
            scale,
            ..Default::default()
        })
        .unwrap()
    };
    let first = draw(1.);
    for s in [1, 2, 4] {
        let r = draw(s as f32);
        assert_eq!(r.size(), (400 * s, 200 * s));
        // Check the chord and the radical rule column by column.
        for x in 271 * s..365 * s {
            assert!(
                (136 * s - 1..=136 * s).any(|y| {
                    let [red, green, _, _] = pixel(&r, x, y);
                    red > green.saturating_add(40)
                }),
                "chord gap at {x}"
            );
        }
        for x in 105 * s..174 * s {
            assert!(
                (133 * s..137 * s).any(|y| pixel(&r, x, y)[0] < 200),
                "radical gap at {x}"
            );
        }
        assert_eq!(pixel(&r, 317 * s, 99 * s), [255, 159, 63, 255]);
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../tools/reference/evidence/official-{s}.png"));
        let reference = tiny_skia::Pixmap::load_png(file).unwrap();
        for (name, l, t, w, h) in [
            ("title", 20, 15, 82, 31),
            ("body", 20, 61, 203, 27),
            ("labels", 20, 92, 155, 28),
            ("math", 20, 128, 160, 35),
            ("circle", 248, 31, 140, 139),
            ("chord", 270, 133, 96, 6),
            ("leader", 229, 151, 25, 18),
            ("mark", 312, 94, 12, 12),
        ] {
            let mut ink = 0u64;
            let mut diff = 0u64;
            for y in t * s..(t + h) * s {
                for x in l * s..(l + w) * s {
                    let a = reference.pixel(x, y).unwrap();
                    let b = pixel(&r, x, y);
                    for (v, u) in [a.red(), a.green(), a.blue()].into_iter().zip(b) {
                        ink += u64::from(255 - v);
                        diff += u64::from(v.abs_diff(u));
                    }
                }
            }
            // Font antialiasing and PNG resampling vary between engines.
            // Geometry windows have a tighter tolerance than text and images.
            let factor = match name {
                "chord" | "circle" | "leader" => 40,
                _ => 5,
            };
            if name == "mark" {
                // Separate the native image and enlarged edge from the surrounding circle.
                // Old nearest sampling scored 11155 and 48485 at 2x and 4x locally.
                let ceiling = match s {
                    1 => 0,
                    2 => 10000,
                    4 => 40000,
                    _ => unreachable!(),
                };
                assert!(diff <= ceiling, "marker RGB error at {s}x: {diff}");
            }
            assert!(diff * factor < ink, "{name} at {s}x: {diff}/{ink}");
        }
    }
    assert_eq!(first.pixels(), draw(1.).pixels());
}

#[test]
fn counts_links_without_drawing_and_shares_repeated_images() {
    let doc = fixture(
        r#"#set page(width: 200pt, height: 100pt, margin: 0pt, fill: none)
#link("https://example.org")[A]
#image("mark.png", width: 12pt)
#image("mark.png", width: 24pt)"#,
    );
    let p = doc.import(1, Default::default()).unwrap();
    assert_eq!(p.scene.background, [0; 4]);
    assert!(p.counts.links >= 1 && p.counts.tags > 0);
    assert_eq!((p.counts.images, p.scene.images.len()), (2, 1));
    assert_eq!(&p.scene.images[0].pixels[260..264], &[192, 96, 0, 192]);
}

#[test]
fn limits_charge_before_copying() {
    let doc = chord();
    let n = doc.import(1, Default::default()).unwrap().counts;
    let exact = ImportLimits {
        items: n.items,
        glyphs: n.glyphs,
        segments: n.segments,
        resource_bytes: n.resource_bytes,
        depth: 32,
    };
    doc.import(1, exact).unwrap();
    for (kind, l) in [
        (
            "items",
            ImportLimits {
                items: n.items - 1,
                ..exact
            },
        ),
        (
            "segments",
            ImportLimits {
                segments: n.segments - 1,
                ..exact
            },
        ),
        (
            "glyphs",
            ImportLimits {
                glyphs: 43,
                ..exact
            },
        ),
        (
            "resource bytes",
            ImportLimits {
                resource_bytes: n.resource_bytes - 1,
                ..exact
            },
        ),
        ("group depth", ImportLimits { depth: 0, ..exact }),
    ] {
        let err = doc.import(1, l).err().unwrap();
        assert!(
            matches!(&err,Error::Import{problem:Problem::Limit{kind:k,..},..} if *k==kind),
            "{err}"
        );
    }
}

#[test]
fn unsupported_visible_objects_abort_the_selected_page() {
    for (code, feature) in [
        ("#rect(fill: gradient.linear(red, blue))", "gradient"),
        ("#line(stroke: (dash: \"dashed\"))", "dashed stroke"),
        ("#text(stroke: 1pt)[X]", "text stroke"),
        (
            r#"#image(bytes("<svg xmlns='http://www.w3.org/2000/svg' width='5' height='5'/>"),format:"svg")"#,
            "SVG image",
        ),
    ] {
        let doc = fixture(&format!("OK\n#pagebreak()\nvisible\n{code}"));
        doc.import(1, Default::default()).unwrap();
        let err = doc.import(2, Default::default()).err().unwrap();
        assert!(
            matches!(&err,Error::Import{page:2,path,problem:Problem::Unsupported(what)} if path.starts_with("page/") && *what==feature),
            "{err}"
        );
    }
}

#[test]
fn imports_nested_clip_and_rotation_and_restores_following_sibling() {
    let doc = fixture(
        r##"#set page(width: 100pt, height: 100pt, margin: 0pt, fill: rgb("#112233"))
#place(top+left, dx: 45pt, dy: 10pt, rotate(90deg,origin:top+left,box(width:30pt,height:12pt,clip:true)[
  #place(top+left, dx: 5pt, dy: 3pt,box(width:40pt,height:30pt,clip:true)[
    #place(top+left,rect(width:55pt,height:50pt,fill:white))
  ])
]))
#place(top+left,dx:65pt,dy:16pt,rect(width:10pt,height:10pt,fill:white))"##,
    );
    let p = doc.import(1, Default::default()).unwrap();
    assert!(p.counts.clips >= 2);
    let r = inkfacet_render_cpu::render(&p.scene, Request::default()).unwrap();
    // (5,3)..(30,12) rotates around (45,10) into (33,15)..(42,40).
    for (x, y) in [(34, 16), (41, 39), (68, 20)] {
        assert_eq!(pixel(&r, x, y), [255; 4], "{x},{y}");
    }
    for (x, y) in [(32, 23), (43, 23), (37, 14), (37, 40)] {
        assert_eq!(pixel(&r, x, y), [17, 34, 51, 255], "{x},{y}");
    }
}

#[test]
fn rejects_a_face_advertising_color_instead_of_using_its_outline() {
    // Alter the table directory of a disposable copy, never the bundled face.
    let doc = project(
        r#"#set text(font:"InkFacet Sample")
圆"#,
        |dir| {
            let mut bytes = include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec();
            let start = 12 + 2 * 16;
            assert_eq!(&bytes[start..start + 4], b"GPOS");
            bytes[start..start + 4].copy_from_slice(b"COLR");
            fs::write(dir.join("color.otf"), bytes).unwrap();
        },
    );
    let err = doc.import(1, Default::default()).err().unwrap();
    assert!(
        matches!(&err,Error::Import{page:1,problem:Problem::Unsupported(v),..} if v.contains("color")),
        "{err}"
    );
}

#[test]
fn embedded_pdf_is_an_explicit_error() {
    // Minimal original input for a rejection test, never an export path.
    use std::fmt::Write;
    let doc = project(r#"#image("blank.pdf")"#, |dir| {
        let mut file = "%PDF-1.4\n".to_string();
        let mut xref = "xref\n0 4\n0000000000 65535 f \n".to_string();
        for (i, obj) in [
            "/Type /Catalog /Pages 2 0 R",
            "/Type /Pages /Count 1 /Kids [3 0 R]",
            "/Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Resources << >>",
        ]
        .iter()
        .enumerate()
        {
            writeln!(xref, "{:010} 00000 n ", file.len()).unwrap();
            writeln!(file, "{} 0 obj\n<< {obj} >>\nendobj", i + 1).unwrap();
        }
        let offset = file.len();
        writeln!(
            file,
            "{xref}trailer\n<< /Root 1 0 R /Size 4 >>\nstartxref\n{offset}\n%%EOF"
        )
        .unwrap();
        fs::write(dir.join("blank.pdf"), file).unwrap();
    });
    let err = doc.import(1, Default::default()).err().unwrap();
    assert!(
        matches!(
            &err,
            Error::Import {
                page: 1,
                problem: Problem::Unsupported("PDF image"),
                ..
            }
        ),
        "{err}"
    );
}
