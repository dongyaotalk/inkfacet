use inkfacet_content::{
    BuiltinVersion, ChapterDocument, ChapterParagraph, ChapterSection, FormulaExpr, Inline,
    SourceSpan, Theme, parse, resolve_builtin,
};
use inkfacet_edition_input::{
    AssetLimits, FontCheckErrorKind, FontCoverageLimits, FontSnapshot, InputFormat, VisibleNode,
    check_font_coverage, collect_visible_nodes, compile_chapter_recipe_print_from_snapshots,
    compile_document_recipe_print_from_snapshots, parse_chapter,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

fn font_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chapter")
}

fn font_file() -> PathBuf {
    font_dir().join("InkFacetChapter.otf")
}

fn nodes(items: &[(&str, &str, &str, &str)]) -> Vec<VisibleNode> {
    items
        .iter()
        .map(|(id, key, kind, text)| VisibleNode {
            id: (*id).to_owned(),
            key: (*key).to_owned(),
            kind: (*kind).to_owned(),
            text: (*text).to_owned(),
        })
        .collect()
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-edition-input-fonts-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn public_fixture_positive_coverage_across_carriers() {
    let html = parse_chapter(
        include_bytes!("../../../examples/edition/chapter-html/chapter.html"),
        InputFormat::HtmlFragment,
    )
    .unwrap();
    let json = parse_chapter(
        include_bytes!("../../../examples/edition/chapter-html/chapter.json"),
        InputFormat::JsonStrict,
    )
    .unwrap();
    let html_nodes = collect_visible_nodes(&html);
    let json_nodes = collect_visible_nodes(&json);
    assert_eq!(html_nodes.len(), 39);
    assert_eq!(html_nodes, json_nodes);
    let report = check_font_coverage(
        &font_dir(),
        "InkFacet Chapter",
        &html_nodes,
        FontCoverageLimits::default(),
    )
    .unwrap();
    assert_eq!(report.family, "InkFacet Chapter");
    assert_eq!(report.font_file, "InkFacetChapter.otf");
    assert_eq!(report.face_index, 0);
    assert_eq!(report.loaded_faces, 1);
    assert_eq!(report.unique_chars, 220);
    assert_eq!(report.missing_chars, 0);
    assert!(report.missing.is_empty());
    assert_eq!(report.missing_omitted, 0);
}

#[test]
fn public_subset_reports_absent_han_character_and_owning_node() {
    let report = check_font_coverage(
        &font_dir(),
        "InkFacet Chapter",
        &nodes(&[
            ("p1", "01", "paragraph", "圆与弦"),
            ("p2", "02", "paragraph", "龘龘"),
            ("p3", "03", "image table", "圆龘"),
        ]),
        FontCoverageLimits::default(),
    )
    .unwrap();
    assert_eq!(report.unique_chars, 4); // 圆 与 弦 龘
    assert_eq!(report.missing_chars, 1);
    assert_eq!(report.missing.len(), 1);
    assert_eq!(report.missing_omitted, 0);
    let missing = &report.missing[0];
    assert_eq!(missing.character, '龘');
    assert_eq!(missing.codepoint, 0x9F98);
    assert_eq!(missing.node_id, "p2");
    assert_eq!(missing.node_key, "02");
    assert_eq!(missing.node_kind, "paragraph");
}

#[test]
fn missing_character_diagnostics_are_bounded_with_total_preserved() {
    let text: String = (0_u32..70)
        .map(|offset| char::from_u32(0xE000 + offset).unwrap())
        .collect();
    let report = check_font_coverage(
        &font_dir(),
        "InkFacet Chapter",
        &nodes(&[("p1", "01", "paragraph", &text)]),
        FontCoverageLimits::default(),
    )
    .unwrap();
    assert_eq!(report.unique_chars, 70);
    assert_eq!(report.missing_chars, 70);
    assert_eq!(report.missing.len(), 64);
    assert_eq!(report.missing_omitted, 6);
    assert_eq!(report.missing[0].codepoint, 0xE000);
    assert_eq!(report.missing[63].codepoint, 0xE03F);
}

#[test]
fn unknown_family_empty_corrupt_and_symlink_directories_fail_explicitly() {
    let visible = nodes(&[("p1", "01", "paragraph", "圆")]);
    let error = check_font_coverage(
        &font_dir(),
        "Missing Family",
        &visible,
        FontCoverageLimits::default(),
    )
    .unwrap_err();
    assert_eq!(error.kind(), FontCheckErrorKind::UnknownFamily);
    assert!(error.to_string().contains("unknown font family"));

    let empty = Temp::new();
    let error = check_font_coverage(
        &empty.0,
        "InkFacet Chapter",
        &visible,
        FontCoverageLimits::default(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("no fonts"));

    let corrupt = Temp::new();
    fs::write(corrupt.0.join("broken.otf"), b"not a font").unwrap();
    let error = check_font_coverage(
        &corrupt.0,
        "InkFacet Chapter",
        &visible,
        FontCoverageLimits::default(),
    )
    .unwrap_err();
    assert_eq!(error.kind(), FontCheckErrorKind::InvalidFont);
    assert!(error.to_string().contains("invalid font"));

    let missing = check_font_coverage(
        &empty.0.join("absent"),
        "InkFacet Chapter",
        &visible,
        FontCoverageLimits::default(),
    )
    .unwrap_err();
    assert_eq!(missing.kind(), FontCheckErrorKind::Directory);

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let linked = Temp::new();
        symlink(font_file(), linked.0.join("linked.otf")).unwrap();
        let error = check_font_coverage(
            &linked.0,
            "InkFacet Chapter",
            &visible,
            FontCoverageLimits::default(),
        )
        .unwrap_err();
        assert_eq!(error.kind(), FontCheckErrorKind::File);
        assert!(error.to_string().contains("symlink"));
    }
}

#[test]
fn font_file_directory_and_total_budgets_have_exact_boundaries() {
    let temp = Temp::new();
    fs::copy(font_file(), temp.0.join("InkFacetChapter.otf")).unwrap();
    let len = fs::metadata(font_file()).unwrap().len();
    let len_bytes = len as usize;
    let visible = nodes(&[("p1", "01", "paragraph", "圆")]);

    let exact = FontCoverageLimits {
        max_input_bytes: len,
        max_resource_bytes: len_bytes,
        max_directory_entries: 1,
        max_font_files: 1,
        max_faces: 1,
    };
    let report = check_font_coverage(&temp.0, "InkFacet Chapter", &visible, exact).unwrap();
    assert_eq!(report.missing_chars, 0);

    let short_input = FontCoverageLimits {
        max_input_bytes: len - 1,
        ..exact
    };
    let error =
        check_font_coverage(&temp.0, "InkFacet Chapter", &visible, short_input).unwrap_err();
    assert_eq!(error.kind(), FontCheckErrorKind::Limit);
    assert!(error.to_string().contains("--max-input-bytes"));

    let short_resource = FontCoverageLimits {
        max_resource_bytes: len_bytes - 1,
        ..exact
    };
    let error =
        check_font_coverage(&temp.0, "InkFacet Chapter", &visible, short_resource).unwrap_err();
    assert_eq!(error.kind(), FontCheckErrorKind::ResourceLimit);
    assert!(error.to_string().contains("--max-resource-bytes"));

    for limits in [
        FontCoverageLimits {
            max_directory_entries: 0,
            ..exact
        },
        FontCoverageLimits {
            max_font_files: 0,
            ..exact
        },
        FontCoverageLimits {
            max_faces: 0,
            ..exact
        },
    ] {
        let error = check_font_coverage(&temp.0, "InkFacet Chapter", &visible, limits).unwrap_err();
        assert_eq!(error.kind(), FontCheckErrorKind::Limit);
        assert!(error.to_string().contains("more than"));
    }
}

#[test]
fn non_font_entries_are_ignored_within_the_directory_entry_budget() {
    let temp = Temp::new();
    fs::copy(font_file(), temp.0.join("InkFacetChapter.otf")).unwrap();
    fs::write(temp.0.join("README.txt"), b"not a font").unwrap();
    let report = check_font_coverage(
        &temp.0,
        "InkFacet Chapter",
        &nodes(&[("p1", "01", "paragraph", "圆")]),
        FontCoverageLimits {
            max_directory_entries: 2,
            ..FontCoverageLimits::default()
        },
    )
    .unwrap();
    assert_eq!(report.missing_chars, 0);
    let error = check_font_coverage(
        &temp.0,
        "InkFacet Chapter",
        &nodes(&[("p1", "01", "paragraph", "圆")]),
        FontCoverageLimits {
            max_directory_entries: 1,
            ..FontCoverageLimits::default()
        },
    )
    .unwrap_err();
    assert_eq!(error.kind(), FontCheckErrorKind::Limit);
}

#[test]
fn recipe_snapshot_uses_original_bytes_after_replacement_and_charges_two_families_once() {
    let temp = Temp::new();
    let sample =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/fonts/InkFacetSample.otf");
    let original = fs::read(font_file()).unwrap();
    let other = fs::read(sample).unwrap();
    fs::write(temp.0.join("a-body.otf"), &original).unwrap();
    fs::write(temp.0.join("b-heading.otf"), &other).unwrap();
    let total = original.len() + other.len();
    let limits = FontCoverageLimits {
        max_input_bytes: total as u64,
        max_resource_bytes: total,
        max_directory_entries: 2,
        max_font_files: 2,
        max_faces: 2,
    };
    assert_eq!(
        FontSnapshot::from_directory(
            &temp.0,
            FontCoverageLimits {
                max_input_bytes: total as u64 - 1,
                ..limits
            }
        )
        .unwrap_err()
        .kind(),
        FontCheckErrorKind::Limit
    );
    assert_eq!(
        FontSnapshot::from_directory(
            &temp.0,
            FontCoverageLimits {
                max_resource_bytes: total - 1,
                ..limits
            }
        )
        .unwrap_err()
        .kind(),
        FontCheckErrorKind::ResourceLimit
    );
    let snapshot = FontSnapshot::from_directory(&temp.0, limits).unwrap();
    assert_eq!(snapshot.file_count(), 2);
    assert_eq!(snapshot.face_count(), 2);
    assert_eq!(snapshot.input_bytes(), total as u64);
    assert_eq!(snapshot.copied_bytes(), total);
    assert_eq!(snapshot.peak_working_bytes(), total);

    // Replace a same-named font file after creating the snapshot.
    let replacement = temp.0.join("replacement.tmp");
    fs::write(&replacement, &other).unwrap();
    // Windows rename does not overwrite an existing destination.
    fs::remove_file(temp.0.join("a-body.otf")).unwrap();
    fs::rename(replacement, temp.0.join("a-body.otf")).unwrap();
    let staged_path;
    {
        let staged = snapshot.stage().unwrap();
        staged_path = staged.dir().to_owned();
        assert_eq!(staged.input_bytes(), total as u64);
        assert_eq!(staged.temp_storage_bytes(), total);
        assert_eq!(fs::read(staged.dir().join("a-body.otf")).unwrap(), original);
        assert_eq!(fs::read(staged.dir().join("b-heading.otf")).unwrap(), other);
        let report = staged
            .check_coverage(
                "InkFacet Chapter",
                &nodes(&[("p", "p", "paragraph", "圆桥")]),
            )
            .unwrap();
        assert_eq!(report.missing_chars, 0);
        assert_eq!(report.font_file, "a-body.otf");
        assert_eq!(report.face_index, 0);
        let report = staged
            .check_coverage("InkFacet Sample", &nodes(&[("s", "s", "section", "圆")]))
            .unwrap();
        assert_eq!(report.missing_chars, 0);
        assert_eq!(report.font_file, "b-heading.otf");
    }
    assert!(!staged_path.exists());

    let document = parse("## 圆 {#s1}\n\n圆桥 {#p1}\n").unwrap();
    let theme = Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Sample".to_string(),
        ..Theme::default()
    };
    let recipe = resolve_builtin(BuiltinVersion::ReadingV1).unwrap();
    let assets = HashMap::new();
    let print_limits = AssetLimits {
        max_input_bytes: total as u64,
        max_resource_bytes: total,
        ..AssetLimits::default()
    };
    let print = compile_document_recipe_print_from_snapshots(
        &document,
        &assets,
        &snapshot,
        &theme,
        &recipe,
        print_limits,
    )
    .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(print.budgets.input_bytes, total as u64);
    assert_eq!(print.budgets.copied_resource_bytes, total);
    assert!(print.budgets.temp_storage_bytes >= total as u64);
    assert!(print.budgets.peak_working_bytes >= total);
    assert!(print.document.warnings.is_empty());
    let page_text = print.document.page_text(1).unwrap();
    assert!(page_text.text().contains("圆桥"));
    let err = compile_document_recipe_print_from_snapshots(
        &document,
        &assets,
        &snapshot,
        &theme,
        &recipe,
        AssetLimits {
            max_resource_bytes: total - 1,
            ..print_limits
        },
    )
    .err()
    .expect("one shared resource budget must not be exceeded");
    assert!(err.contains("--max-resource-bytes"), "{err}");

    let reloaded = FontSnapshot::from_directory(&temp.0, FontCoverageLimits::default()).unwrap();
    let fresh = reloaded.stage().unwrap();
    assert_eq!(fs::read(fresh.dir().join("a-body.otf")).unwrap(), other);
    assert_eq!(
        fresh
            .check_coverage("InkFacet Chapter", &[])
            .unwrap_err()
            .kind(),
        FontCheckErrorKind::UnknownFamily
    );
    drop(fresh);
    let err = compile_document_recipe_print_from_snapshots(
        &document,
        &assets,
        &reloaded,
        &theme,
        &recipe,
        AssetLimits::default(),
    )
    .err()
    .expect("explicit reload observes replacement");
    assert!(err.contains("unknown font family"), "{err}");
}

