use inkfacet_scene::Request;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tiny_skia::Pixmap;

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-render-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn run(&self, input: &Path, output: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_inkfacet"))
            .current_dir(&self.0)
            .arg("render")
            .arg(input)
            .arg(output)
            .args(args)
            .output()
            .unwrap()
    }
    fn source(&self, src: &str) {
        fs::write(self.0.join("book.typ"), src).unwrap()
    }
    fn fail(&self, options: &[&str], code: i32, message: &str) {
        let out = self.run(Path::new("book.typ"), "page.png", options);
        let error = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{options:?}: {error}");
        assert!(error.contains(message), "{error} (expected {message})");
        assert!(!self.0.join("page.png").exists());
        assert!(fs::read_dir(&self.0).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".inkfacet-")
        }));
    }
    fn image(&self, input: &Path, options: &[&str]) -> Pixmap {
        let out = self.run(input, "page.png", options);
        assert!(
            out.status.success(),
            "{:?}: {}",
            options,
            String::from_utf8_lossy(&out.stderr)
        );
        Pixmap::load_png(self.0.join("page.png")).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}

#[test]
fn default_png_matches_owned_page_and_explicit_font_directory() {
    let p = Project::new();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let input = examples.join("chord.typ");
    let image = p.image(&input, &[]);
    assert_eq!((image.width(), image.height()), (800, 400));
    let doc = inkfacet_import_typst::compile(&input, &Default::default()).unwrap();
    let scene = doc.import(1, Default::default()).unwrap().scene;
    let expected = inkfacet_render_cpu::render(
        &scene,
        Request {
            scale: 2.,
            ..Request::default()
        },
    )
    .unwrap();
    assert_eq!(image.data(), expected.pixels());
    let fonts = examples.join("fonts");
    let small = Project::new().image(
        &input,
        &["--scale", "1", "--font-dir", fonts.to_str().unwrap()],
    );
    assert_eq!((small.width(), small.height()), (400, 200));
    assert!(small.pixel(318, 100).unwrap().red() > 200);
    assert!(small.pixel(318, 100).unwrap().blue() < 200);
}

#[test]
fn repeated_logical_page_and_transparent_color() {
    let p = Project::new();
    p.source(
        r##"#set page(width: 80pt, height: 50pt, margin: 0pt, fill: red)
#counter(page).update(7)
First
#pagebreak()
#set page(fill: rgb("#ff000080"))
#counter(page).update(7)
Second"##,
    );
    p.fail(&["--page", "3"], 3, "physical page 3 outside 1..=2");
    let img = p.image(Path::new("book.typ"), &["--page", "2", "--scale", "1.25"]);
    assert_eq!((img.width(), img.height()), (100, 63));
    assert_eq!(&img.data()[img.data().len() - 4..], &[128, 0, 0, 128]);
}

#[test]
fn rejects_bad_arguments_before_compilation() {
    let p = Project::new();
    for flags in [
        &["--page", "0"][..],
        &["--page", "-2"],
        &["--scale", "inf"],
        &["--scale", "NaN"],
        &["--scale", "0"],
        &["--max-work-bytes", "0"],
        &["--page", "1", "--page", "1"],
        &["--font-dir"],
        &["--typo", "4"],
    ] {
        p.fail(flags, 2, "arguments")
    }
}

#[test]
fn preserves_diagnostics_and_rejects_incomplete_pages() {
    let p = Project::new();
    p.fail(&[], 3, "input:");
    fs::write(p.0.join("bad.png"), "bad").unwrap();
    for (source, error) in [
        ("A\n#let x = (", "book.typ:2:"),
        (r#"#include "../outside.typ""#, "compile:"),
        (r#"#import "@preview/example:1.0.0": *"#, "compile:"),
        (r#"#image("bad.png")"#, "bad.png"),
        (
            r#"#set text(font:"Missing Family"); X"#,
            "unknown font family",
        ),
        (
            "A\n#rect(fill: gradient.conic(red, blue))",
            "unsupported conic gradient",
        ),
    ] {
        p.source(source);
        p.fail(&[], 3, error);
    }
}

#[test]
fn enforces_input_resource_target_and_encoding_limits() {
    let p = Project::new();
    p.source("#set page(width: 80pt, height: 50pt, margin: 0pt)\nA");
    p.fail(&["--max-input-bytes", "1"], 3, "1 remaining");
    p.fail(&["--max-resource-bytes", "1"], 3, "resource bytes");
    p.fail(&["--max-pixels", "15999"], 4, "16000 pixels");
    // 160 × 100 RGBA target, four scanlines, a 4 KiB chunk.
    p.fail(&["--max-work-bytes", "70655"], 4, "70656 bytes");
    p.image(
        Path::new("book.typ"),
        &["--max-pixels", "16000", "--max-work-bytes", "70656"],
    );
}

#[test]
fn protects_input_existing_output_and_invalid_parent() {
    let p = Project::new();
    p.source("A");
    fs::write(p.0.join("existing.png"), "kept").unwrap();
    for (name, code) in [
        ("book.typ", 2),
        ("existing.png", 5),
        ("book.typ/file.png", 5),
    ] {
        let out = p.run(Path::new("book.typ"), name, &[]);
        assert_eq!(out.status.code(), Some(code));
        assert!(String::from_utf8_lossy(&out.stderr).contains(name));
    }
    assert_eq!(fs::read(p.0.join("book.typ")).unwrap(), b"A");
    assert_eq!(fs::read(p.0.join("existing.png")).unwrap(), b"kept");
    assert_eq!(fs::read_dir(&p.0).unwrap().count(), 2);
}

#[test]
fn renders_actual_linear_and_radial_gradient_page_and_keeps_failures() {
    let p = Project::new();
    p.source(r#"#set page(width: 120pt, height: 100pt, margin: 0pt)
#place(top+left,dx:10pt,dy:10pt,rect(width:100pt,height:30pt,fill:gradient.linear(black,white,space:color.rgb)))
#place(top+left,dx:10pt,dy:50pt,rect(width:100pt,height:40pt,fill:gradient.radial(black,white,space:color.rgb)))"#);
    let r = p.image(Path::new("book.typ"), &["--scale", "2"]);
    assert_eq!((r.width(), r.height()), (240, 200));
    assert!(r.pixel(70, 40).unwrap().red().abs_diff(64) <= 2);
    assert!(r.pixel(170, 40).unwrap().red().abs_diff(191) <= 2);
    assert!(r.pixel(120, 140).unwrap().red() <= 5);
    assert!(r.pixel(170, 140).unwrap().red().abs_diff(128) <= 5);
    let bad = Project::new();
    bad.source("#rect(fill: gradient.linear(red,blue).sharp(4))");
    bad.fail(&[], 3, "unsupported sharp gradient");
    let resource = Project::new();
    resource.source("#rect(fill: gradient.linear(black,white,space:color.rgb))");
    resource.fail(&["--max-resource-bytes", "39"], 3, "resource bytes");
}
