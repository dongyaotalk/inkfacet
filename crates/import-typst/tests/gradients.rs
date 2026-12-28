//! Original Typst fixtures with independent interior color arithmetic.
use inkfacet_import_typst::{Document, Error, ImportLimits, Options, Problem, compile};
use inkfacet_render_cpu::{PreparedPage, Raster};
use inkfacet_scene::{Color, Gradient, Item, Request};
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

fn project(source: &str) -> Document {
    static ID: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "inkfacet-gradient-{}-{}",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("main.typ");
    fs::write(&file, source).unwrap();
    let result = compile(&file, &Options::default());
    fs::remove_file(&file).unwrap();
    fs::remove_dir(&dir).unwrap();
    let doc = result.unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    doc
}
fn pixel(r: &Raster, x: f32, y: f32, scale: f32) -> Color {
    let i = (y * scale) as usize * r.size().0 as usize + (x * scale) as usize;
    r.pixels().as_chunks::<4>().0[i]
}
fn near(actual: Color, expected: Color, tolerance: u8) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| a.abs_diff(b) <= tolerance),
        "{actual:?} != {expected:?} (tol {tolerance})"
    );
}
fn fills<'a>(items: &'a [Item], out: &mut Vec<&'a Gradient>) {
    for i in items {
        match i {
            Item::Group { items, .. } | Item::Clip(_, items) => fills(items, out),
            Item::GradientFill(_, g) => out.push(g),
            _ => {}
        }
    }
}

#[test]
fn real_self_relative_linear_angles_ellipse_focus_and_fill_order() {
    let doc = project(
        r#"#set page(width: 420pt, height: 240pt, margin: 0pt)
#let g(a) = gradient.linear(black,white,space:color.rgb,angle:a)
#place(top+left,dx:10pt,dy:10pt,rect(width:120pt,height:60pt,fill:g(0deg),stroke:2pt+red))
#place(top+left,dx:150pt,dy:10pt,rect(width:120pt,height:60pt,fill:g(45deg)))
#place(top+left,dx:290pt,dy:10pt,rect(width:120pt,height:60pt,fill:g(90deg)))
#place(top+left,dx:10pt,dy:100pt,rect(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb)))
#place(top+left,dx:150pt,dy:100pt,rect(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb,focal-center:(25%,50%))))
#place(top+left,dx:290pt,dy:100pt,rect(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb,focal-radius:10%)))"#,
    );
    let imported = doc.import(1, Default::default()).unwrap();
    let mut gs = vec![];
    fills(&imported.scene.items, &mut gs);
    assert_eq!(gs.len(), 6);
    assert!(gs.iter().all(|g| g.stops.len() == 2));
    assert_eq!(
        imported.counts.resource_bytes,
        12 * std::mem::size_of::<inkfacet_scene::GradientStop>()
    );
    let prepared = PreparedPage::new(&imported.scene).unwrap();
    for scale in [1.25, 2.] {
        let r = prepared
            .render(Request {
                scale,
                ..Default::default()
            })
            .unwrap();
        let at = |x, y| pixel(&r, x, y, scale);
        for (x, y, v, tol) in [
            (40., 40., 64, 2),
            (100., 40., 191, 2),
            // 45 degrees in a 2:1 container maps to t=(x+y)/(w+h).
            (180., 25., 64, 2),
            (240., 55., 191, 2),
            (350., 25., 64, 3),
            (350., 55., 191, 3),
            (70., 130., 0, 6),
            (100., 130., 128, 4),
            (70., 145., 128, 5),
            (180., 130., 0, 6),
            (225., 130., 128, 4),
            (267., 102., 255, 2),
            (350., 130., 0, 3),
            (386., 130., 128, 4),
        ] {
            near(at(x, y), [v, v, v, 255], tol);
        }
        let border = at(10., 40.);
        assert!(
            border[0] > 150 && border[0] > border[1] + 60,
            "paint order {border:?}"
        );
    }
}

