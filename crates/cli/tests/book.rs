use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tiny_skia::Pixmap;

const NOTE_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

弦长与弓高都变成原来的三倍。把弦长记成 $L$。 {#p-open}

:::note {#note-terms}
可以量出弦长，再算半径。当 $x_i$ 与 $r-h$ 同时出现。 [第一节](#sec-intro)
:::

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="半径等于弦长。"}
"#;

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-book-{}-{}",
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
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn chapter_font_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chapter")
}

fn bridge() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/edition/bridge.md")
}

fn chord_note() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/edition/chord-note.md")
}

fn export_single(p: &Project, input: &Path, html: &str, png: &str, extra: &[&str]) -> Output {
    let input = input.to_str().unwrap();
    let mut args = vec!["edition", input, "--html", html, "--png", png];
    args.extend_from_slice(extra);
    p.run(&args)
}

fn export_book(p: &Project, input: &Path, dir: &str, extra: &[&str]) -> Output {
    let input = input.to_str().unwrap();
    let mut args = vec!["edition", input, "--book-dir", dir];
    args.extend_from_slice(extra);
    p.run(&args)
}

fn compiled_page_count(p: &Project, input: &Path, extra: &[&str]) -> usize {
    let probe = ["--page", "999"]
        .iter()
        .copied()
        .chain(extra.iter().copied())
        .collect::<Vec<_>>();
    let out = export_single(p, input, "probe.html", "probe.png", &probe);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    let marker = "physical page 999 outside 1..=";
    let start = stderr.find(marker).unwrap_or_else(|| panic!("{stderr}")) + marker.len();
    stderr[start..].trim().parse().unwrap()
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

#[derive(Debug, Clone, PartialEq)]
struct Row {
    page: usize,
    file: String,
    width: u32,
    height: u32,
    scale: String,
    bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct EpubRow {
    file: String,
    bytes: u64,
}

struct BookManifest {
    index_bytes: u64,
    epub: Option<EpubRow>,
    rows: Vec<Row>,
}

fn validate_manifest_text(raw: &str) -> Result<(), String> {
    let body = raw.strip_suffix('\n').ok_or("missing final newline")?;
    let lines: Vec<&str> = body.split('\n').collect();
    if lines.len() < 5 {
        return Err("too short".into());
    }
    if lines[0] != "format_version\t1" {
        return Err("format version".into());
    }
    let count: usize = lines[1]
        .strip_prefix("page_count\t")
        .ok_or("page_count")?
        .parse()
        .map_err(|_| "page_count")?;
    if !(1..=9999).contains(&count) {
        return Err("page_count range".into());
    }
    if lines[2] != "index_file\tindex.html" {
        return Err("index_file".into());
    }
    let index_bytes: u64 = lines[3]
        .strip_prefix("index_bytes\t")
        .ok_or("index_bytes")?
        .parse()
        .map_err(|_| "index_bytes")?;
    if index_bytes == 0 {
        return Err("index_bytes".into());
    }
    let mut cursor = 4;
    if lines
        .get(cursor)
        .is_some_and(|line| line.starts_with("epub_file\t"))
    {
        if lines[cursor] != "epub_file\tpublication.epub" {
            return Err("epub_file".into());
        }
        let bytes: u64 = lines
            .get(cursor + 1)
            .and_then(|line| line.strip_prefix("epub_bytes\t"))
            .ok_or("epub_bytes")?
            .parse()
            .map_err(|_| "epub_bytes")?;
        if bytes == 0 {
            return Err("epub_bytes".into());
        }
        cursor += 2;
    }
    if lines.get(cursor).copied() != Some("page\tfile\twidth_px\theight_px\tscale\tbytes") {
        return Err("columns".into());
    }
    if lines.len() != cursor + 1 + count {
        return Err("row count".into());
    }
    for (index, line) in lines[cursor + 1..].iter().enumerate() {
        let columns: Vec<&str> = line.split('\t').collect();
        if columns.len() != 6 {
            return Err("row columns".into());
        }
        let page = index + 1;
        if columns[0] != page.to_string() || columns[1] != format!("page-{page:04}.png") {
            return Err("page order".into());
        }
        let width: u32 = columns[2].parse().map_err(|_| "width")?;
        let height: u32 = columns[3].parse().map_err(|_| "height")?;
        let scale: f32 = columns[4].parse().map_err(|_| "scale")?;
        let bytes: u64 = columns[5].parse().map_err(|_| "bytes")?;
        if width == 0 || height == 0 || !scale.is_finite() || scale <= 0.0 || bytes == 0 {
            return Err("values".into());
        }
    }
    Ok(())
}

fn read_manifest(dir: &Path) -> BookManifest {
    let path = dir.join("manifest.tsv");
    assert!(path.is_file(), "manifest.tsv is the completion marker");
    let raw = fs::read_to_string(&path).unwrap();
    validate_manifest_text(&raw).unwrap_or_else(|e| panic!("invalid manifest: {e}"));
    let lines: Vec<&str> = raw.strip_suffix('\n').unwrap().split('\n').collect();
    let page_count: usize = lines[1]
        .strip_prefix("page_count\t")
        .unwrap()
        .parse()
        .unwrap();
    let index_bytes: u64 = lines[3]
        .strip_prefix("index_bytes\t")
        .unwrap()
        .parse()
        .unwrap();
    let mut cursor = 4;
    let epub = if lines
        .get(cursor)
        .is_some_and(|line| line.starts_with("epub_file\t"))
    {
        let file = lines[cursor]
            .strip_prefix("epub_file\t")
            .unwrap()
            .to_string();
        let bytes: u64 = lines[cursor + 1]
            .strip_prefix("epub_bytes\t")
            .unwrap()
            .parse()
            .unwrap();
        cursor += 2;
        Some(EpubRow { file, bytes })
    } else {
        None
    };
    let rows = lines[cursor + 1..]
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let columns: Vec<&str> = line.split('\t').collect();
            Row {
                page: index + 1,
                file: columns[1].to_string(),
                width: columns[2].parse().unwrap(),
                height: columns[3].parse().unwrap(),
                scale: columns[4].to_string(),
                bytes: columns[5].parse().unwrap(),
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), page_count);
    assert_eq!(
        fs::metadata(dir.join("index.html")).unwrap().len(),
        index_bytes
    );
    if let Some(epub) = &epub {
        assert_eq!(
            fs::metadata(dir.join(&epub.file)).unwrap().len(),
            epub.bytes
        );
    }
    BookManifest {
        index_bytes,
        epub,
        rows,
    }
}

fn check_book_directory(dir: &Path, expected_pages: usize) -> BookManifest {
    let manifest = read_manifest(dir);
    assert_eq!(manifest.rows.len(), expected_pages);
    let mut entries: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    let mut expected = vec!["index.html".to_string(), "manifest.tsv".to_string()];
    expected.extend(manifest.rows.iter().map(|row| row.file.clone()));
    if let Some(epub) = &manifest.epub {
        expected.push(epub.file.clone());
        assert_eq!(
            fs::metadata(dir.join(&epub.file)).unwrap().len(),
            epub.bytes
        );
    }
    expected.sort();
    assert_eq!(entries, expected);
    for row in &manifest.rows {
        let bytes = fs::read(dir.join(&row.file)).unwrap();
        assert_eq!(bytes.len() as u64, row.bytes, "{}", row.file);
        let image = Pixmap::decode_png(&bytes).unwrap();
        assert_eq!(
            (image.width(), image.height()),
            (row.width, row.height),
            "{}",
            row.file
        );
        assert!(ink(&image) > 0, "{} is blank", row.file);
    }
    manifest
}

fn directory_snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}

