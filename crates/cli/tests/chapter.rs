use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tiny_skia::Pixmap;

const EPUB_ID: &str = "urn:inkfacet:chapter-demo";
const EPUB_LANGUAGE: &str = "zh-CN";
const EPUB_MODIFIED: &str = "2026-01-01T00:00:00Z";
const TABLE_PATHS: [&str; 4] = [
    "tables/a.png",
    "tables/b1.jpg",
    "tables/b2.jpg",
    "tables/c.png",
];

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-chapter-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("tmp")).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn run(&self, args: &[String]) -> Output {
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

fn fixture(name: &str) -> String {
    workspace()
        .join("examples/edition/chapter-html")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    fs::read(workspace().join("examples/edition/chapter-html").join(name)).unwrap()
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn font_dir() -> String {
    workspace()
        .join("examples/chapter")
        .to_string_lossy()
        .into_owned()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn font_args() -> Vec<String> {
    strings(&["--font-dir", &font_dir(), "--body-font", "InkFacet Chapter"])
}

fn metadata_args(epub: &str) -> Vec<String> {
    strings(&[
        "--epub",
        epub,
        "--epub-id",
        EPUB_ID,
        "--epub-language",
        EPUB_LANGUAGE,
        "--epub-modified",
        EPUB_MODIFIED,
    ])
}

fn success(output: &Output, context: &str) {
    assert!(
        output.status.success(),
        "{context}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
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

fn stored_zip_entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let eocd = (0..=bytes.len().saturating_sub(22))
        .rev()
        .find(|&index| bytes.get(index..index + 4) == Some(&b"PK\x05\x06"[..]))
        .expect("EPUB has an end-of-central-directory record");
    let count = usize::from(u16::from_le_bytes(
        bytes[eocd + 10..eocd + 12].try_into().unwrap(),
    ));
    let mut position = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        assert_eq!(bytes.get(position..position + 4), Some(&b"PK\x01\x02"[..]));
        assert_eq!(
            u16::from_le_bytes(bytes[position + 10..position + 12].try_into().unwrap()),
            0,
            "all EPUB entries must be stored"
        );
        let flags = u16::from_le_bytes(bytes[position + 8..position + 10].try_into().unwrap());
        assert_eq!(flags, 0);
        let size =
            u32::from_le_bytes(bytes[position + 20..position + 24].try_into().unwrap()) as usize;
        let name_len = usize::from(u16::from_le_bytes(
            bytes[position + 28..position + 30].try_into().unwrap(),
        ));
        let extra_len = usize::from(u16::from_le_bytes(
            bytes[position + 30..position + 32].try_into().unwrap(),
        ));
        let comment_len = usize::from(u16::from_le_bytes(
            bytes[position + 32..position + 34].try_into().unwrap(),
        ));
        let local =
            u32::from_le_bytes(bytes[position + 42..position + 46].try_into().unwrap()) as usize;
        let name =
            String::from_utf8(bytes[position + 46..position + 46 + name_len].to_vec()).unwrap();
        assert_eq!(bytes.get(local..local + 4), Some(&b"PK\x03\x04"[..]));
        let local_name_len = usize::from(u16::from_le_bytes(
            bytes[local + 26..local + 28].try_into().unwrap(),
        ));
        let local_extra_len = usize::from(u16::from_le_bytes(
            bytes[local + 28..local + 30].try_into().unwrap(),
        ));
        let start = local + 30 + local_name_len + local_extra_len;
        entries.push((name, bytes[start..start + size].to_vec()));
        position += 46 + name_len + extra_len + comment_len;
    }
    entries
}

fn zip_entry<'a>(entries: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
    entries
        .iter()
        .find(|(entry, _)| entry == name)
        .map(|(_, bytes)| bytes.as_slice())
        .unwrap_or_else(|| panic!("missing EPUB entry {name}"))
}

fn embedded_images(html: &str) -> Vec<(String, Vec<u8>)> {
    let mut images = Vec::new();
    for tag in html.split("<img ").skip(1) {
        let rest = tag.split_once("src=\"data:").unwrap().1;
        let (source, _) = rest.split_once('"').unwrap();
        let (mime, payload) = source.split_once(";base64,").unwrap();
        images.push((mime.to_string(), STANDARD.decode(payload).unwrap()));
    }
    images
}

fn assert_chapter_html(html: &str) {
    assert!(html.starts_with("<!doctype html>\n"));
    assert_eq!(html.matches("<section ").count(), 7);
    assert_eq!(html.matches("<h1 ").count(), 1);
    assert_eq!(html.matches("<h2 ").count(), 3);
    assert_eq!(html.matches("<h3 ").count(), 3);
    assert_eq!(html.matches("<figure ").count(), 3);
    assert_eq!(html.matches("<figcaption").count(), 3);
    assert_eq!(html.matches("data-source-kind=\"table\"").count(), 7);
    for caption in [
        "表 1 测点与弦线",
        "表 2 上下片的复核图",
        "表 3 小图记录",
        "表 2 上下片的复核图 第 1 片",
        "表 2 上下片的复核图 第 2 片",
    ] {
        assert!(
            html.contains(caption),
            "missing caption/alternative {caption:?}"
        );
    }
    assert!(!html.contains("src=\"tables/"));
    assert!(!html.contains("src=\"images/"));
    let images = embedded_images(html);
    let expected = [
        ("image/png", fixture_bytes("tables/a.png")),
        ("image/jpeg", fixture_bytes("tables/b1.jpg")),
        ("image/jpeg", fixture_bytes("tables/b2.jpg")),
        ("image/png", fixture_bytes("tables/c.png")),
    ];
    assert_eq!(images.len(), expected.len());
    for ((mime, bytes), (expected_mime, expected_bytes)) in images.iter().zip(expected) {
        assert_eq!(mime, expected_mime);
        assert_eq!(bytes, &expected_bytes);
    }
}

fn assert_chapter_epub(epub: &[u8]) {
    let entries = stored_zip_entries(epub);
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "mimetype",
            "META-INF/container.xml",
            "EPUB/package.opf",
            "EPUB/nav.xhtml",
            "EPUB/content.xhtml",
            "EPUB/images/tables/a.png",
            "EPUB/images/tables/b1.jpg",
            "EPUB/images/tables/b2.jpg",
            "EPUB/images/tables/c.png",
        ]
    );
    assert_eq!(zip_entry(&entries, "mimetype"), b"application/epub+zip");
    let opf = String::from_utf8(zip_entry(&entries, "EPUB/package.opf").to_vec()).unwrap();
    assert!(opf.contains(EPUB_ID));
    assert!(opf.contains(EPUB_LANGUAGE));
    assert!(opf.contains(EPUB_MODIFIED));
    assert!(opf.contains("properties=\"nav\""));
    assert!(!opf.contains("properties=\"mathml\""));
    assert!(opf.contains("media-type=\"image/png\""));
    assert!(opf.contains("media-type=\"image/jpeg\""));
    assert_eq!(opf.matches("<itemref ").count(), 1);
    let nav = String::from_utf8(zip_entry(&entries, "EPUB/nav.xhtml").to_vec()).unwrap();
    assert_eq!(nav.matches("epub:type=\"toc\"").count(), 1);
    assert_eq!(nav.matches("<ol>").count(), 3);
    assert_eq!(nav.matches("href=\"content.xhtml#").count(), 7);
    let content = String::from_utf8(zip_entry(&entries, "EPUB/content.xhtml").to_vec()).unwrap();
    assert_eq!(content.matches("<h1 ").count(), 1);
    assert_eq!(content.matches("<h2 ").count(), 3);
    assert_eq!(content.matches("<h3 ").count(), 3);
    assert_eq!(content.matches("<figure ").count(), 3);
    assert_eq!(content.matches("<figcaption").count(), 3);
    assert_eq!(content.matches("<img ").count(), 4);
    assert_eq!(content.matches("data-part-count=\"2\"").count(), 1);
    assert!(content.contains("表 2 上下片的复核图 第 1 片"));
    assert!(content.contains("表 2 上下片的复核图 第 2 片"));
    assert!(!content.contains("data:image"));
    for path in TABLE_PATHS {
        let entry = format!("EPUB/images/{path}");
        assert_eq!(
            zip_entry(&entries, &entry),
            fixture_bytes(path).as_slice(),
            "packaged bytes differ for {path}"
        );
        assert!(content.contains(&format!("src=\"images/{path}\"")));
    }
}