#[test]
fn parent_gradient_uses_actual_hard_container_and_soft_transform() {
    let doc = project(
        r#"#set page(width: 400pt, height: 280pt, margin: 0pt)
#let g=gradient.linear(black,white,space:color.rgb,relative:"parent")
#place(top+left,dx:20pt,dy:20pt,rect(width:60pt,height:40pt,fill:g))
#place(top+left,dx:320pt,dy:20pt,rect(width:60pt,height:40pt,fill:g))
#place(top+left,dx:200pt,dy:80pt,rotate(90deg,origin:top+left,rect(width:50pt,height:30pt,fill:g)))
#place(top+left,dx:20pt,dy:170pt,box(width:160pt,height:80pt,clip:true)[
  #place(top+left,dx:10pt,dy:10pt,rect(width:40pt,height:40pt,fill:g))
  #place(top+left,dx:110pt,dy:10pt,rect(width:70pt,height:40pt,fill:g))
])"#,
    );
    let p = doc.import(1, Default::default()).unwrap();
    let mut gs = vec![];
    fills(&p.scene.items, &mut gs);
    eprintln!(
        "parent local maps {:?}",
        gs.iter().map(|g| g.transform.0).collect::<Vec<_>>()
    );
    assert_eq!(gs.len(), 5);
    let page = PreparedPage::new(&p.scene).unwrap();
    for scale in [1.25, 2.] {
        let r = page
            .render(Request {
                scale,
                ..Default::default()
            })
            .unwrap();
        let at = |x, y| pixel(&r, x, y, scale);
        // Sibling shapes share page x; the rotated item remains in the same
        // page-relative color field instead of rotating with its own bbox.
        for (x, y, v) in [
            (50., 40., 32),
            (350., 40., 223),
            (185., 100., 118),
            (50., 200., 48),
            (150., 200., 207),
        ] {
            near(at(x, y), [v, v, v, 255], 3);
        }
        near(at(185., 200.), [255; 4], 0); // clipped by the 160 pt box
    }
}

#[test]
fn actual_oklab_conversion_alpha_and_resource_limits() {
    let doc = project(
        r##"#set page(width: 240pt, height: 100pt, margin: 0pt, fill:none)
#place(top+left,dx:10pt,dy:10pt,rect(width:100pt,height:60pt,fill:gradient.linear(rgb("#ff0000"),rgb("#0000ff"),space:color.oklab)))
#place(top+left,dx:130pt,dy:10pt,rect(width:100pt,height:60pt,fill:gradient.linear(rgb("#ff000000"),rgb("#0000ff"),space:color.rgb)))"##,
    );
    let p = doc.import(1, Default::default()).unwrap();
    let mut gs = vec![];
    fills(&p.scene.items, &mut gs);
    assert_eq!(gs.len(), 2);
    assert!(gs[0].stops.len() > 2);
    assert_eq!(gs[1].stops.len(), 2);
    assert!(gs[0].stops.len() <= Gradient::MAX_STOPS);
    eprintln!("Oklab intermediate stops: {}", gs[0].stops.len());
    let bytes = p.counts.resource_bytes;
    assert!(bytes > 4 * std::mem::size_of::<inkfacet_scene::GradientStop>());
    assert!(matches!(
        doc.import(
            1,
            ImportLimits {
                resource_bytes: bytes - 1,
                ..Default::default()
            }
        ),
        Err(Error::Import {
            problem: Problem::Limit {
                kind: "resource bytes",
                ..
            },
            ..
        })
    ));
    let page = PreparedPage::new(&p.scene).unwrap();
    for scale in [1.25, 2.] {
        let r = page
            .render(Request {
                scale,
                ..Default::default()
            })
            .unwrap();
        near(pixel(&r, 60., 40., scale), [140, 83, 162, 255], 5);
        near(pixel(&r, 180., 40., scale), [64, 0, 64, 128], 3);
        assert_eq!(pixel(&r, 5., 5., scale), [0; 4]);
    }
}