#[test]
fn exports_bridge_book_pages_in_order_matching_single_page_commands() {
    let p = Project::new();
    let bridge = bridge();
    let font = chapter_font_dir();
    let base = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
    ];
    for (columns, scale, expected_pages, expected_dims, dir) in [
        ("1", "1.25", 5usize, (525u32, 744u32), "single-book"),
        ("2", "2", 4usize, (840u32, 1190u32), "double-book"),
    ] {
        let options = [&base[..], &["--columns", columns, "--scale", scale]].concat();
        let pages = compiled_page_count(&p, &bridge, &options);
        assert_eq!(pages, expected_pages, "bridge columns {columns}");
        let out = export_book(&p, &bridge, dir, &options);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains(&format!("{pages} pages")), "{stdout}");
        let book_dir = p.0.join(dir);
        let manifest = check_book_directory(&book_dir, pages);
        let mut inks = Vec::new();
        for row in &manifest.rows {
            assert_eq!(row.scale, scale);
            assert_eq!((row.width, row.height), expected_dims);
            let book_image = Pixmap::load_png(book_dir.join(&row.file)).unwrap();
            let html_name = format!("single-{columns}-{}.html", row.page);
            let png_name = format!("single-{columns}-{}.png", row.page);
            let single = export_single(
                &p,
                &bridge,
                &html_name,
                &png_name,
                &[&options[..], &["--page", &row.page.to_string()]].concat(),
            );
            assert!(
                single.status.success(),
                "{}",
                String::from_utf8_lossy(&single.stderr)
            );
            let single_image = Pixmap::load_png(p.0.join(&png_name)).unwrap();
            assert_eq!((single_image.width(), single_image.height()), expected_dims);
            assert_eq!(
                book_image.data(),
                single_image.data(),
                "columns {columns} page {} pixels differ from the single-page command",
                row.page
            );
            assert_eq!(
                fs::read(book_dir.join("index.html")).unwrap(),
                fs::read(p.0.join(&html_name)).unwrap(),
                "book index.html differs from the single-page HTML"
            );
            inks.push(ink(&book_image));
        }
        assert!(inks.iter().all(|&value| value > 500), "{inks:?}");
        let first = Pixmap::load_png(book_dir.join(&manifest.rows[0].file)).unwrap();
        let middle = Pixmap::load_png(book_dir.join(&manifest.rows[pages / 2].file)).unwrap();
        let last = Pixmap::load_png(book_dir.join(&manifest.rows[pages - 1].file)).unwrap();
        assert_ne!(first.data(), middle.data());
        assert_ne!(middle.data(), last.data());
        let html = fs::read_to_string(book_dir.join("index.html")).unwrap();
        assert!(html.contains("<html lang=\"zh-CN\">"));
        assert!(html.contains("留下可以复查的记号"));
        assert!(html.contains("<math display=\"block\""));
        assert!(html.contains("<math display=\"inline\""));

        let snapshot = directory_snapshot(&book_dir);
        let repeat = export_book(&p, &bridge, dir, &options);
        assert_eq!(repeat.status.code(), Some(5));
        assert!(String::from_utf8_lossy(&repeat.stderr).contains("already exists"));
        assert_eq!(directory_snapshot(&book_dir), snapshot);
    }
    p.assert_clean();
}