fn assert_arg_error(p: &Project, args: &[String], needle: &str) {
    let out = p.run(args);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
    assert!(stderr.contains("arguments:"), "{args:?}: {stderr}");
    assert!(stderr.contains(needle), "{args:?}: {stderr}");
    assert!(out.stdout.is_empty());
    assert!(!p.path("out.html").exists());
    assert!(!p.path("out.png").exists());
}

#[test]
fn help_lists_chapter_modes_and_argument_conflicts_exit_two() {
    let p = Project::new();
    let help = p.run(&strings(&["--help"]));
    success(&help, "--help");
    let text = String::from_utf8_lossy(&help.stdout);
    for needle in [
        "inkfacet edition INPUT --input-format chapter-html|chapter-json --html OUTPUT.html --png OUTPUT.png [OPTIONS]",
        "inkfacet edition INPUT --input-format chapter-html|chapter-json --book-dir NEWDIR [OPTIONS]",
        "--input-format FORMAT",
        "markdown (default), chapter-html or chapter-json",
        "--assets-dir DIR",
        "--allow-content-newlines",
        "Chapter inputs (--input-format chapter-html|chapter-json) require paired",
        "Exit status:",
        "2  invalid",
        "3  input",
        "4  render",
        "5  output",
    ] {
        assert!(text.contains(needle), "help missing {needle:?}");
    }

    let html_input = fixture("chapter.html");
    let markdown_input = workspace()
        .join("examples/edition/chord-note.md")
        .to_string_lossy()
        .into_owned();
    let base = strings(&[
        "edition",
        &html_input,
        "--input-format",
        "chapter-html",
        "--html",
        "out.html",
        "--png",
        "out.png",
    ]);
    assert_arg_error(
        &p,
        &base,
        "chapter input formats require --font-dir and --body-font",
    );
    let mut only_font_dir = base.clone();
    only_font_dir.extend(strings(&["--font-dir", &font_dir()]));
    assert_arg_error(&p, &only_font_dir, "must be supplied together");

    let mut chapter = base.clone();
    chapter.extend(font_args());

    let mut bad_format = chapter.clone();
    let pos = bad_format
        .iter()
        .position(|arg| arg == "chapter-html")
        .unwrap();
    bad_format[pos] = "epub".into();
    assert_arg_error(
        &p,
        &bad_format,
        "--input-format must be markdown, chapter-html or chapter-json",
    );

    assert_arg_error(
        &p,
        &strings(&["edition", &html_input, "--input-format"]),
        "expected a value",
    );

    let mut newline_compat = chapter.clone();
    newline_compat.push("--allow-content-newlines".into());
    assert_arg_error(
        &p,
        &newline_compat,
        "--allow-content-newlines is only valid with --input-format chapter-json",
    );

    let mut markdown_assets = strings(&[
        "edition",
        &markdown_input,
        "--input-format",
        "markdown",
        "--assets-dir",
        ".",
        "--html",
        "out.html",
        "--png",
        "out.png",
    ]);
    assert_arg_error(
        &p,
        &markdown_assets,
        "--assets-dir is only valid with --input-format chapter-html or chapter-json",
    );
    markdown_assets.push("--allow-content-newlines".into());
    assert_arg_error(
        &p,
        &markdown_assets,
        "--allow-content-newlines is only valid with --input-format chapter-json",
    );

    let mut overwrite = chapter.clone();
    let out_html = overwrite.iter().position(|arg| arg == "out.html").unwrap();
    overwrite[out_html] = html_input.clone();
    assert_arg_error(&p, &overwrite, "would overwrite input");

    let mut mixed = chapter.clone();
    mixed.push("--book-dir".into());
    mixed.push("book".into());
    assert_arg_error(
        &p,
        &mixed,
        "--book-dir cannot be combined with --html or --png",
    );

    let mut duplicate = chapter.clone();
    duplicate.push("--allow-content-newlines".into());
    duplicate.push("--allow-content-newlines".into());
    let out = p.run(&duplicate);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("duplicate option"), "{stderr}");
    p.assert_clean();
}

