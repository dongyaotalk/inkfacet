use inkfacet_import_typst::compile;
use inkfacet_render_cpu::{Raster, render};
use inkfacet_scene::Request;
use std::fs;

fn sample(width: u32, mode: &str) -> Raster {
    let dir = std::env::temp_dir()
        .join(format!("inkfacet-png-{}-{width}-{mode}", std::process::id()).replace('"', ""));
    fs::create_dir(&dir).unwrap();
    let mut png = tiny_skia::Pixmap::new(4, 4).unwrap();
    for (i, p) in png.pixels_mut().iter_mut().enumerate() {
        if (i / 4 + i % 4) % 2 == 0 {
            *p = tiny_skia::PremultipliedColorU8::from_rgba(255, 0, 0, 255).unwrap()
        }
    }
    png.save_png(dir.join("checker.png")).unwrap();
    let input = dir.join("main.typ");
    fs::write(
        &input,
        format!(
            r#"#set page(width:16pt,height:16pt,margin:0pt,fill:none)
#place(top+left,image("checker.png",width:{width}pt,scaling:{mode}))"#
        ),
    )
    .unwrap();
    let doc = compile(&input, &Default::default()).unwrap();
    fs::remove_dir_all(dir).unwrap();
    let p = doc.import(1, Default::default()).unwrap();
    assert_eq!(p.counts.images, 1);
    render(&p.scene, Request::default()).unwrap()
}

#[test]
fn checker_reduction_conserves_premultiplied_coverage() {
    let p = sample(1, "auto");
    assert_eq!(&p.pixels()[..4], &[128, 0, 0, 128]);
    let small = sample(2, "auto");
    for i in [0, 1, 16, 17] {
        assert_eq!(&small.pixels()[4 * i..4 * i + 4], &[128, 0, 0, 128])
    }
}

#[test]
fn interpolation_respects_explicit_policy_and_preserves_native_pixels() {
    let p = sample(8, "auto");
    assert_eq!(&p.pixels()[4..8], &[191, 0, 0, 191]);
    assert_eq!(&p.pixels()[8..12], &[64, 0, 0, 64]);
    assert!(p.pixels() == sample(8, r#""smooth""#).pixels());
    assert_eq!(
        &sample(8, r#""pixelated""#).pixels()[4..8],
        &[255, 0, 0, 255]
    );
    assert!(sample(4, "auto").pixels() == sample(4, r#""pixelated""#).pixels());
}