#[test]
fn exports_one_page_sources_with_formulas_chinese_and_footnotes_at_two_scales() {
    let p = Project::new();
    let font = chapter_font_dir();
    let base = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
    ];
    let chord = chord_note();
    for (scale, dir, dims) in [
        ("1.25", "chord-125", (525u32, 744u32)),
        ("2", "chord-2", (840u32, 1190u32)),
    ] {
        let options = [
            &base[..],
            &["--columns", "2", "--web-scale", "1.5", "--scale", scale],
        ]
        .concat();
        let out = export_book(&p, &chord, dir, &options);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let book_dir = p.0.join(dir);
        let manifest = check_book_directory(&book_dir, 1);
        assert_eq!((manifest.rows[0].width, manifest.rows[0].height), dims);
        let html = fs::read_to_string(book_dir.join("index.html")).unwrap();
        assert!(html.contains("id=\"note-measure\"") && html.contains("<details"));
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("先求半弦长，再求弦长"));
        assert!(html.contains("<math display=\"block\""));
        let html_name = format!("{dir}.html");
        let png_name = format!("{dir}.png");
        let single = export_single(
            &p,
            &chord,
            &html_name,
            &png_name,
            &[&options[..], &["--page", "1"]].concat(),
        );
        assert!(
            single.status.success(),
            "{}",
            String::from_utf8_lossy(&single.stderr)
        );
        assert_eq!(
            fs::read(book_dir.join("index.html")).unwrap(),
            fs::read(p.0.join(&html_name)).unwrap()
        );
        let book = Pixmap::load_png(book_dir.join(&manifest.rows[0].file)).unwrap();
        let single = Pixmap::load_png(p.0.join(&png_name)).unwrap();
        assert_eq!(book.data(), single.data());
    }
    p.source(NOTE_SOURCE);
    for (scale, dir) in [("1.25", "note-125"), ("2", "note-2")] {
        let options = [&base[..], &["--scale", scale, "--max-pages", "1"]].concat();
        let out = export_book(&p, Path::new("book.md"), dir, &options);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let book_dir = p.0.join(dir);
        let manifest = check_book_directory(&book_dir, 1);
        assert_eq!(manifest.rows[0].page, 1);
        let html = fs::read_to_string(book_dir.join("index.html")).unwrap();
        assert!(html.contains("id=\"note-terms\"") && html.contains("<details"));
        assert!(html.contains("<math display=\"inline\" aria-label=\"L\""));
    }
    p.assert_clean();
}

