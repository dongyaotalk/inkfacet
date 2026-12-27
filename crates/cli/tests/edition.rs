use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tiny_skia::Pixmap;

const SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

弦长与弓高都变成原来的三倍。[第二节的式子](#sec-proof)给出了图与半径。 {#p-open}

:::note {#note-terms}
可以量出弦长，再算半径。[第一节](#sec-intro)
:::

![弦长与半径](images/mark.png) {#fig-chord}

## 第二节 式子 {#sec-proof}

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="半径等于弦长。"}

弦长与弓高都变成原来的三倍。[第一节](#sec-intro)可以复核两处。 {#p-close}
"#;

const MISSING_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

![弦长与半径](images/missing.png) {#fig-chord}
"#;

const ESCAPE_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

![弦长与半径](../outside.png) {#fig-chord}
"#;

const LINK_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

![弦长与半径](images/link.png) {#fig-chord}
"#;

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-edition-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("images")).unwrap();
        fs::create_dir(dir.join("tmp")).unwrap();
        fs::write(
            dir.join("images/mark.png"),
            include_bytes!("../../../examples/mark.png"),
        )
        .unwrap();
        Self(dir)
    }

    fn source(&self, source: &str) {
        fs::write(self.0.join("book.md"), source).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_inkfacet"))
            .current_dir(&self.0)
            .env("TMPDIR", self.0.join("tmp"))
            .env("TEMP", self.0.join("tmp"))
            .env("TMP", self.0.join("tmp"))
            .args(args)
            .output()
            .unwrap()
    }

    fn edition(&self, html: &str, png: &str, extra: &[&str]) -> Output {
        let mut args = vec!["edition", "book.md", "--html", html, "--png", png];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn assert_clean(&self) {
        assert!(!self.0.join("edition.typ").exists());
        assert!(
            fs::read_dir(self.0.join("tmp")).unwrap().next().is_none(),
            "temporary build directories remain"
        );
        assert!(fs::read_dir(&self.0).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".inkfacet-")
        }));
    }

    fn fail_with(&self, source: &str, extra: &[&str], code: i32, needle: &str) {
        self.source(source);
        let before = fs::read(self.0.join("book.md")).unwrap();
        let mark = fs::read(self.0.join("images/mark.png")).unwrap();
        let out = self.edition("out.html", "out.png", extra);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{extra:?}: {stderr}");
        assert!(
            stderr.contains(needle),
            "{stderr} (expected {needle}) for {extra:?}"
        );
        assert!(!self.0.join("out.html").exists());
        assert!(!self.0.join("out.png").exists());
        assert_eq!(fs::read(self.0.join("book.md")).unwrap(), before);
        assert_eq!(fs::read(self.0.join("images/mark.png")).unwrap(), mark);
        self.assert_clean();
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn chapter_font_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chapter")
}

fn font_args(font_dir: &str) -> [&str; 4] {
    ["--font-dir", font_dir, "--body-font", "InkFacet Chapter"]
}

fn ink(image: &Pixmap) -> usize {
    image
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| **pixel != [255, 255, 255, 255])
        .count()
}

fn long_source() -> String {
    let mut source = String::from("## 第一节 弦长 {#sec-intro}\n\n");
    for index in 0..80 {
        source.push_str(&format!(
            "弦长与弓高都变成原来的三倍。[第一节](#sec-intro)可以复核两处。 {{#p-{index:02}}}\n\n"
        ));
    }
    source
}

fn assert_embedded_marks(html: &str, count: usize) {
    let original = include_bytes!("../../../examples/mark.png");
    let reference = Pixmap::decode_png(original).unwrap();
    assert!(!html.contains("images/mark.png"));
    assert_eq!(html.matches("<img ").count(), count);
    for tag in html.split("<img ").skip(1) {
        let (src, tail) = tag.split_once("\" alt=\"").unwrap();
        assert!(tail.starts_with("弦长与半径\">"));
        let encoded = src.strip_prefix("src=\"data:image/png;base64,").unwrap();
        let bytes = STANDARD.decode(encoded).unwrap();
        assert_eq!(bytes, original);
        let image = Pixmap::decode_png(&bytes).unwrap();
        assert_eq!((image.width(), image.height()), (12, 12));
        assert_eq!(image.data(), reference.data());
    }
}

#[test]
fn relocated_html_keeps_the_original_png_after_moving_the_input() {
    let p = Project::new();
    let input = p.0.join("input");
    fs::create_dir(&input).unwrap();
    fs::rename(p.0.join("images"), input.join("images")).unwrap();
    fs::write(input.join("book.md"), SOURCE).unwrap();
    fs::create_dir(p.0.join("output")).unwrap();
    let out = p.run(&[
        "edition",
        "input/book.md",
        "--html",
        "output/page.html",
        "--png",
        "output/page.png",
        "--font-dir",
        chapter_font_dir().to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::rename(input, p.0.join("moved")).unwrap();
    assert_eq!(
        fs::read_to_string(p.0.join("moved/book.md")).unwrap(),
        SOURCE
    );
    let html = fs::read_to_string(p.0.join("output/page.html")).unwrap();
    assert_embedded_marks(&html, 1);
    assert_eq!(
        fs::read(p.0.join("moved/images/mark.png")).unwrap(),
        include_bytes!("../../../examples/mark.png")
    );
    assert_eq!(fs::read_dir(p.0.join("output")).unwrap().count(), 2);
    p.assert_clean();
}

#[test]
fn exports_print_png_and_scaled_semantic_html_from_one_source() {
    let p = Project::new();
    p.source(SOURCE);
    let font = chapter_font_dir();
    let font = font.to_str().unwrap();
    let base = font_args(font);

    let single = p.edition("single.html", "single.png", &base);
    assert!(
        single.status.success(),
        "{}",
        String::from_utf8_lossy(&single.stderr)
    );
    let stdout = String::from_utf8_lossy(&single.stdout);
    assert!(stdout.contains("single.html"), "{stdout}");
    assert!(stdout.contains("single.png"), "{stdout}");
    let html = fs::read_to_string(p.0.join("single.html")).unwrap();
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("<html lang=\"zh-CN\">"));
    assert!(html.contains("font-size: 12pt"));
    assert!(html.contains("<details id=\"note-terms\" class=\"note\""));
    assert!(html.contains("<math display=\"block\" aria-label=\"半径等于弦长。\">"));
    assert!(html.contains("<msup><mi>a</mi><mn>2</mn></msup>"));
    assert_embedded_marks(&html, 1);
    assert!(html.contains("id=\"p-close\""));
    let single_png = fs::read(p.0.join("single.png")).unwrap();
    let single_image = Pixmap::decode_png(&single_png).unwrap();
    assert_eq!((single_image.width(), single_image.height()), (840, 1190));
    assert!(ink(&single_image) > 500);

    let single_one = p.edition(
        "single1.html",
        "single1.png",
        &[&base[..], &["--scale", "1"]].concat(),
    );
    assert!(
        single_one.status.success(),
        "{}",
        String::from_utf8_lossy(&single_one.stderr)
    );
    let single_one_image = Pixmap::load_png(p.0.join("single1.png")).unwrap();
    assert_eq!(
        (single_one_image.width(), single_one_image.height()),
        (420, 595)
    );

    let double = p.edition(
        "double.html",
        "double.png",
        &[
            &base[..],
            &[
                "--columns",
                "2",
                "--scale",
                "1",
                "--web-scale",
                "1.5",
                "--page",
                "1",
            ],
        ]
        .concat(),
    );
    assert!(
        double.status.success(),
        "{}",
        String::from_utf8_lossy(&double.stderr)
    );
    let scaled = fs::read_to_string(p.0.join("double.html")).unwrap();
    assert!(scaled.contains("font-size: 18pt"));
    assert!(scaled.contains("font-size: 30pt"));
    assert!(scaled.contains("font-size: 15pt"));
    assert!(scaled.contains("font-family: \"InkFacet Chapter\", serif"));
    assert!(scaled.contains("<details id=\"note-terms\" class=\"note\""));
    assert!(scaled.contains("<math display=\"block\" aria-label=\"半径等于弦长。\">"));
    assert_embedded_marks(&scaled, 1);
    let double_png = fs::read(p.0.join("double.png")).unwrap();
    let double_image = Pixmap::decode_png(&double_png).unwrap();
    assert_eq!((double_image.width(), double_image.height()), (420, 595));
    assert!(ink(&double_image) > 500);
    assert_ne!(single_one_image.data(), double_image.data());

    assert_eq!(fs::read(p.0.join("book.md")).unwrap(), SOURCE.as_bytes());
    assert_eq!(
        fs::read(p.0.join("images/mark.png")).unwrap(),
        include_bytes!("../../../examples/mark.png")
    );
    assert!(!p.0.join("edition.typ").exists());
    p.assert_clean();
}

#[test]
fn selects_physical_pages_and_rejects_out_of_range_pages() {
    let p = Project::new();
    let source = long_source();
    p.source(&source);
    let font = chapter_font_dir();
    let font = font.to_str().unwrap();
    let base = font_args(font);

    let first = p.edition("page1.html", "page1.png", &base);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let second = p.edition(
        "page2.html",
        "page2.png",
        &[&base[..], &["--page", "2"]].concat(),
    );
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let first_image = Pixmap::load_png(p.0.join("page1.png")).unwrap();
    let second_image = Pixmap::load_png(p.0.join("page2.png")).unwrap();
    assert!(ink(&first_image) > 500);
    assert!(ink(&second_image) > 500);
    assert_ne!(first_image.data(), second_image.data());
    p.assert_clean();

    p.fail_with(
        &source,
        &[&base[..], &["--page", "99"]].concat(),
        3,
        "physical page 99 outside",
    );
}

#[test]
fn help_lists_the_edition_subcommand() {
    let p = Project::new();
    let out = p.run(&["--help"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("inkfacet edition INPUT.md --html OUTPUT.html --png OUTPUT.png"));
    assert!(stdout.contains("--columns 1|2"));
    assert!(stdout.contains("--web-scale N"));
    assert!(stdout.contains("--body-font FAMILY"));
}

#[test]
fn rejects_bad_arguments_before_reading_or_writing() {
    let p = Project::new();
    p.source(SOURCE);
    let base = ["edition", "book.md"];
    let cases: &[(&[&str], &str)] = &[
        (&[], "arguments"),
        (&["--html", "out.html"], "arguments"),
        (&["--png", "out.png"], "arguments"),
        (&["--html", "out.html", "--png", "out.html"], "must differ"),
        (
            &["--html", "book.md", "--png", "out.png"],
            "overwrite input",
        ),
        (
            &["--html", "out.htm", "--png", "out.png"],
            ".html extension",
        ),
        (
            &["--html", "out.html", "--png", "out.jpg"],
            ".png extension",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--columns", "3"],
            "--columns",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--columns", "0"],
            "--columns",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--web-scale", "0"],
            "--web-scale",
        ),
        (
            &[
                "--html",
                "out.html",
                "--png",
                "out.png",
                "--web-scale",
                "NaN",
            ],
            "--web-scale",
        ),
        (
            &[
                "--html",
                "out.html",
                "--png",
                "out.png",
                "--web-scale",
                "inf",
            ],
            "--web-scale",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--page", "0"],
            "--page",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--scale", "0"],
            "--scale",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--body-font", ""],
            "--body-font",
        ),
        (
            &[
                "--html", "out.html", "--png", "out.png", "--html", "two.html",
            ],
            "duplicate option",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--typo", "4"],
            "invalid option",
        ),
        (
            &["--html", "out.html", "--png", "out.png", "--font-dir"],
            "expected a value",
        ),
    ];
    for (extra, needle) in cases {
        let mut args = base.to_vec();
        args.extend_from_slice(extra);
        let out = p.run(&args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{extra:?}: {stderr}");
        assert!(stderr.contains("arguments"), "{extra:?}: {stderr}");
        assert!(stderr.contains(needle), "{extra:?}: {stderr}");
        for name in ["out.html", "out.png", "out.htm", "out.jpg", "two.html"] {
            assert!(!p.0.join(name).exists(), "{name} was created");
        }
        p.assert_clean();
    }
    assert_eq!(fs::read(p.0.join("book.md")).unwrap(), SOURCE.as_bytes());
}

#[test]
fn rejects_invalid_content_and_missing_or_escaping_assets() {
    let p = Project::new();
    p.fail_with("## 缺少编号的标题\n\n正文。", &[], 3, "missing explicit ID");
    p.fail_with(MISSING_SOURCE, &[], 3, "images/missing.png");
    p.fail_with(ESCAPE_SOURCE, &[], 3, "unsafe image path");
    for path in ["https://example.org/mark.png", "data:image/png;base64,AAAA"] {
        p.fail_with(
            &SOURCE.replace("images/mark.png", path),
            &[],
            3,
            "unsafe image path",
        );
    }
    p.fail_with(
        &SOURCE.replace("mark.png", "mark.jpg"),
        &[],
        3,
        "expected a .png",
    );
    let font = chapter_font_dir();
    let font = font.to_str().unwrap();
    p.fail_with(
        SOURCE,
        &["--font-dir", font, "--body-font", "Missing Family"],
        3,
        "unknown font family",
    );
    let bad_logical = "## 第一节 弦长 {#sec-intro}\n\n$$ a + $$ {#eq-bad}\n";
    p.fail_with(bad_logical, &[], 3, "formula");
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_images() {
    use std::os::unix::fs::symlink;

    struct Outside(PathBuf);
    impl Outside {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "inkfacet-edition-outside-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Outside {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let outside = Outside::new();
    let target = outside.0.join("outside.png");
    fs::write(&target, include_bytes!("../../../examples/mark.png")).unwrap();
    let p = Project::new();
    symlink(&target, p.0.join("images/link.png")).unwrap();
    p.fail_with(LINK_SOURCE, &[], 3, "symlink");
    symlink(&outside.0, p.0.join("linked-dir")).unwrap();
    p.fail_with(
        &LINK_SOURCE.replace("images/link.png", "linked-dir/outside.png"),
        &[],
        3,
        "symlink",
    );
    assert_eq!(
        fs::read(&target).unwrap(),
        include_bytes!("../../../examples/mark.png")
    );
}

#[test]
fn repeated_images_share_input_bytes_including_the_font_budget() {
    let p = Project::new();
    let source = format!("{SOURCE}\n![弦长与半径](images/mark.png) {{#repeat}}\n");
    let font = chapter_font_dir();
    let base = font_args(font.to_str().unwrap());
    let exact = source.len() as u64
        + fs::metadata(p.0.join("images/mark.png")).unwrap().len()
        + fs::metadata(font.join("InkFacetChapter.otf"))
            .unwrap()
            .len();
    p.fail_with(
        &source,
        &[&base[..], &["--max-input-bytes", &(exact - 1).to_string()]].concat(),
        3,
        "input needs",
    );
    let result = p.edition(
        "out.html",
        "out.png",
        &[&base[..], &["--max-input-bytes", &exact.to_string()]].concat(),
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_embedded_marks(&fs::read_to_string(p.0.join("out.html")).unwrap(), 2);
    p.assert_clean();
}

fn test_png(animated: bool, extra: Option<(png::chunk::ChunkType, &[u8])>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    if animated {
        encoder.set_animated(2, 0).unwrap();
    }
    let mut writer = encoder.write_header().unwrap();
    if let Some((chunk, data)) = extra {
        writer.write_chunk(chunk, data).unwrap();
    }
    writer.write_image_data(&[0]).unwrap();
    if animated {
        writer.write_image_data(&[255]).unwrap();
    }
    writer.finish().unwrap();
    bytes
}

#[test]
fn repeated_payloads_exceed_the_html_limit_before_publication() {
    let p = Project::new();
    let mut text = vec![b'x'; 1 << 20];
    text[1] = 0;
    let png = test_png(false, Some((png::chunk::tEXt, &text)));
    fs::write(p.0.join("images/mark.png"), png).unwrap();
    let mut source = String::from("## 图 {#s}\n");
    for n in 0..96 {
        source.push_str(&format!("\n![图](images/mark.png) {{#img-{n}}}\n"));
    }
    p.fail_with(&source, &[], 3, "HTML limit of 134217728 bytes");
}

#[test]
fn validates_images_beyond_the_selected_print_page() {
    let p = Project::new();
    let source = format!(
        "{}![弦长与半径](images/mark.png) {{#last}}\n",
        long_source()
    );
    let mark = include_bytes!("../../../examples/mark.png");
    let mut corrupt = mark.to_vec();
    let idat = corrupt.windows(4).position(|s| s == b"IDAT").unwrap();
    corrupt[idat + 6] ^= 1;
    let mut bad_end = mark.to_vec();
    *bad_end.last_mut().unwrap() ^= 1;
    for (data, message) in [
        (b"GIF89a".to_vec(), "invalid PNG signature"),
        (mark[..mark.len() - 2].to_vec(), "truncated PNG"),
        ([mark.as_slice(), b"x"].concat(), "trailing data"),
        (corrupt, "invalid PNG"),
        (bad_end, "invalid PNG"),
        (test_png(true, None), "animated PNG"),
        (
            test_png(false, Some((png::chunk::iCCP, b"ICC\0\0bad"))),
            "color profile",
        ),
    ] {
        fs::write(p.0.join("images/mark.png"), data).unwrap();
        p.fail_with(&source, &["--page", "1"], 3, message);
    }
    fs::write(p.0.join("images/mark.png"), mark).unwrap();
    fs::write(p.0.join("images/other.png"), mark).unwrap();
    let two = format!("{source}\n![弦长](images/other.png) {{#other}}\n");
    p.fail_with(&two, &["--max-resource-bytes", "1151"], 3, "resource bytes");
}

#[test]
fn enforces_input_resource_pixel_and_work_budgets() {
    let p = Project::new();
    let font = chapter_font_dir();
    let font = font.to_str().unwrap();
    let base = font_args(font);

    p.fail_with(SOURCE, &["--max-input-bytes", "1"], 3, "--max-input-bytes");

    p.source(SOURCE);
    let source_bytes = fs::metadata(p.0.join("book.md")).unwrap().len();
    let over_images = (source_bytes + 16).to_string();
    p.fail_with(
        SOURCE,
        &["--max-input-bytes", &over_images],
        3,
        "images/mark.png",
    );

    p.fail_with(
        SOURCE,
        &[&base[..], &["--max-resource-bytes", "1"]].concat(),
        3,
        "resource bytes",
    );
    p.fail_with(
        SOURCE,
        &[&base[..], &["--max-pixels", "999599"]].concat(),
        4,
        "999600 pixels",
    );
    p.fail_with(
        SOURCE,
        &[&base[..], &["--max-work-bytes", "4015935"]].concat(),
        4,
        "4015936 bytes",
    );
}

#[test]
fn protects_existing_outputs_and_cleans_failed_publication() {
    let p = Project::new();
    p.source(SOURCE);
    let font = chapter_font_dir();
    let font = font.to_str().unwrap();
    let base = font_args(font);

    fs::write(p.0.join("out.png"), b"kept png").unwrap();
    let out = p.edition("out.html", "out.png", &base);
    assert_eq!(out.status.code(), Some(5));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("out.png"), "{stderr}");
    assert!(stderr.contains("already exists"), "{stderr}");
    assert!(!p.0.join("out.html").exists());
    assert_eq!(fs::read(p.0.join("out.png")).unwrap(), b"kept png");
    p.assert_clean();

    fs::remove_file(p.0.join("out.png")).unwrap();
    fs::write(p.0.join("out.html"), b"kept html").unwrap();
    let out = p.edition("out.html", "out.png", &base);
    assert_eq!(out.status.code(), Some(5));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("out.html"), "{stderr}");
    assert!(stderr.contains("already exists"), "{stderr}");
    assert!(!p.0.join("out.png").exists());
    assert_eq!(fs::read(p.0.join("out.html")).unwrap(), b"kept html");
    p.assert_clean();

    fs::remove_file(p.0.join("out.html")).unwrap();
    fs::write(p.0.join("out.html"), b"kept html").unwrap();
    fs::write(p.0.join("out.png"), b"kept png").unwrap();
    let out = p.edition("out.html", "out.png", &base);
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(fs::read(p.0.join("out.html")).unwrap(), b"kept html");
    assert_eq!(fs::read(p.0.join("out.png")).unwrap(), b"kept png");
    p.assert_clean();

    let out = p.edition("late.html", "missing/out.png", &base);
    assert_eq!(out.status.code(), Some(5));
    assert!(!p.0.join("late.html").exists());
    assert!(!p.0.join("missing/out.png").exists());
    p.assert_clean();
}
const INLINE_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

弦长与弓高都变成原来的三倍。把弦长记成 $L$，把弓高记成 $h$。弓高 $h$ 与 $x_i$ 都变成原来的三倍。[第二节的式子](#sec-proof)，可以量出弦长，再算半径，复核两处。 {#p-open}

:::note {#note-terms}
可以量出弦长，再算半径。当 $x_i$ 与 $r-h$ 同时出现，$x_i^2$ 和 $x_i$ 都变成原来的三倍。 [第一节](#sec-intro)
:::

![弦长与半径](images/mark.png) {#fig-chord}

## 第二节 式子 {#sec-proof}

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="半径等于弦长。"}

弦长与弓高都变成原来的三倍。把弦长记成 $L$，把弓高记成 $h$。弓高 $h$ 与 $x_i$ 都变成原来的三倍。[第一节](#sec-intro)。 {#p-close}
"#;

#[test]
fn exports_inline_math_in_both_editions_at_print_and_web_scales() {
    let p = Project::new();
    p.source(INLINE_SOURCE);
    let font = chapter_font_dir();
    let font = font.to_str().unwrap();
    let base = font_args(font);

    let single = p.edition("inline.html", "inline.png", &base);
    assert!(
        single.status.success(),
        "{}",
        String::from_utf8_lossy(&single.stderr)
    );
    let html = fs::read_to_string(p.0.join("inline.html")).unwrap();
    assert!(html.contains("font-size: 12pt"));
    assert_eq!(html.matches("<math display=\"inline\"").count(), 12);
    for expected in [
        "<math display=\"inline\" aria-label=\"L\"><mrow><mi>L</mi></mrow></math>",
        "<math display=\"inline\" aria-label=\"h\"><mrow><mi>h</mi></mrow></math>",
        "<math display=\"inline\" aria-label=\"x_i\"><mrow><msub><mi>x</mi><mi>i</mi></msub></mrow></math>",
        "<math display=\"inline\" aria-label=\"x_i^2\"><mrow><msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup></mrow></math>",
        "<math display=\"inline\" aria-label=\"r 减 h\"><mrow><mi>r</mi><mo>-</mo><mi>h</mi></mrow></math>",
        "<math display=\"block\" aria-label=\"半径等于弦长。\">",
        "math[display=\"inline\"] { font-family: \"New Computer Modern Math\", math; font-size: 1em;",
    ] {
        assert!(html.contains(expected), "missing {expected:?}");
    }
    for raw in ["$L$", "$h$", "$x_i$", "$r-h$", "$x_i^2$"] {
        assert!(!html.contains(raw), "raw inline math {raw:?} leaked");
    }
    assert_embedded_marks(&html, 1);
    let single_image = Pixmap::load_png(p.0.join("inline.png")).unwrap();
    assert_eq!((single_image.width(), single_image.height()), (840, 1190));
    assert!(ink(&single_image) > 1000);

    let double = p.edition(
        "inline-double.html",
        "inline-double.png",
        &[
            &base[..],
            &["--columns", "2", "--scale", "1.25", "--web-scale", "1.5"],
        ]
        .concat(),
    );
    assert!(
        double.status.success(),
        "{}",
        String::from_utf8_lossy(&double.stderr)
    );
    let scaled = fs::read_to_string(p.0.join("inline-double.html")).unwrap();
    assert!(scaled.contains("font-size: 18pt"));
    assert!(scaled.contains("font-size: 30pt"));
    assert!(scaled.contains("font-size: 15pt"));
    assert!(scaled.contains(
        ".formula { box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain;"
    ));
    assert!(scaled.contains(
        ".formula math { display: block; width: max-content; min-width: 100%; max-width: none;"
    ));
    assert!(!scaled.contains("overflow: hidden"));
    assert!(!scaled.contains("text-overflow:"));
    assert!(!scaled.contains("transform: scale"));
    assert_eq!(
        scaled.matches("<math display=\"inline\"").count(),
        html.matches("<math display=\"inline\"").count()
    );
    assert!(scaled.contains("aria-label=\"r 减 h\""));
    assert_embedded_marks(&scaled, 1);
    let double_image = Pixmap::load_png(p.0.join("inline-double.png")).unwrap();
    assert_eq!((double_image.width(), double_image.height()), (525, 744));
    assert!(ink(&double_image) > 1000);

    assert_eq!(
        fs::read(p.0.join("book.md")).unwrap(),
        INLINE_SOURCE.as_bytes()
    );
    p.assert_clean();

    p.fail_with(
        "## 第一节 弦长 {#sec-intro}\n\n弦长记成 $L 未闭合。 {#p-bad}\n",
        &[],
        3,
        "inline math is missing its closing",
    );
    p.fail_with(
        "## 第一节 弦长 {#sec-intro}\n\n弦长记成 $x$2 后文。 {#p-bad}\n",
        &[],
        3,
        "invalid restricted formula",
    );
    let too_long = format!(
        "## 第一节 弦长 {{#sec-intro}}\n\n弦长记成 $a+{}b$。 {{#p-bad}}\n",
        " ".repeat(16 * 1024)
    );
    p.fail_with(&too_long, &[], 3, "invalid restricted formula");
}