#[test]
fn single_page_matches_across_html_strict_json_and_compat_json() {
    let p = Project::new();
    let cases = [
        ("chapter-html", "chapter.html", None),
        ("chapter-json", "chapter.json", None),
        (
            "chapter-json",
            "multiline.txt",
            Some("--allow-content-newlines"),
        ),
    ];
    let mut outputs = Vec::new();
    for (index, (format, input, extra)) in cases.into_iter().enumerate() {
        let html = format!("single-{index}.html");
        let png = format!("single-{index}.png");
        let epub = format!("single-{index}.epub");
        let mut args = strings(&[
            "edition",
            &fixture(input),
            "--input-format",
            format,
            "--html",
            &html,
            "--png",
            &png,
            "--columns",
            "1",
            "--scale",
            "1.25",
            "--web-scale",
            "1.5",
        ]);
        args.extend(metadata_args(&epub));
        args.extend(font_args());
        if let Some(extra) = extra {
            args.push(extra.into());
        }
        let out = p.run(&args);
        success(&out, format);
        if input == "multiline.txt" {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("newline"),
                "compatibility run should report its newline normalization"
            );
        }
        outputs.push((
            fs::read(p.path(&html)).unwrap(),
            fs::read(p.path(&png)).unwrap(),
            fs::read(p.path(&epub)).unwrap(),
        ));
    }
    for pair in outputs.windows(2) {
        assert_eq!(pair[0].0, pair[1].0, "HTML differs across carriers");
        assert_eq!(pair[0].1, pair[1].1, "PNG differs across carriers");
        assert_eq!(pair[0].2, pair[1].2, "EPUB differs across carriers");
    }
    let html = String::from_utf8(outputs[0].0.clone()).unwrap();
    assert_chapter_html(&html);
    assert_chapter_epub(&outputs[0].2);
    let pixmap = Pixmap::decode_png(&outputs[0].1).unwrap();
    assert_eq!((pixmap.width(), pixmap.height()), (525, 744));
    assert!(ink(&pixmap) > 1000);
    p.assert_clean();
}