#[test]
fn rejects_conflicting_and_invalid_book_arguments() {
    let p = Project::new();
    p.source(NOTE_SOURCE);
    let cases: &[(&[&str], &str)] = &[
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--html",
                "out.html",
            ],
            "cannot be combined with --html or --png",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--png",
                "out.png",
            ],
            "cannot be combined with --html or --png",
        ),
        (
            &["edition", "book.md", "--book-dir", "book", "--page", "1"],
            "cannot be combined with --page",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--book-dir",
                "two",
            ],
            "duplicate option",
        ),
        (
            &[
                "edition",
                "book.md",
                "--html",
                "out.html",
                "--png",
                "out.png",
                "--max-pages",
                "2",
            ],
            "require --book-dir",
        ),
        (
            &[
                "edition",
                "book.md",
                "--html",
                "out.html",
                "--png",
                "out.png",
                "--max-output-bytes",
                "100",
            ],
            "require --book-dir",
        ),
        (&["edition", "book.md", "--book-dir", ""], "--book-dir"),
        (&["edition", "book.md", "--book-dir", ".."], "--book-dir"),
        (
            &["edition", "book.md", "--book-dir", "a/../b"],
            "--book-dir",
        ),
        (
            &["edition", "book.md", "--book-dir", "book/"],
            "path separator",
        ),
        (&["edition", "book.md", "--book-dir", "/"], "--book-dir"),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--max-pages",
                "0",
            ],
            "--max-pages",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--max-pages",
                "10000",
            ],
            "at most 9999",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--max-output-bytes",
                "0",
            ],
            "--max-output-bytes",
        ),
        (
            &["edition", "book.md", "--book-dir", "book", "--scale", "NaN"],
            "--scale",
        ),
        (&["edition", "book.md", "--book-dir"], "expected a value"),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub-id",
                "urn:inkfacet:test:orphan",
            ],
            "require --epub",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub",
                "publication.epub",
            ],
            "missing --epub-id",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub",
                "publication.epub",
                "--epub-id",
                "urn:inkfacet:test:book-date",
                "--epub-language",
                "zh-CN",
                "--epub-modified",
                "2026-02-29T00:00:00Z",
            ],
            "--epub-modified",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub",
                "other.epub",
                "--epub-id",
                "urn:inkfacet:test:book-name",
                "--epub-language",
                "zh-CN",
                "--epub-modified",
                "2026-12-28T00:00:00Z",
            ],
            "--book-dir requires --epub publication.epub",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub",
                "nested/publication.epub",
                "--epub-id",
                "urn:inkfacet:test:book-path",
                "--epub-language",
                "zh-CN",
                "--epub-modified",
                "2026-12-28T00:00:00Z",
            ],
            "--book-dir requires --epub publication.epub",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub",
                "./publication.epub",
                "--epub-id",
                "urn:inkfacet:test:book-dot",
                "--epub-language",
                "zh-CN",
                "--epub-modified",
                "2026-12-28T00:00:00Z",
            ],
            "--book-dir requires --epub publication.epub",
        ),
        (
            &[
                "edition",
                "book.md",
                "--book-dir",
                "book",
                "--epub",
                "/tmp/publication.epub",
                "--epub-id",
                "urn:inkfacet:test:book-absolute",
                "--epub-language",
                "zh-CN",
                "--epub-modified",
                "2026-12-28T00:00:00Z",
            ],
            "--book-dir requires --epub publication.epub",
        ),
    ];
    for (args, needle) in cases {
        let out = p.run(args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(
            stderr.contains("arguments") && stderr.contains(needle),
            "{args:?}: {stderr}"
        );
        for name in [
            "book",
            "two",
            "b",
            "a",
            "out.html",
            "out.png",
            "publication.epub",
        ] {
            assert!(!p.0.join(name).exists(), "{name} was created for {args:?}");
        }
        p.assert_clean();
    }
    assert_eq!(
        fs::read(p.0.join("book.md")).unwrap(),
        NOTE_SOURCE.as_bytes()
    );
    let help = p.run(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    for needle in [
        "inkfacet edition INPUT.md --book-dir NEWDIR [--epub publication.epub] [OPTIONS]",
        "--max-pages N",
        "--epub-id ID",
        "--epub-language LANG",
        "--epub-modified UTC",
        "--epub-title TITLE",
        "default 256",
        "1 to 9999",
        "--max-output-bytes N",
        "268435456",
        "Exit status:",
        "2  invalid",
        "3  input",
        "4  render",
        "5  output",
    ] {
        assert!(text.contains(needle), "help missing {needle:?}");
    }
}

#[test]
fn protects_existing_book_targets_and_keeps_them_unchanged() {
    let p = Project::new();
    p.source(NOTE_SOURCE);
    let font = chapter_font_dir();
    let options = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
    ];
    let dir = p.0.join("book");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("keep.txt"), b"sentinel").unwrap();
    let before = directory_snapshot(&dir);
    let out = export_book(&p, Path::new("book.md"), "book", &options);
    assert_eq!(out.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert_eq!(directory_snapshot(&dir), before);
    fs::remove_dir_all(&dir).unwrap();

    fs::write(p.0.join("book"), b"file sentinel").unwrap();
    let out = export_book(&p, Path::new("book.md"), "book", &options);
    assert_eq!(out.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert_eq!(fs::read(p.0.join("book")).unwrap(), b"file sentinel");
    fs::remove_file(p.0.join("book")).unwrap();

    let out = export_book(&p, Path::new("book.md"), "missing/book", &options);
    assert_eq!(out.status.code(), Some(5));
    assert!(!p.0.join("missing").exists());
    p.assert_clean();
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_book_targets() {
    use std::os::unix::fs::symlink;

    let p = Project::new();
    p.source(NOTE_SOURCE);
    let font = chapter_font_dir();
    let options = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
    ];
    let target = p.0.join("target-dir");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), b"keep").unwrap();
    symlink(&target, p.0.join("link")).unwrap();
    let out = export_book(&p, Path::new("book.md"), "link", &options);
    assert_eq!(out.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    symlink(target.join("missing"), p.0.join("dangling")).unwrap();
    let out = export_book(&p, Path::new("book.md"), "dangling", &options);
    assert_eq!(out.status.code(), Some(5));
    assert!(
        fs::symlink_metadata(p.0.join("dangling"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!target.join("missing").exists());
    p.assert_clean();
}

#[test]
fn enforces_page_count_and_cumulative_output_bytes() {
    let p = Project::new();
    let bridge = bridge();
    let font = chapter_font_dir();
    let base = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
        "--columns",
        "1",
        "--scale",
        "1.25",
    ];
    let out = export_book(
        &p,
        &bridge,
        "limited",
        &[&base[..], &["--max-pages", "3"]].concat(),
    );
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("document has 5 pages, --max-pages limit is 3"),
        "{stderr}"
    );
    assert!(!p.0.join("limited").exists());

    let ok = export_book(&p, &bridge, "sized", &base);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let sized = p.0.join("sized");
    let manifest = check_book_directory(&sized, 5);
    let index_bytes = manifest.index_bytes;
    let manifest_bytes = fs::metadata(sized.join("manifest.tsv")).unwrap().len();
    assert!(manifest.rows[1].bytes > 5000);

    let tiny = format!("{}", index_bytes + 10);
    let out = export_book(
        &p,
        &bridge,
        "tiny",
        &[&base[..], &["--max-output-bytes", &tiny]].concat(),
    );
    assert_eq!(out.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--max-output-bytes"));
    assert!(!p.0.join("tiny").exists());

    let mid = format!(
        "{}",
        index_bytes + manifest.rows[0].bytes + manifest_bytes + 2000
    );
    let out = export_book(
        &p,
        &bridge,
        "mid",
        &[&base[..], &["--max-output-bytes", &mid]].concat(),
    );
    assert_eq!(out.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--max-output-bytes") && stderr.contains("page 2"),
        "{stderr}"
    );
    assert!(!p.0.join("mid").exists());
    p.assert_clean();

    let total =
        index_bytes + manifest.rows.iter().map(|row| row.bytes).sum::<u64>() + manifest_bytes;
    let budget = format!("{}", total + 10000);
    let out = export_book(
        &p,
        &bridge,
        "budgeted",
        &[&base[..], &["--max-output-bytes", &budget]].concat(),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("bytes"), "{stdout}");
    check_book_directory(&p.0.join("budgeted"), 5);
    p.assert_clean();
}

#[test]
fn later_page_import_failure_rolls_back_published_files() {
    let p = Project::new();
    let mut source = String::from("## 第一节 弦长 {#sec-intro}\n\n");
    for index in 0..80 {
        source.push_str(&format!(
            "弦长与弓高都变成原来的三倍。[第一节](#sec-intro)可以复核两处。 {{#p-{index:02}}}\n\n"
        ));
    }
    source.push_str("![弦长与半径](images/mark.png) {#fig-mark}\n");
    p.source(&source);
    let font = chapter_font_dir();
    let font_bytes = fs::metadata(font.join("InkFacetChapter.otf"))
        .unwrap()
        .len() as usize;
    let image_bytes = 12 * 12 * 4;
    assert!(image_bytes > 100);
    let limit = (font_bytes + 100).to_string();
    let base = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
        "--max-resource-bytes",
        &limit,
    ];
    let first = export_single(
        &p,
        Path::new("book.md"),
        "first.html",
        "first.png",
        &[&base[..], &["--page", "1"]].concat(),
    );
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let out = export_book(&p, Path::new("book.md"), "book", &base);
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("import page") && stderr.contains("resource bytes"),
        "{stderr}"
    );
    assert!(
        !p.0.join("book").exists(),
        "failed book directory was not removed"
    );
    p.assert_clean();
}

