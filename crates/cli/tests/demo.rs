use std::{fs, process::Command};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_inkfacet"))
}

#[test]
fn renders_a_scaled_page_and_respects_existing_files() {
    let path = std::env::temp_dir().join(format!("inkfacet-demo-{}.png", std::process::id()));
    let result = cli()
        .arg("demo")
        .arg(&path)
        .args(["--scale", "2"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(&path).unwrap();
    let ignored = cli().arg("demo").arg(&path).output().unwrap();
    let still_there = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(!ignored.status.success());
    assert_eq!(still_there, bytes);
    let image = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
    assert_eq!((image.width(), image.height()), (1920, 1080));
    // Independently check each title glyph and the unbroken chord, excluding its midpoint.
    for left in [110, 268, 426] {
        let ink = (left..left + 140)
            .flat_map(|x| (350..490).map(move |y| (x, y)))
            .filter(|&(x, y)| image.pixel(x, y).unwrap().red() < 70)
            .count();
        assert!(ink > 1000, "missing title outline at {left}");
    }
    for x in (1160..1390).chain(1420..1650) {
        assert_eq!(image.pixel(x, 378).unwrap().green(), 61);
    }
}

#[test]
fn rejects_invalid_requests_without_writing() {
    let path = std::env::temp_dir().join(format!("inkfacet-fail-{}.png", std::process::id()));
    for scale in ["0", "NaN", "-1", "inf", "500", "oops"] {
        let result = cli()
            .arg("demo")
            .arg(&path)
            .args(["--scale", scale])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(!result.stderr.is_empty());
        assert!(!path.exists());
    }
    assert!(!cli().arg("input.typ").output().unwrap().status.success());
}
