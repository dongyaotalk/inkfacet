use inkfacet_edition_input::{
    FontCheckErrorKind, FontCoverageLimits, InputFormat, VisibleNode, check_font_coverage,
    collect_visible_nodes, parse_chapter,
};
use std::{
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