#[test]
fn completion_manifest_is_published_last_and_invalid_manifests_are_rejected() {
    let p = Project::new();
    p.source(NOTE_SOURCE);
    let font = chapter_font_dir();
    let options = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
        "--scale",
        "1.25",
    ];
    let out = export_book(&p, Path::new("book.md"), "book", &options);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let good = p.0.join("book");
    let manifest = check_book_directory(&good, 1);
    for row in &manifest.rows {
        let page_time = fs::metadata(good.join(&row.file))
            .unwrap()
            .modified()
            .unwrap();
        let manifest_time = fs::metadata(good.join("manifest.tsv"))
            .unwrap()
            .modified()
            .unwrap();
        assert!(
            manifest_time >= page_time,
            "manifest must not predate {}",
            row.file
        );
    }
    let partial = p.0.join("partial");
    fs::create_dir(&partial).unwrap();
    fs::copy(good.join("index.html"), partial.join("index.html")).unwrap();
    fs::copy(good.join("page-0001.png"), partial.join("page-0001.png")).unwrap();
    let before = directory_snapshot(&partial);
    let out = export_book(&p, Path::new("book.md"), "partial", &options);
    assert_eq!(out.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert_eq!(directory_snapshot(&partial), before);

    let raw = fs::read_to_string(good.join("manifest.tsv")).unwrap();
    let index_line = format!("index_bytes\t{}", manifest.index_bytes);
    assert!(raw.contains(&index_line));
    let lines: Vec<&str> = raw.lines().collect();
    for bad in [
        String::new(),
        raw.replace("format_version\t1", "format_version\t9"),
        lines[..lines.len() - 1].join("\n") + "\n",
        raw.replace(&index_line, "index_bytes\t0"),
        raw.replace("page-0001.png", "page-0002.png"),
        format!("{raw}2\tpage-0002.png\t525\t744\t1.25\t1\n"),
    ] {
        assert!(validate_manifest_text(&bad).is_err(), "accepted {bad:?}");
    }
    p.assert_clean();
}