#[derive(Debug)]
struct Row {
    page: usize,
    file: String,
    width: u32,
    height: u32,
    scale: String,
    bytes: u64,
}

#[derive(Debug)]
struct Manifest {
    index_bytes: u64,
    epub: Option<(String, u64)>,
    rows: Vec<Row>,
}

fn read_manifest(dir: &Path) -> Manifest {
    let raw = fs::read_to_string(dir.join("manifest.tsv")).unwrap();
    let body = raw
        .strip_suffix('\n')
        .expect("manifest needs final newline");
    let lines: Vec<&str> = body.split('\n').collect();
    assert!(lines.len() >= 6, "manifest too short: {raw:?}");
    assert_eq!(lines[0], "format_version\t1");
    let page_count: usize = lines[1]
        .strip_prefix("page_count\t")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(lines[2], "index_file\tindex.html");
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
        let bytes: u64 = lines
            .get(cursor + 1)
            .and_then(|line| line.strip_prefix("epub_bytes\t"))
            .unwrap()
            .parse()
            .unwrap();
        cursor += 2;
        Some((file, bytes))
    } else {
        None
    };
    assert_eq!(
        lines.get(cursor).copied(),
        Some("page\tfile\twidth_px\theight_px\tscale\tbytes")
    );
    assert_eq!(lines.len(), cursor + 1 + page_count);
    let rows = lines[cursor + 1..]
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 6);
            let page = index + 1;
            assert_eq!(cols[0], page.to_string());
            assert_eq!(cols[1], format!("page-{page:04}.png"));
            Row {
                page,
                file: cols[1].to_string(),
                width: cols[2].parse().unwrap(),
                height: cols[3].parse().unwrap(),
                scale: cols[4].to_string(),
                bytes: cols[5].parse().unwrap(),
            }
        })
        .collect();
    Manifest {
        index_bytes,
        epub,
        rows,
    }
}