#[test]
fn chapter_recipe_checks_painted_body_not_hidden_inline_math_alt() {
    let chapter_with = |body: &str| {
        let paragraph = ChapterParagraph::new(
            "p1",
            SourceSpan::new(3, 9).unwrap(),
            vec![
                Inline::Text {
                    text: body.to_owned(),
                    span: SourceSpan::new(3, 6).unwrap(),
                },
                Inline::Math {
                    source: "x".to_owned(),
                    expr: FormulaExpr::Identifier("x".to_owned()),
                    alt: "龘".to_owned(),
                    span: SourceSpan::new(6, 9).unwrap(),
                },
            ],
        )
        .unwrap();
        let section = ChapterSection::new(
            "s1",
            1,
            None,
            "圆",
            SourceSpan::new(0, 9).unwrap(),
            vec![paragraph.into()],
        )
        .unwrap();
        ChapterDocument::new(SourceSpan::new(0, 9).unwrap(), vec![section]).unwrap()
    };
    let chapter = chapter_with("圆");
    let visible = collect_visible_nodes(&chapter);
    let legacy = check_font_coverage(
        &font_dir(),
        "InkFacet Chapter",
        &visible,
        FontCoverageLimits::default(),
    )
    .unwrap();
    assert_eq!(legacy.missing_chars, 1);
    assert_eq!(legacy.missing[0].character, '龘');

    let snapshot =
        FontSnapshot::from_directory(&font_dir(), FontCoverageLimits::default()).unwrap();
    let recipe = resolve_builtin(BuiltinVersion::ReadingV1).unwrap();
    let theme = Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Chapter".to_string(),
        ..Theme::default()
    };
    let snapshots = HashMap::new();
    let print = compile_chapter_recipe_print_from_snapshots(
        &chapter,
        &snapshots,
        &snapshot,
        &theme,
        &recipe,
        AssetLimits::default(),
    )
    .unwrap_or_else(|err| {
        panic!("hidden math alternative must not trigger body cmap failure: {err}")
    });
    assert!(print.document.warnings.is_empty());
    let text = print.document.page_text(1).unwrap();
    assert!(text.text().contains('圆'));
    // Native math can map an italic variable to mathematical italic small x.
    assert!(
        text.text().contains(['x', '𝑥']),
        "missing rendered x in {:?}",
        text.text()
    );
    assert!(!text.text().contains('龘'));
    assert!(
        print
            .edition
            .layout
            .nodes
            .iter()
            .any(|node| node.text.contains('龘'))
    );

    let actual_missing = chapter_with("龘");
    let err = compile_chapter_recipe_print_from_snapshots(
        &actual_missing,
        &snapshots,
        &snapshot,
        &theme,
        &recipe,
        AssetLimits::default(),
    )
    .err()
    .expect("a painted character missing from the body font must still fail");
    assert!(err.contains("U+9F98") && err.contains("p1"), "{err}");
}