#[test]
fn book_mode_publishes_epub_before_manifest_and_records_exact_size() {
    let p = Project::new();
    let chord = chord_note();
    let font = chapter_font_dir();
    let base = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
        "--columns",
        "2",
        "--scale",
        "1.25",
    ];
    let book_epub = [
        "--epub",
        "publication.epub",
        "--epub-id",
        "urn:inkfacet:test:book-chord",
        "--epub-language",
        "zh-CN",
        "--epub-modified",
        "2026-12-28T00:00:00Z",
    ];
    let out = export_book(&p, &chord, "book", &[&base[..], &book_epub[..]].concat());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let book_dir = p.0.join("book");
    let manifest = check_book_directory(&book_dir, 1);
    let epub = manifest
        .epub
        .clone()
        .expect("manifest records publication.epub");
    assert_eq!(epub.file, "publication.epub");
    let epub_path = book_dir.join(&epub.file);
    let epub_bytes = fs::read(&epub_path).unwrap();
    assert_eq!(epub.bytes, epub_bytes.len() as u64);
    assert_eq!(fs::metadata(&epub_path).unwrap().len(), epub.bytes);
    assert_eq!(&epub_bytes[0..4], b"PK\x03\x04");
    assert_eq!(&epub_bytes[30..38], b"mimetype");
    assert_eq!(&epub_bytes[38..58], b"application/epub+zip");
    let epub_time = fs::metadata(&epub_path).unwrap().modified().unwrap();
    let manifest_time = fs::metadata(book_dir.join("manifest.tsv"))
        .unwrap()
        .modified()
        .unwrap();
    assert!(
        manifest_time >= epub_time,
        "manifest must not predate publication.epub"
    );
    for row in &manifest.rows {
        let page_time = fs::metadata(book_dir.join(&row.file))
            .unwrap()
            .modified()
            .unwrap();
        assert!(
            manifest_time >= page_time,
            "manifest must not predate {}",
            row.file
        );
    }
    let raw = fs::read_to_string(book_dir.join("manifest.tsv")).unwrap();
    assert!(raw.contains("epub_file\tpublication.epub\n"));
    assert!(raw.contains(&format!("epub_bytes\t{}\n", epub.bytes)));

    let single_epub = [
        "--epub",
        "single.epub",
        "--epub-id",
        "urn:inkfacet:test:book-chord",
        "--epub-language",
        "zh-CN",
        "--epub-modified",
        "2026-12-28T00:00:00Z",
    ];
    let single = export_single(
        &p,
        &chord,
        "single.html",
        "single.png",
        &[&base[..], &single_epub[..]].concat(),
    );
    assert!(
        single.status.success(),
        "{}",
        String::from_utf8_lossy(&single.stderr)
    );
    assert_eq!(
        fs::read(book_dir.join("index.html")).unwrap(),
        fs::read(p.0.join("single.html")).unwrap()
    );
    assert_eq!(
        fs::read(book_dir.join(&manifest.rows[0].file)).unwrap(),
        fs::read(p.0.join("single.png")).unwrap()
    );
    assert_eq!(epub_bytes, fs::read(p.0.join("single.epub")).unwrap());
    p.assert_clean();
}