#[test]
fn unsupported_gradient_forms_reject_the_physical_page() {
    for (source, expected) in [
        ("#rect(fill:gradient.conic(red,blue))", "conic gradient"),
        (
            "#rect(fill:gradient.linear(red,blue).sharp(4))",
            "sharp gradient",
        ),
        (
            "#rect(fill:gradient.linear((red,0%),(red,50%),(blue,50%),(blue,100%)))",
            "discontinuous or excessive gradient stops",
        ),
        (
            "#rect(fill:gradient.linear(red,blue,space:color.hsl))",
            "gradient mixing space",
        ),
        ("#rect(stroke:gradient.linear(red,blue))", "stroke gradient"),
        ("#text(fill:gradient.linear(red,blue))[a]", "text gradient"),
        (
            "#set page(fill:gradient.linear(red,blue))\nA",
            "page background gradient",
        ),
        (
            "#rect(fill:gradient.radial(red,blue,center:(50%,50%),focal-center:(25%,50%),focal-radius:10%))",
            "offset radial focal disk",
        ),
        (
            "#rect(fill:gradient.linear(..(red,blue)*257))",
            "discontinuous or excessive gradient stops",
        ),
        (
            "#let spot=color.spot(\"spotX\",red)\n#rect(fill:gradient.linear(spot.tint(0%),spot.tint(100%),space:spot))",
            "spot-color gradient",
        ),
    ] {
        let doc = project(source);
        let err = doc
            .import(1, Default::default())
            .err()
            .expect("unsupported gradient accepted");
        assert!(
            matches!(err,Error::Import{page:1,problem:Problem::Unsupported(what),..} if what==expected),
            "{source}: {err}"
        );
    }
}

#[test]
fn actual_large_typst_page_imports_and_draws_only_the_requested_window() {
    use inkfacet_render_cpu::{Limits, Surface};
    use inkfacet_scene::Region;
    let doc = project(
        "#set page(width:4096pt,height:4096pt,margin:0pt)\n#rect(width:4096pt,height:4096pt,fill:gradient.linear(black,white,space:color.rgb))",
    );
    let p = doc.import(1, Default::default()).unwrap();
    assert_eq!(p.scene.size, (4096., 4096.));
    assert_eq!(
        p.counts.resource_bytes,
        2 * std::mem::size_of::<inkfacet_scene::GradientStop>()
    );
    assert!(p.scene.images.is_empty());
    let prepared = PreparedPage::new(&p.scene).unwrap();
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
    let mut events = vec![];
    let r = prepared
        .render_with(
            req,
            Limits {
                max_surface_bytes: 512 * 512 * 4,
                max_work_bytes: 512 * 512 * 4 + 304 * 304 * 4,
            },
            |k, w, h| events.push((k, w, h)),
        )
        .unwrap();
    assert_eq!(r.size(), (512, 512));
    assert_eq!(
        events,
        [
            (Surface::Target, 512, 512),
            (Surface::Tile, 304, 304),
            (Surface::Tile, 304, 304),
            (Surface::Tile, 304, 304),
            (Surface::Tile, 304, 304)
        ]
    );
    near(
        r.pixels().as_chunks::<4>().0[256 * 512],
        [128, 128, 128, 255],
        1,
    );
}

#[test]
fn imported_ellipse_uses_tight_shape_bounds_and_clips_fill() {
    let doc = project(
        r#"#set page(width: 150pt,height:100pt,margin:0pt,fill:none)
#place(top+left,dx:10pt,dy:20pt,ellipse(width:120pt,height:60pt,fill:gradient.radial(black,white,space:color.rgb)))"#,
    );
    let p = doc.import(1, Default::default()).unwrap();
    let page = PreparedPage::new(&p.scene).unwrap();
    for scale in [1.25, 2.] {
        let r = page
            .render(Request {
                scale,
                ..Default::default()
            })
            .unwrap();
        near(pixel(&r, 70., 50., scale), [0, 0, 0, 255], 6);
        near(pixel(&r, 100., 50., scale), [128, 128, 128, 255], 4);
        near(pixel(&r, 70., 65., scale), [128, 128, 128, 255], 5);
        assert_eq!(pixel(&r, 12., 22., scale), [0; 4]);
    }
}