fn directory_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn book_matches_single_page_for_one_and_two_columns_at_two_scales() {
    let p = Project::new();
    let profiles = [("1", "1.25", 525_u32, 744_u32), ("2", "2", 840, 1190)];
    let mut book_html = Vec::new();
    let mut book_epub = Vec::new();
    for (columns, scale, width, height) in profiles {
        let book_dir = format!("book-{columns}-{scale}");
        let mut args = strings(&[
            "edition",
            &fixture("chapter.json"),
            "--input-format",
            "chapter-json",
            "--book-dir",
            &book_dir,
            "--columns",
            columns,
            "--scale",
            scale,
        ]);
        args.extend(metadata_args("publication.epub"));
        args.extend(font_args());
        let out = p.run(&args);
        success(&out, &book_dir);
        let dir = p.path(&book_dir);
        let manifest = read_manifest(&dir);
        assert!(
            manifest.rows.len() >= 2,
            "fixture must produce multiple pages to exercise ordering and limits"
        );
        let mut expected_names = vec![
            "index.html".to_string(),
            "manifest.tsv".to_string(),
            "publication.epub".to_string(),
        ];
        expected_names.extend(manifest.rows.iter().map(|row| row.file.clone()));
        expected_names.sort();
        assert_eq!(directory_names(&dir), expected_names);

        let index = fs::read(dir.join("index.html")).unwrap();
        assert_eq!(index.len() as u64, manifest.index_bytes);
        assert_chapter_html(&String::from_utf8(index.clone()).unwrap());
        let (epub_name, epub_bytes) = manifest.epub.as_ref().unwrap();
        assert_eq!(epub_name, "publication.epub");
        let epub = fs::read(dir.join(epub_name)).unwrap();
        assert_eq!(epub.len() as u64, *epub_bytes);
        assert_chapter_epub(&epub);
        let mut total = manifest.index_bytes + *epub_bytes;
        for row in &manifest.rows {
            assert_eq!(row.scale, scale);
            assert_eq!((row.width, row.height), (width, height));
            let bytes = fs::read(dir.join(&row.file)).unwrap();
            assert_eq!(bytes.len() as u64, row.bytes);
            let image = Pixmap::decode_png(&bytes).unwrap();
            assert_eq!((image.width(), image.height()), (width, height));
            assert!(ink(&image) > 1000, "page {} is blank", row.page);
            total += row.bytes;
        }
        assert_eq!(
            total + fs::metadata(dir.join("manifest.tsv")).unwrap().len(),
            fs::read_dir(&dir)
                .unwrap()
                .map(|entry| entry.unwrap().metadata().unwrap().len())
                .sum::<u64>()
        );

        for page in [1, manifest.rows.last().unwrap().page] {
            let page_html = format!("single-{columns}-{scale}-{page}.html");
            let page_png = format!("single-{columns}-{scale}-{page}.png");
            let mut single = strings(&[
                "edition",
                &fixture("chapter.json"),
                "--input-format",
                "chapter-json",
                "--html",
                &page_html,
                "--png",
                &page_png,
                "--page",
                &page.to_string(),
                "--columns",
                columns,
                "--scale",
                scale,
            ]);
            single.extend(font_args());
            success(&p.run(&single), &page_png);
            assert_eq!(fs::read(p.path(&page_html)).unwrap(), index);
            assert_eq!(
                fs::read(p.path(&page_png)).unwrap(),
                fs::read(dir.join(format!("page-{page:04}.png"))).unwrap()
            );
        }
        book_html.push(index);
        book_epub.push(epub);
    }
    assert_eq!(
        book_html[0], book_html[1],
        "HTML must not depend on print columns/scale"
    );
    assert_eq!(
        book_epub[0], book_epub[1],
        "EPUB must remain fixed across print profiles"
    );
    p.assert_clean();
}

