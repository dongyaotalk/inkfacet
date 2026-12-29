use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const TABLES: [&str; 4] = [
    "tables/a.png",
    "tables/b1.jpg",
    "tables/b2.jpg",
    "tables/c.png",
];

fn repo_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/edition/chapter-html")
}

fn chapter_font_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chapter")
}

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-inspect-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("tables")).unwrap();
        fs::create_dir(dir.join("tmp")).unwrap();
        fs::copy(repo_dir().join("chapter.html"), dir.join("chapter.html")).unwrap();
        fs::copy(repo_dir().join("chapter.json"), dir.join("chapter.json")).unwrap();
        for table in TABLES {
            fs::copy(repo_dir().join(table), dir.join(table)).unwrap();
        }
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.path(name), bytes).unwrap();
    }

    fn tree(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(root: &Path, current: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(current).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if path.is_dir() {
                    visit(root, &path, out);
                } else {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        fs::read(&path).unwrap(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        visit(&self.0, &self.0, &mut out);
        out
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

    fn inspect(&self, args: &[&str]) -> Output {
        let before = self.tree();
        let out = self.run(args);
        assert_eq!(self.tree(), before, "inspect changed project files");
        assert!(
            fs::read_dir(self.0.join("tmp")).unwrap().next().is_none(),
            "inspect left temporary files"
        );
        out
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn image_chapter(entries: &[(&str, &str)]) -> String {
    let mut html = String::from(
        "<div class=\"ChapterWrap Content\" data-id=\"04\">\n  <h1 class=\"Chapter\">1 量</h1>\n  <p id=\"07\" anchor=\"\">河岸上有圆。</p>\n",
    );
    for (group, path) in entries {
        html.push_str(&format!(
            "  <div role=\"section\" class=\"section figure-center\" id=\"{group}\" anchor=\"\">\n    <h4 role=\"figure\" class=\"figure tc\">表 {group}</h4>\n    <h4 role=\"figure\" class=\"figure tc\"/>\n    <div data-image=\"true\"><img src=\"\" data-src=\"{path}\" type=\"table\"/></div>\n  </div>\n"
        ));
    }
    html.push_str("</div>\n");
    html
}

#[test]
fn inspect_reports_structure_then_every_missing_reference_without_writing() {
    let p = Project::new();
    fs::remove_dir_all(p.path("tables")).unwrap();
    let out = p.inspect(&["inspect", "chapter.html", "--input-format", "chapter-html"]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.starts_with("structure: ok\n"), "{text}");
    assert!(text.contains("input_format: chapter-html\n"), "{text}");
    assert!(text.contains("newline-warning: none\n"), "{text}");
    assert!(text.contains("levels: 3\n"), "{text}");
    assert!(text.contains("sections: 7\n"), "{text}");
    assert!(text.contains("nodes: 39\n"), "{text}");
    assert!(text.contains("paragraphs: 29\n"), "{text}");
    assert!(text.contains("groups: 3\n"), "{text}");
    assert!(text.contains("references: 4\n"), "{text}");
    assert!(text.contains("unique_resources: 4\n"), "{text}");
    assert!(text.contains("outline:\n"), "{text}");
    let lines = [
        "missing: group=\"06\" part=1 path=\"tables/a.png\"",
        "missing: group=\"024\" part=1 path=\"tables/b1.jpg\"",
        "missing: group=\"024\" part=2 path=\"tables/b2.jpg\"",
        "missing: group=\"91\" part=1 path=\"tables/c.png\"",
    ];
    let mut cursor = 0;
    for line in lines {
        let found = text[cursor..]
            .find(line)
            .unwrap_or_else(|| panic!("missing diagnostic {line:?} in {text}"));
        cursor += found + line.len();
    }
    assert!(
        text.contains("assets=failed\n")
            && text.contains("diagnostics: total=4 missing=4 shown=4 omitted=0\n"),
        "{text}"
    );
    assert!(text.contains("fonts=unchecked\n"), "{text}");
    assert!(!text.contains("河岸上"), "inspect leaked full text");
    let err = stderr(&out);
    assert!(err.contains("4 image problem(s)"), "{err}");
    assert!(err.contains("tables/a.png"), "{err}");
    assert!(!err.contains("fonts=checked"), "{err}");
}

#[test]
fn inspect_structure_only_needs_no_assets_fonts_or_outputs() {
    let p = Project::new();
    fs::remove_dir_all(p.path("tables")).unwrap();
    let out = p.inspect(&[
        "inspect",
        "chapter.html",
        "--input-format",
        "chapter-html",
        "--structure-only",
        "--assets-dir",
        "missing-root",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("structure: ok\n"), "{text}");
    assert!(text.contains("references: 4\n"), "{text}");
    assert!(text.contains("assets=unchecked\n"), "{text}");
    assert!(text.contains("fonts=unchecked\n"), "{text}");
    assert!(!text.contains("missing:"), "{text}");
    assert!(!text.contains("tables/"), "{text}");
    assert!(!text.contains("河岸上"), "{text}");
    assert_eq!(stderr(&out), "");
}

#[test]
fn inspect_reports_only_the_missing_second_part() {
    let p = Project::new();
    fs::remove_file(p.path("tables/b2.jpg")).unwrap();
    let out = p.inspect(&["inspect", "chapter.html", "--input-format", "chapter-html"]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("missing: group=\"024\" part=2 path=\"tables/b2.jpg\"\n"),
        "{text}"
    );
    assert_eq!(text.matches("missing: group=").count(), 1, "{text}");
    assert!(!text.contains("tables/a.png"), "{text}");
    assert!(!text.contains("tables/b1.jpg"), "{text}");
    assert!(!text.contains("tables/c.png"), "{text}");
    assert!(
        text.contains("diagnostics: total=1 missing=1 shown=1 omitted=0\n"),
        "{text}"
    );
}

#[test]
fn inspect_rejects_the_last_corrupted_image_before_publication() {
    let p = Project::new();
    let bytes = fs::read(repo_dir().join("tables/c.png")).unwrap();
    p.write("tables/c.png", &bytes[..bytes.len() - 2]);
    let out = p.inspect(&["inspect", "chapter.html", "--input-format", "chapter-html"]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("assets=failed\n"), "{text}");
    assert!(
        text.contains("problem: group=\"91\" part=1 path=\"tables/c.png\":"),
        "{text}"
    );
    assert!(text.contains("truncated PNG"), "{text}");
    assert!(!text.contains("missing:"), "{text}");
    assert!(
        text.contains("diagnostics: total=1 missing=0 shown=1 omitted=0\n"),
        "{text}"
    );
    assert!(stderr(&out).contains("tables/c.png"), "{}", stderr(&out));
}

#[test]
fn inspect_bounds_missing_diagnostics_but_reports_the_full_total() {
    let p = Project::new();
    let entries: Vec<(String, String)> = (0..100)
        .map(|index| (format!("{}", 100 + index), format!("tables/m{index}.png")))
        .collect();
    let borrowed: Vec<(&str, &str)> = entries
        .iter()
        .map(|(group, path)| (group.as_str(), path.as_str()))
        .collect();
    p.write("hundred.html", image_chapter(&borrowed).as_bytes());
    let out = p.inspect(&["inspect", "hundred.html", "--input-format", "chapter-html"]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("groups: 100\n"), "{text}");
    assert!(text.contains("references: 100\n"), "{text}");
    assert!(text.contains("unique_resources: 100\n"), "{text}");
    assert_eq!(text.matches("missing: group=").count(), 64, "{text}");
    assert!(text.contains("missing: group=\"100\" part=1 path=\"tables/m0.png\"\n"));
    assert!(text.contains("missing: group=\"163\" part=1 path=\"tables/m63.png\"\n"));
    assert!(!text.contains("group=\"164\""), "{text}");
    assert!(!text.contains("m99.png"), "{text}");
    assert!(
        text.contains("diagnostics: total=100 missing=100 shown=64 omitted=36\n"),
        "{text}"
    );
    assert!(text.contains("assets=failed\n"), "{text}");
    assert!(text.contains("fonts=unchecked\n"), "{text}");
}

#[test]
fn inspect_shares_repeated_assets_and_checks_exact_input_and_resource_limits() {
    let p = Project::new();
    let html = image_chapter(&[("100", "tables/a.png"), ("101", "tables/a.png")]);
    p.write("twice.html", html.as_bytes());
    let out = p.inspect(&["inspect", "twice.html", "--input-format", "chapter-html"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("references: 2\n"), "{text}");
    assert!(text.contains("unique_resources: 1\n"), "{text}");
    assert!(text.contains("assets=checked\n"), "{text}");
    assert!(
        text.contains("assets-summary: unique=1 references=2\n"),
        "{text}"
    );
    assert!(text.contains("fonts=unchecked\n"), "{text}");

    let source_len = html.len() as u64;
    let png_len = fs::metadata(repo_dir().join("tables/a.png")).unwrap().len();
    let exact_input = (source_len + png_len).to_string();
    let short_input = (source_len + png_len - 1).to_string();
    let exact_html = p.inspect(&[
        "inspect",
        "twice.html",
        "--input-format",
        "chapter-html",
        "--max-input-bytes",
        &exact_input,
    ]);
    assert!(exact_html.status.success(), "{}", stderr(&exact_html));
    let short_html = p.inspect(&[
        "inspect",
        "twice.html",
        "--input-format",
        "chapter-html",
        "--max-input-bytes",
        &short_input,
    ]);
    assert_eq!(short_html.status.code(), Some(3));
    assert!(
        stdout(&short_html).contains("--max-input-bytes"),
        "{}",
        stdout(&short_html)
    );

    let exact_resource = (96 * 64 * 4).to_string();
    let short_resource = (96 * 64 * 4 - 1).to_string();
    let exact_ok = p.inspect(&[
        "inspect",
        "twice.html",
        "--input-format",
        "chapter-html",
        "--max-resource-bytes",
        &exact_resource,
    ]);
    assert!(exact_ok.status.success(), "{}", stderr(&exact_ok));
    let short_ok = p.inspect(&[
        "inspect",
        "twice.html",
        "--input-format",
        "chapter-html",
        "--max-resource-bytes",
        &short_resource,
    ]);
    assert_eq!(short_ok.status.code(), Some(3));
    assert!(
        stdout(&short_ok).contains("--max-resource-bytes"),
        "{}",
        stdout(&short_ok)
    );
    let text = stdout(&short_ok);
    assert_eq!(text.matches("problem: group=").count(), 2, "{text}");
    assert!(text.contains("diagnostics: total=2 missing=0 shown=2 omitted=0\n"));
}

#[test]
fn inspect_selects_explicit_html_json_and_multiline_compatibility() {
    let p = Project::new();
    let json = p.inspect(&["inspect", "chapter.json", "--input-format", "chapter-json"]);
    assert!(json.status.success(), "{}", stderr(&json));
    let text = stdout(&json);
    assert!(text.contains("input_format: chapter-json\n"), "{text}");
    assert!(text.contains("newline-warning: none\n"), "{text}");
    assert!(text.contains("sections: 7\n"), "{text}");
    assert!(text.contains("unique_resources: 4\n"), "{text}");
    assert!(text.contains("assets=checked\n"), "{text}");

    let multiline = repo_dir().join("multiline.txt");
    let path = multiline.to_str().unwrap();
    let strict = p.inspect(&["inspect", path, "--input-format", "chapter-json"]);
    assert_eq!(strict.status.code(), Some(3), "{}", stderr(&strict));
    assert!(
        stderr(&strict).contains("raw line break is not accepted"),
        "{}",
        stderr(&strict)
    );
    let relaxed = p.inspect(&[
        "inspect",
        path,
        "--input-format",
        "chapter-json",
        "--allow-content-newlines",
    ]);
    assert!(relaxed.status.success(), "{}", stderr(&relaxed));
    let relaxed_text = stdout(&relaxed);
    assert!(
        relaxed_text.contains("newline-warning: count=22 first=bytes 177..178\n"),
        "{relaxed_text}"
    );
    assert!(relaxed_text.contains("levels: 3\n"), "{relaxed_text}");
    assert!(relaxed_text.contains("sections: 7\n"), "{relaxed_text}");
    assert!(relaxed_text.contains("nodes: 39\n"), "{relaxed_text}");
    assert!(relaxed_text.contains("paragraphs: 29\n"), "{relaxed_text}");
    assert!(relaxed_text.contains("groups: 3\n"), "{relaxed_text}");
    assert!(relaxed_text.contains("assets=checked\n"), "{relaxed_text}");
    assert!(
        relaxed_text.contains("assets-summary: unique=4 references=4\n"),
        "{relaxed_text}"
    );
}

#[test]
fn inspect_font_preflight_positive_negative_and_budget_boundaries() {
    let p = Project::new();
    let font_dir = chapter_font_dir();
    let font_arg = font_dir.to_str().unwrap();
    let args = [
        "inspect",
        "chapter.html",
        "--input-format",
        "chapter-html",
        "--font-dir",
        font_arg,
        "--body-font",
        "InkFacet Chapter",
    ];
    let positive = p.inspect(&args);
    assert!(positive.status.success(), "{}", stderr(&positive));
    let text = stdout(&positive);
    assert!(text.contains("assets=checked\n"), "{text}");
    assert!(text.contains("fonts=checked\n"), "{text}");
    assert!(
        text.contains(
            "font-preflight: cmap coverage only; shaping, layout and system fallback are not checked\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "font: family=\"InkFacet Chapter\" file=\"InkFacetChapter.otf\" face=0 loaded_faces=1 unique_chars=220 missing_chars=0\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("font-summary: unique_chars=220 missing_chars=0 shown=0 omitted=0\n"),
        "{text}"
    );
    assert_eq!(stderr(&positive), "");

    let source = fs::read_to_string(repo_dir().join("chapter.html")).unwrap();
    p.write("chapter.html", source.replace("河岸", "龘岸").as_bytes());
    let negative = p.inspect(&args);
    assert_eq!(negative.status.code(), Some(3), "{}", stderr(&negative));
    let text = stdout(&negative);
    assert!(
        text.contains("missing-char: U+9F98 '龘' node=\"p3037\" kind=paragraph key=\"07\"\n"),
        "{text}"
    );
    assert!(
        text.contains("font-summary: unique_chars=220 missing_chars=1 shown=1 omitted=0\n"),
        "{text}"
    );
    assert!(
        stderr(&negative).contains("U+9F98"),
        "{}",
        stderr(&negative)
    );

    p.write("chapter.html", source.as_bytes());
    let source_len = source.len() as u64;
    let assets_input: Vec<u64> = TABLES
        .iter()
        .map(|name| fs::metadata(repo_dir().join(name)).unwrap().len())
        .collect();
    let asset_input: u64 = assets_input.iter().sum();
    let font_len = fs::metadata(font_dir.join("InkFacetChapter.otf"))
        .unwrap()
        .len();
    let exact_input = (source_len + asset_input + font_len).to_string();
    let short_input = (source_len + asset_input + font_len - 1).to_string();
    let exact_input_out = p.inspect(&[&args[..], &["--max-input-bytes", &exact_input]].concat());
    assert!(
        exact_input_out.status.success(),
        "{}",
        stderr(&exact_input_out)
    );
    let short_input_out = p.inspect(&[&args[..], &["--max-input-bytes", &short_input]].concat());
    assert_eq!(short_input_out.status.code(), Some(3));
    assert!(
        stderr(&short_input_out).contains("--max-input-bytes"),
        "{}",
        stderr(&short_input_out)
    );
    assert!(
        stdout(&short_input_out).contains("fonts=failed\n"),
        "{}",
        stdout(&short_input_out)
    );

    // 96×64×4 + 128×80×4 + 128×96×4 + 80×64×4 = 135168 bytes of image buffers.
    let exact_resource = (135168 + font_len as usize).to_string();
    let short_resource = (135168 + font_len as usize - 1).to_string();
    let exact_resource_out =
        p.inspect(&[&args[..], &["--max-resource-bytes", &exact_resource]].concat());
    assert!(
        exact_resource_out.status.success(),
        "{}",
        stderr(&exact_resource_out)
    );
    let short_resource_out =
        p.inspect(&[&args[..], &["--max-resource-bytes", &short_resource]].concat());
    assert_eq!(short_resource_out.status.code(), Some(3));
    assert!(
        stderr(&short_resource_out).contains("--max-resource-bytes"),
        "{}",
        stderr(&short_resource_out)
    );
    assert!(!p.path("out.html").exists());

    let wrong_family = p.inspect(&[
        "inspect",
        "chapter.html",
        "--input-format",
        "chapter-html",
        "--font-dir",
        font_arg,
        "--body-font",
        "Missing Family",
    ]);
    assert_eq!(wrong_family.status.code(), Some(3));
    assert!(stderr(&wrong_family).contains("unknown font family"));
    assert!(stdout(&wrong_family).contains("fonts=failed\n"));
    let missing_dir = p.inspect(&[
        "inspect",
        "chapter.html",
        "--input-format",
        "chapter-html",
        "--font-dir",
        "missing-fonts",
        "--body-font",
        "InkFacet Chapter",
    ]);
    assert_eq!(missing_dir.status.code(), Some(3));
    assert!(stderr(&missing_dir).contains("font preflight"));
}

#[test]
fn inspect_rejects_argument_conflicts_with_exit_two_and_help_lists_only_inspect_options() {
    let p = Project::new();
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["inspect", "chapter.html"], "missing --input-format"),
        (
            vec!["inspect", "chapter.html", "--input-format", "markdown"],
            "--input-format must be chapter-html or chapter-json",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--allow-content-newlines",
            ],
            "only valid with --input-format chapter-json",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--font-dir",
                "fonts",
            ],
            "must be supplied together",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--body-font",
                "InkFacet Chapter",
            ],
            "must be supplied together",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--structure-only",
                "--font-dir",
                "fonts",
                "--body-font",
                "InkFacet Chapter",
            ],
            "cannot be combined with font checks",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--input-format",
                "chapter-html",
            ],
            "duplicate option",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--unknown",
                "x",
            ],
            "invalid option",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--max-input-bytes",
                "0",
            ],
            "must be positive",
        ),
        (
            vec![
                "inspect",
                "chapter.html",
                "--input-format",
                "chapter-html",
                "--max-resource-bytes",
                "-1",
            ],
            "must be positive",
        ),
    ];
    for (args, needle) in cases {
        let out = p.inspect(&args);
        let err = stderr(&out);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {err}");
        assert!(err.contains("arguments:"), "{args:?}: {err}");
        assert!(err.contains(needle), "{args:?}: {err}");
        assert!(stdout(&out).is_empty(), "{args:?}: {}", stdout(&out));
    }
    let help = p.inspect(&["--help"]);
    assert!(help.status.success());
    let text = stdout(&help);
    assert!(
        text.contains("inkfacet inspect INPUT --input-format chapter-html|chapter-json [OPTIONS]")
    );
    assert!(text.contains("--structure-only"));
    assert!(text.contains("Cmap coverage is not shaping or layout proof; no system fallback"));
    assert!(!text.contains("edition INPUT.md --input-format"));
}