#[test]
fn book_epub_counts_toward_cumulative_output_bytes() {
    let p = Project::new();
    p.source(NOTE_SOURCE);
    let font = chapter_font_dir();
    let base = [
        "--font-dir",
        font.to_str().unwrap(),
        "--body-font",
        "InkFacet Chapter",
        "--scale",
        "1.25",
    ];
    let plain = export_book(&p, Path::new("book.md"), "plain", &base);
    assert!(
        plain.status.success(),
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    let plain_dir = p.0.join("plain");
    let plain_manifest = check_book_directory(&plain_dir, 1);
    let plain_manifest_bytes = fs::metadata(plain_dir.join("manifest.tsv")).unwrap().len();
    assert!(plain_manifest.epub.is_none());
    let plain_total = plain_manifest.index_bytes
        + plain_manifest.rows.iter().map(|row| row.bytes).sum::<u64>()
        + plain_manifest_bytes;

    let epub_options = [
        "--epub",
        "publication.epub",
        "--epub-id",
        "urn:inkfacet:test:book-budget",
        "--epub-language",
        "zh-CN",
        "--epub-modified",
        "2026-12-28T00:00:00Z",
    ];
    let generous = export_book(
        &p,
        Path::new("book.md"),
        "generous",
        &[&base[..], &epub_options[..]].concat(),
    );
    assert!(
        generous.status.success(),
        "{}",
        String::from_utf8_lossy(&generous.stderr)
    );
    let generous_dir = p.0.join("generous");
    let manifest = check_book_directory(&generous_dir, 1);
    let epub = manifest
        .epub
        .clone()
        .expect("manifest records publication.epub");
    let manifest_bytes = fs::metadata(generous_dir.join("manifest.tsv"))
        .unwrap()
        .len();
    let total = manifest.index_bytes
        + manifest.rows.iter().map(|row| row.bytes).sum::<u64>()
        + epub.bytes
        + manifest_bytes;
    assert!(total > plain_total + epub.bytes);

    let tight = (total - 1).to_string();
    let out = export_book(
        &p,
        Path::new("book.md"),
        "tight",
        &[
            &base[..],
            &epub_options[..],
            &["--max-output-bytes", &tight],
        ]
        .concat(),
    );
    assert_eq!(out.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--max-output-bytes"), "{stderr}");
    assert!(!p.0.join("tight").exists());

    let smaller_than_plain_plus_epub = (plain_total + 100).to_string();
    let out = export_book(
        &p,
        Path::new("book.md"),
        "without-epub-budget",
        &[
            &base[..],
            &epub_options[..],
            &["--max-output-bytes", &smaller_than_plain_plus_epub],
        ]
        .concat(),
    );
    assert_eq!(out.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--max-output-bytes"));
    assert!(!p.0.join("without-epub-budget").exists());

    let sufficient = (total + 1024).to_string();
    let out = export_book(
        &p,
        Path::new("book.md"),
        "sufficient",
        &[
            &base[..],
            &epub_options[..],
            &["--max-output-bytes", &sufficient],
        ]
        .concat(),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sufficient_dir = p.0.join("sufficient");
    let sufficient_manifest = check_book_directory(&sufficient_dir, 1);
    assert_eq!(sufficient_manifest.epub, Some(epub));
    assert_eq!(
        fs::read(sufficient_dir.join("publication.epub")).unwrap(),
        fs::read(generous_dir.join("publication.epub")).unwrap()
    );
    p.assert_clean();
}

// Original cjpeg grayscale rendition of the 24×12 split-field card used by the importer.
#[test]
fn book_keeps_one_original_jpeg_for_repeated_figures() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let bytes=STANDARD.decode("/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAIBAQEBAQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYFBgYGBwkIBgcJBwYGCAsICQoKCgoKBggLDAsKDAkKCgr/wAALCAAMABgBAREA/8QAFQABAQAAAAAAAAAAAAAAAAAABwj/xAAYEAEAAwEAAAAAAAAAAAAAAAAACEWEw//aAAgBAQAAPwCUxnIqn0chmpgZyKp9HIZv/9k=").unwrap();
    let p = Project::new();
    fs::write(p.0.join("images/gray.jpg"), &bytes).unwrap();
    p.source(
        "## 第一节 弦长 {#gray}\n\n![弦长与半径](images/gray.jpg) {#one}\n\n![弦长与半径](images/gray.jpg) {#two}\n",
    );
    let font = chapter_font_dir();
    let out = export_book(
        &p,
        Path::new("book.md"),
        "book",
        &[
            "--font-dir",
            font.to_str().unwrap(),
            "--body-font",
            "InkFacet Chapter",
            "--epub",
            "publication.epub",
            "--epub-id",
            "urn:inkfacet:test:gray",
            "--epub-language",
            "en",
            "--epub-modified",
            "2026-01-01T00:00:00Z",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let book = p.0.join("book");
    let epub = fs::read(book.join("publication.epub")).unwrap();
    assert_eq!(epub.windows(bytes.len()).filter(|w| *w == bytes).count(), 1);
    let html = fs::read_to_string(book.join("index.html")).unwrap();
    assert_eq!(
        html.matches(&format!(
            "data:image/jpeg;base64,{}",
            STANDARD.encode(bytes)
        ))
        .count(),
        2
    );
    assert!(book.join("manifest.tsv").is_file());
    assert!(book.join("page-0001.png").is_file());
}