#[test]
fn markdown_default_and_explicit_markdown_keep_legacy_outputs() {
    let p = Project::new();
    let input = workspace()
        .join("examples/edition/chord-note.md")
        .to_string_lossy()
        .into_owned();
    let mut outputs = Vec::new();
    for (index, format) in [None, Some("markdown")].into_iter().enumerate() {
        let html = format!("markdown-{index}.html");
        let png = format!("markdown-{index}.png");
        let epub = format!("markdown-{index}.epub");
        let mut args = strings(&[
            "edition",
            &input,
            "--html",
            &html,
            "--png",
            &png,
            "--columns",
            "2",
            "--web-scale",
            "1.5",
            "--scale",
            "1.25",
        ]);
        if let Some(format) = format {
            args.push("--input-format".into());
            args.push(format.into());
        }
        args.extend(metadata_args(&epub));
        args.extend(font_args());
        success(&p.run(&args), "legacy markdown");
        outputs.push((
            fs::read(p.path(&html)).unwrap(),
            fs::read(p.path(&png)).unwrap(),
            fs::read(p.path(&epub)).unwrap(),
        ));
    }
    assert_eq!(outputs[0].0, outputs[1].0);
    assert_eq!(outputs[0].1, outputs[1].1);
    assert_eq!(outputs[0].2, outputs[1].2);
    assert!(String::from_utf8_lossy(&outputs[0].0).contains("data:image/png;base64,"));
    let image = Pixmap::decode_png(&outputs[0].1).unwrap();
    assert_eq!((image.width(), image.height()), (525, 744));
    p.assert_clean();
}

#[test]
fn chapter_failures_return_three_and_never_create_outputs() {
    let p = Project::new();
    let strict_newline = {
        let mut args = strings(&[
            "edition",
            &fixture("multiline.txt"),
            "--input-format",
            "chapter-json",
            "--html",
            "out.html",
            "--png",
            "out.png",
        ]);
        args.extend(font_args());
        args
    };
    let out = p.run(&strict_newline);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(
        stderr.contains("raw line break is not accepted"),
        "{stderr}"
    );
    assert!(!p.path("out.html").exists() && !p.path("out.png").exists());

    let assets = p.path("missing-assets");
    fs::create_dir_all(assets.join("tables")).unwrap();
    for path in ["tables/a.png", "tables/b1.jpg", "tables/c.png"] {
        fs::copy(
            workspace().join("examples/edition/chapter-html").join(path),
            assets.join(path),
        )
        .unwrap();
    }
    let missing_assets = assets.to_string_lossy().into_owned();
    let mut missing_single = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--assets-dir",
        &missing_assets,
        "--html",
        "out.html",
        "--png",
        "out.png",
        "--epub",
        "out.epub",
    ]);
    missing_single.extend(metadata_args("out.epub").into_iter().skip(2));
    missing_single.extend(font_args());
    let out = p.run(&missing_single);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(stderr.contains("tables/b2.jpg"), "{stderr}");
    assert!(
        !p.path("out.html").exists() && !p.path("out.png").exists() && !p.path("out.epub").exists()
    );

    let mut missing_book = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--assets-dir",
        &missing_assets,
        "--book-dir",
        "book-missing",
    ]);
    missing_book.extend(font_args());
    let out = p.run(&missing_book);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(stderr.contains("tables/b2.jpg"), "{stderr}");
    assert!(!p.path("book-missing").exists());

    let page_out = {
        let mut args = strings(&[
            "edition",
            &fixture("chapter.json"),
            "--input-format",
            "chapter-json",
            "--html",
            "out.html",
            "--png",
            "out.png",
            "--page",
            "99",
        ]);
        args.extend(font_args());
        args
    };
    let out = p.run(&page_out);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(
        stderr.contains("physical page 99 outside 1..=5"),
        "{stderr}"
    );
    assert!(!p.path("out.html").exists() && !p.path("out.png").exists());

    let mut bad_input = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--max-input-bytes",
        "100",
        "--html",
        "out.html",
        "--png",
        "out.png",
    ]);
    bad_input.extend(font_args());
    let out = p.run(&bad_input);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(stderr.contains("exceed --max-input-bytes"), "{stderr}");
    assert!(!p.path("out.html").exists() && !p.path("out.png").exists());

    let mut bad_font = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--html",
        "out.html",
        "--png",
        "out.png",
    ]);
    bad_font.extend(strings(&[
        "--font-dir",
        "missing-fonts",
        "--body-font",
        "InkFacet Chapter",
    ]));
    let out = p.run(&bad_font);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(stderr.contains("font directory"), "{stderr}");
    assert!(!p.path("out.html").exists() && !p.path("out.png").exists());
    p.assert_clean();
}

