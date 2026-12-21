use inkfacet_import_typst::{Error, Options, compile};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use typst::visualize::{Color, Paint};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-compile-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("src")).unwrap();
        Self(dir)
    }
    fn source(&self, source: &str) -> PathBuf {
        let path = self.0.join("src/book.typ");
        fs::write(&path, source).unwrap();
        path
    }
    fn error(&self, source: &str) -> Error {
        compile(&self.source(source), &Options::default())
            .err()
            .expect("expected failure")
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn physical_order_is_independent_of_counters() {
    let project = Project::new();
    let path = project.source(
        r#"#set page(width: 90.5pt, height: 70pt, margin: 0pt)
#counter(page).update(7)
First
#pagebreak()
#counter(page).update(7)
Second"#,
    );
    let doc = compile(&path, &Options::default()).unwrap();
    assert!(doc.warnings.is_empty());
    assert_eq!(doc.pages(), 2);
    for i in [1, 2] {
        let page = doc.page(i).unwrap();
        assert_eq!(page.number, 7);
        assert_eq!(page.frame.width().to_pt(), 90.5);
        assert_eq!(page.fill_or_white(), Some(Paint::Solid(Color::WHITE)));
    }
    for i in [0, 3, usize::MAX] {
        assert!(matches!(doc.page(i),Err(Error::Page{physical,count:2}) if physical==i));
    }
    let clear = project.source("#set page(fill: none)\nA");
    assert_eq!(
        compile(&clear, &Options::default())
            .unwrap()
            .page(1)
            .unwrap()
            .fill_or_white(),
        None
    );
}

#[test]
fn root_relative_input_is_cached_and_budgeted() {
    let project = Project::new();
    let source = r#"#include "/part.typ"
#include "part.typ"
#assert(datetime.today().year() == 2026)"#;
    let main = project.source(source);
    fs::write(project.0.join("src/part.typ"), "A").unwrap();
    let mut opts = Options {
        max_input_bytes: source.len() as u64 + 1,
        ..Default::default()
    };
    assert_eq!(compile(&main, &opts).unwrap().pages(), 1);
    opts.max_input_bytes -= 1;
    let err = compile(&main, &opts).err().unwrap();
    assert!(err.to_string().contains("1 bytes, 0 remaining"), "{err}");
    opts.max_input_bytes -= 1;
    assert!(matches!(compile(&main, &opts), Err(Error::Input(_))));
}

#[test]
fn diagnostics_report_locations_and_resource_failures() {
    let p = Project::new();
    fs::write(p.0.join("outside.typ"), "outside").unwrap();
    for src in [
        r#"#include "../outside.typ""#,
        r#"#include "/outside.typ""#,
        r#"#include "missing.typ""#,
        r#"#import "@preview/example:1.0.0": *"#,
    ] {
        let err = p.error(src);
        assert!(matches!(err, Error::Compile { .. }), "{err}");
    }
    fs::write(p.0.join("src/bad.png"), "invalid").unwrap();
    assert!(matches!(
        p.error(r#"#image("bad.png")"#),
        Error::Compile { .. }
    ));
    let syntax = p.error("Title\n#let x = (");
    assert!(syntax.to_string().contains("book.typ:2:"), "{syntax}");
    let font = p.error(
        r#"#set text(font: "No Such InkFacet Family")
Oops"#,
    );
    assert!(matches!(font, Error::Font(_)), "{font}");
}

#[cfg(unix)]
#[test]
fn external_symlink_is_refused() {
    let p = Project::new();
    fs::write(p.0.join("outside.typ"), "outside").unwrap();
    std::os::unix::fs::symlink("../outside.typ", p.0.join("src/link.typ")).unwrap();
    let error = p.error(r#"#include "link.typ""#);
    assert!(error.to_string().contains("access denied"), "{error}");
}

#[test]
fn additional_font_files_are_explicit_and_checked() {
    let p = Project::new();
    let main = p.source("Example");
    let opts = Options {
        font_dir: Some(p.0.clone()),
        ..Default::default()
    };
    let font = p.0.join("sample.otf");
    fs::write(&font, b"invalid").unwrap();
    assert!(matches!(compile(&main, &opts), Err(Error::Font(_))));
    fs::write(
        &font,
        include_bytes!("../../../examples/fonts/InkFacetSample.otf"),
    )
    .unwrap();
    assert!(compile(&main, &opts).is_ok());
}