#[test]
fn budgets_limits_protected_targets_and_rollback_keep_partial_output_unpublished() {
    let p = Project::new();
    let mut book_limit = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--book-dir",
        "book-limit",
        "--columns",
        "1",
        "--max-pages",
        "1",
    ]);
    book_limit.extend(font_args());
    let out = p.run(&book_limit);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{stderr}");
    assert!(stderr.contains("document has 5 pages"), "{stderr}");
    assert!(!p.path("book-limit").exists());

    let mut tiny_book = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--book-dir",
        "book-tiny",
        "--max-output-bytes",
        "1000",
    ]);
    tiny_book.extend(font_args());
    let out = p.run(&tiny_book);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(4), "{stderr}");
    assert!(stderr.contains("--max-output-bytes"), "{stderr}");
    assert!(!p.path("book-tiny").exists());

    let mut pixels = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--html",
        "tiny.html",
        "--png",
        "tiny.png",
        "--max-pixels",
        "100",
    ]);
    pixels.extend(font_args());
    let out = p.run(&pixels);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(4), "{stderr}");
    assert!(stderr.contains("pixels"), "{stderr}");
    assert!(!p.path("tiny.html").exists() && !p.path("tiny.png").exists());

    let mut rollback_book = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--book-dir",
        "book-good",
        "--columns",
        "2",
        "--scale",
        "1.25",
    ]);
    rollback_book.extend(font_args());
    success(&p.run(&rollback_book), "good book for rollback probe");
    let good = p.path("book-good");
    let total: u64 = fs::read_dir(&good)
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum();
    assert!(total > 1000);
    let mut late_limit = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--book-dir",
        "book-late",
        "--columns",
        "2",
        "--scale",
        "1.25",
        "--max-output-bytes",
        &(total - 1).to_string(),
    ]);
    late_limit.extend(font_args());
    let out = p.run(&late_limit);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(4), "{stderr}");
    assert!(stderr.contains("--max-output-bytes"), "{stderr}");
    assert!(
        !p.path("book-late").exists(),
        "failed book must roll back every owned file and remove its directory"
    );

    let sentinel = b"keep existing protected target\n";
    fs::write(p.path("protected.html"), sentinel).unwrap();
    let mut protected = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--html",
        "protected.html",
        "--png",
        "protected.png",
        "--epub",
        "protected.epub",
    ]);
    protected.extend(metadata_args("protected.epub").into_iter().skip(2));
    protected.extend(font_args());
    let out = p.run(&protected);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(5), "{stderr}");
    assert!(stderr.contains("already exists"), "{stderr}");
    assert_eq!(fs::read(p.path("protected.html")).unwrap(), sentinel);
    assert!(!p.path("protected.png").exists() && !p.path("protected.epub").exists());

    let foreign_dir = p.path("foreign-book");
    fs::create_dir(&foreign_dir).unwrap();
    fs::write(foreign_dir.join("keep.txt"), b"external\n").unwrap();
    let mut foreign = strings(&[
        "edition",
        &fixture("chapter.json"),
        "--input-format",
        "chapter-json",
        "--book-dir",
        "foreign-book",
    ]);
    foreign.extend(font_args());
    let out = p.run(&foreign);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(5), "{stderr}");
    assert!(stderr.contains("already exists"), "{stderr}");
    assert_eq!(directory_names(&foreign_dir), ["keep.txt"]);
    assert_eq!(
        fs::read(foreign_dir.join("keep.txt")).unwrap(),
        b"external\n"
    );
    p.assert_clean();
}
