use inkfacet_content::{
    Bookmark, EditionError, EditionKind, LayoutProfile, LocateError, NodeKind, Theme, emit_html,
    emit_typst, parse, resolve,
};
use inkfacet_import_typst::{ImportLimits, Options, compile};
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::Request;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const REPEATED: &str = "同一句话在版面里出现两次，身份却由作者显式指定。";

const SOURCE: &str = r#"## 第一节 缘起 {#sec-intro}

同一句话在版面里出现两次，身份却由作者显式指定。[第二节的推导](#sec-proof)给出了图与公式。 {#p-open}

:::note {#note-terms}
注释只出现一次，并回指[第一节的起点](#sec-intro)。
:::

![弦与弦心距示意图](images/mark.png) {#fig-chord}

## 第二节 推导 {#sec-proof}

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="a squared plus b squared equals c squared"}

同一句话在版面里出现两次，身份却由作者显式指定。[第一节](#sec-intro)解释了为什么两处同文各有编号。 {#p-close}
"#;

// Every character in this sample is covered by the reviewed InkFacet Chapter
// subset, so the offline print test checks actual Chinese glyph drawing.
const PRINT_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

弦长与弓高都变成原来的三倍。[第二节的式子](#sec-proof)给出了图与半径。 {#p-open}

:::note {#note-terms}
可以量出弦长，再算半径。[第一节](#sec-intro)
:::

![弦长与半径](images/mark.png) {#fig-chord}

## 第二节 式子 {#sec-proof}

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="半径等于弦长。"}

弦长与弓高都变成原来的三倍。[第一节](#sec-intro)可以复核两处。 {#p-close}
"#;

const HOSTILE_SOURCE: &str = r#"## 标题 </h1><script>alert("x")</script> #set text(size: 999pt) {#sec-safe}

正文 </p><img src=x onerror=alert(1)> #let x = 1 "引号" \ 与[<b>标签</b>](#sec-safe)。 {#p-safe}

:::note {#note-safe}
注释 <script> 与 "引号" 和 \ 反斜杠。 [链接](#sec-safe)
:::

![<img src=x onerror=alert(2)> & 图](images/mark.png) {#fig-safe}

$$ a^2 + b^2 = c^2 $$ {#eq-safe alt="<b>可读</b> & 说明"}

结尾 </main>。 {#p-end}
"#;

fn print_theme() -> Theme {
    Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Chapter".to_string(),
        ..Theme::default()
    }
}

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-content-editions-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("images")).unwrap();
        fs::write(
            dir.join("images/mark.png"),
            include_bytes!("../../../examples/mark.png"),
        )
        .unwrap();
        Self(dir)
    }

    fn write(&self, source: &str) -> PathBuf {
        let path = self.0.join("book.typ");
        fs::write(&path, source).unwrap();
        path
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

fn compile_and_draw(label: &str, source: &str) -> (usize, usize) {
    let project = Project::new();
    let path = project.write(source);
    let document = compile(
        &path,
        &Options {
            font_dir: Some(chapter_font_dir()),
            ..Default::default()
        },
    )
    .unwrap_or_else(|error| panic!("{label}: {error}"));
    assert!(
        document.warnings.is_empty(),
        "{label}: {:?}",
        document.warnings
    );
    let imported = document
        .import(1, ImportLimits::default())
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    let page = PreparedPage::new(&imported.scene).unwrap();
    let raster = page.render(Request::default()).unwrap();
    assert_eq!(raster.size(), (420, 595), "{label}");
    let ink = raster
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| **pixel != [255, 255, 255, 255])
        .count();
    (document.pages(), ink)
}

#[test]
fn emits_both_editions_with_stable_ids_and_target_specific_roles() {
    let document = parse(SOURCE).expect("sample parses");
    let theme = Theme::default();
    let print = LayoutProfile::print_one_column();
    let web = LayoutProfile::web(720);

    let print_one = emit_typst(&document, &theme, &print).expect("print edition");
    assert_eq!(print_one.layout.edition, EditionKind::PrintTypst);
    assert_eq!(print_one.layout.profile, print);
    assert_eq!(print_one.layout.nodes.len(), 7);
    assert_eq!(print_one.layout.nodes[0].kind, NodeKind::Section);
    assert_eq!(
        print_one.layout.node("p-close").expect("layout node").kind,
        NodeKind::Paragraph
    );
    assert!(print_one.source.contains("columns: 1"));
    assert!(print_one.source.contains("#footnote["));
    assert!(print_one.source.contains("#link(<sec-proof>)"));
    assert!(print_one.source.contains("image(\"images/mark.png\""));
    assert!(print_one.source.contains("alt: \"弦与弦心距示意图\""));
    assert!(
        print_one
            .source
            .contains("caption: text(\"弦与弦心距示意图\"")
    );
    assert!(print_one.source.contains("\"a^2 + b^2 = c^2\""));
    assert!(
        print_one
            .source
            .contains("\"a squared plus b squared equals c squared\"")
    );
    for id in [
        "sec-intro",
        "p-open",
        "note-terms",
        "fig-chord",
        "sec-proof",
        "eq-pythagoras",
        "p-close",
    ] {
        assert!(
            print_one.source.contains(&format!("<{id}>")),
            "missing print anchor {id}"
        );
        assert!(
            print_one.layout.node(id).is_some(),
            "missing layout node {id}"
        );
    }

    let print_two = emit_typst(&document, &theme, &LayoutProfile::print_two_columns())
        .expect("two-column print edition");
    assert!(print_two.source.contains("columns: 2"));
    assert!(!print_two.source.contains("columns: 1"));
    assert_eq!(print_two.layout.profile, LayoutProfile::print_two_columns());

    let html = emit_html(&document, &theme, &web).expect("semantic HTML edition");
    assert_eq!(html.layout.edition, EditionKind::SemanticHtml);
    assert_eq!(html.layout.profile, web);
    assert_eq!(html.layout.nodes, print_one.layout.nodes);
    assert!(
        html.source
            .starts_with("<!doctype html>\n<html lang=\"zh-CN\">")
    );
    assert!(html.source.contains("font-size: 12pt"));
    assert!(html.source.contains("max-width: 720px"));
    assert!(
        html.source
            .contains("<a href=\"#sec-proof\">第二节的推导</a>")
    );
    assert!(html.source.contains(
        "<details id=\"note-terms\" class=\"note\" data-content-id=\"note-terms\"><summary>注释</summary><p>"
    ));
    assert!(html.source.contains(
        "<figure id=\"fig-chord\" data-content-id=\"fig-chord\"><img src=\"images/mark.png\" alt=\"弦与弦心距示意图\">"
    ));
    assert!(html.source.contains(
        "<figure id=\"eq-pythagoras\" class=\"formula\" data-content-id=\"eq-pythagoras\"><code class=\"formula-source\">a^2 + b^2 = c^2</code><span class=\"formula-alt\">a squared plus b squared equals c squared</span></figure>"
    ));
    assert!(html.source.contains(
        "<p id=\"p-close\" data-content-id=\"p-close\">同一句话在版面里出现两次，身份却由作者显式指定。"
    ));
    assert!(html.source.contains(
        "<section id=\"sec-intro\" data-content-id=\"sec-intro\" aria-labelledby=\"sec-intro-title\">"
    ));
}

#[test]
fn web_theme_scaling_to_150_percent_changes_typography_but_not_ids() {
    let document = parse(SOURCE).expect("sample parses");
    let web = LayoutProfile::web(720);
    let base_theme = Theme::default();
    let base = emit_html(&document, &base_theme, &web).expect("100% HTML");

    let scaled_theme = base_theme.scaled(1.5).expect("150% theme");
    assert_eq!(scaled_theme.body_size_pt, 18.0);
    assert_eq!(scaled_theme.heading_size_pt, 30.0);
    assert_eq!(scaled_theme.note_size_pt, 15.0);
    let large = emit_html(&document, &scaled_theme, &web).expect("150% HTML");

    assert!(large.source.contains("font-size: 18pt"));
    assert!(large.source.contains("font-size: 30pt"));
    assert!(large.source.contains("font-size: 15pt"));
    assert_ne!(base.source, large.source);
    assert_eq!(base.layout.nodes, large.layout.nodes);
    assert_eq!(large.layout.theme.body_size_pt, 18.0);
    assert_eq!(large.layout.profile, web);
}

#[test]
fn print_editions_compile_and_draw_offline_in_one_and_two_columns() {
    let document = parse(PRINT_SOURCE).expect("print sample parses");
    let theme = print_theme();

    let one = emit_typst(&document, &theme, &LayoutProfile::print_one_column())
        .expect("one-column source");
    let two = emit_typst(&document, &theme, &LayoutProfile::print_two_columns())
        .expect("two-column source");

    let (pages_one, ink_one) = compile_and_draw("one column", &one.source);
    let (pages_two, ink_two) = compile_and_draw("two columns", &two.source);
    assert!(pages_one >= 1);
    assert!(pages_two >= 1);
    assert!(
        ink_one > 500,
        "one-column draw produced too little ink: {ink_one}"
    );
    assert!(
        ink_two > 500,
        "two-column draw produced too little ink: {ink_two}"
    );
}

#[test]
fn bookmark_recovers_the_second_duplicate_through_reflow_and_cross_edition() {
    let document = parse(SOURCE).expect("sample parses");
    let bookmark = Bookmark::from_document(&document, "p-close", REPEATED).expect("bookmark");
    assert_eq!(bookmark.node_id.as_str(), "p-close");
    assert_eq!(bookmark.quote, REPEATED);
    assert_eq!(bookmark.range.start, 0);
    assert_eq!(bookmark.range.end, REPEATED.len());
    assert_eq!(bookmark.range.len(), REPEATED.len());
    assert!(!bookmark.range.is_empty());
    assert!(bookmark.suffix.starts_with("第一节"));

    let print_one = emit_typst(
        &document,
        &Theme::default(),
        &LayoutProfile::print_one_column(),
    )
    .expect("print one column");
    let first = resolve(&bookmark, &print_one.layout).expect("resolve original print");
    assert_eq!(first.node_id.as_str(), "p-close");
    assert_eq!(first.anchor, "p-close");
    assert_eq!(first.edition, EditionKind::PrintTypst);
    assert_eq!(first.text_slice(&print_one.layout), Some(REPEATED));

    let print_two = emit_typst(
        &document,
        &Theme::default(),
        &LayoutProfile::print_two_columns(),
    )
    .expect("print two columns");
    let reflowed = bookmark
        .resolve(&print_two.layout)
        .expect("resolve after column change");
    assert_eq!(reflowed.node_id.as_str(), "p-close");
    assert_eq!(reflowed.anchor, "p-close");
    assert_eq!(reflowed.text_slice(&print_two.layout), Some(REPEATED));
    assert_eq!(print_two.layout.profile, LayoutProfile::print_two_columns());

    let large_theme = Theme::default().scaled(1.5).expect("150% theme");
    let web =
        emit_html(&document, &large_theme, &LayoutProfile::web(720)).expect("scaled Web edition");
    let web_found = resolve(&bookmark, &web.layout).expect("resolve in 150% Web");
    assert_eq!(web_found.node_id.as_str(), "p-close");
    assert_eq!(web_found.anchor, "p-close");
    assert_eq!(web_found.edition, EditionKind::SemanticHtml);
    assert_eq!(web_found.text_slice(&web.layout), Some(REPEATED));
    assert_eq!(web.layout.theme.body_size_pt, 18.0);

    let header = "## 第一节 缘起 {#sec-intro}\n\n";
    let inserted_source = SOURCE.replacen(
        header,
        &format!("{header}开头插入的新段落，用来改变后续元素的位置。 {{#p-inserted}}\n\n"),
        1,
    );
    let inserted = parse(&inserted_source).expect("inserted document parses");
    assert_eq!(inserted.sections[0].blocks[0].id().as_str(), "p-inserted");

    let inserted_print = emit_typst(
        &inserted,
        &Theme::default(),
        &LayoutProfile::print_two_columns(),
    )
    .expect("inserted print edition");
    let shifted = resolve(&bookmark, &inserted_print.layout).expect("resolve after insertion");
    assert_eq!(shifted.node_id.as_str(), "p-close");
    assert_eq!(shifted.text_slice(&inserted_print.layout), Some(REPEATED));
    let old_span = print_one.layout.node("p-close").unwrap().source_span;
    let new_span = inserted_print.layout.node("p-close").unwrap().source_span;
    assert_ne!(old_span, new_span);
    assert_eq!(shifted.source_span, new_span);

    let inserted_web =
        emit_html(&inserted, &large_theme, &LayoutProfile::web(720)).expect("inserted Web edition");
    let web_shifted = resolve(&bookmark, &inserted_web.layout).expect("Web after insertion");
    assert_eq!(web_shifted.node_id.as_str(), "p-close");
    assert_eq!(web_shifted.text_slice(&inserted_web.layout), Some(REPEATED));
    let ids: Vec<_> = inserted_web
        .layout
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    let inserted_at = ids.iter().position(|id| *id == "p-inserted").unwrap();
    let close_at = ids.iter().position(|id| *id == "p-close").unwrap();
    assert!(inserted_at < close_at);
}

#[test]
fn deleted_node_uses_context_or_reports_ambiguity_without_distinguishing_context() {
    let document = parse(SOURCE).expect("sample parses");
    let bookmark = Bookmark::from_document(&document, "p-close", REPEATED).expect("bookmark");

    let contextual_source = format!(
        "## 标题 {{#sec-intro}}\n\n{REPEATED}[第一节](#sec-intro)解释了为什么两处同文各有编号。 {{#cand-match}}\n\n{REPEATED}。 {{#cand-other}}\n"
    );
    let contextual = parse(&contextual_source).expect("contextual document parses");
    let web = emit_html(&contextual, &Theme::default(), &LayoutProfile::web(720))
        .expect("contextual Web edition");
    let found = resolve(&bookmark, &web.layout).expect("context should disambiguate");
    assert_eq!(found.node_id.as_str(), "cand-match");

    let ambiguous_source =
        format!("## 标题 {{#sec}}\n\n{REPEATED} {{#dup-a}}\n\n{REPEATED} {{#dup-b}}\n");
    let ambiguous = parse(&ambiguous_source).expect("ambiguous document parses");
    let print = emit_typst(
        &ambiguous,
        &Theme::default(),
        &LayoutProfile::print_two_columns(),
    )
    .expect("ambiguous print edition");
    let error = resolve(&bookmark, &print.layout).expect_err("must be ambiguous");
    let LocateError::Ambiguous { candidates } = error else {
        panic!("expected Ambiguous, got {error}");
    };
    let ids: Vec<_> = candidates.iter().map(|id| id.as_str()).collect();
    assert_eq!(ids, ["dup-a", "dup-b"]);
}

#[test]
fn escaping_separates_author_input_and_config_from_target_syntax() {
    let document = parse(HOSTILE_SOURCE).expect("hostile sample parses");
    let web = emit_html(&document, &Theme::default(), &LayoutProfile::web(720))
        .expect("hostile HTML edition");

    assert!(!web.source.contains("<script>"));
    assert!(!web.source.contains("<img src=x"));
    assert_eq!(web.source.matches("</main>").count(), 1);
    assert!(
        web.source
            .contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;")
    );
    assert!(web.source.contains("&lt;img src=x onerror=alert(1)&gt;"));
    assert!(
        web.source
            .contains("alt=\"&lt;img src=x onerror=alert(2)&gt; &amp; 图\"")
    );
    assert!(
        web.source
            .contains("<span class=\"formula-alt\">&lt;b&gt;可读&lt;/b&gt; &amp; 说明</span>")
    );
    assert!(
        web.source
            .contains("<a href=\"#sec-safe\">&lt;b&gt;标签&lt;/b&gt;</a>")
    );

    let print = emit_typst(
        &document,
        &print_theme(),
        &LayoutProfile::print_one_column(),
    )
    .expect("hostile Typst edition");
    assert!(
        print
            .source
            .contains(r#"标题 </h1><script>alert(\"x\")</script> #set text(size: 999pt)"#)
    );
    assert!(
        print
            .source
            .contains(r#"正文 </p><img src=x onerror=alert(1)> #let x = 1 \"引号\" \\ 与"#)
    );
    assert!(print.source.contains(r#"#text("<b>标签</b>")"#));
    assert!(
        print
            .source
            .contains(r#"alt: "<img src=x onerror=alert(2)> & 图""#)
    );
    assert!(print.source.contains(r#"#text("<b>可读</b> & 说明","#));
    assert!(
        !print
            .source
            .lines()
            .any(|line| line.trim_start().starts_with("#set text(size: 999pt)"))
    );

    let mut hostile_theme = print_theme();
    hostile_theme.body_family = "Bad\" #set text(size: 99pt)".to_string();
    let themed = emit_typst(
        &document,
        &hostile_theme,
        &LayoutProfile::print_one_column(),
    )
    .expect("escaped theme");
    assert!(
        themed
            .source
            .contains(r#"font: "Bad\" #set text(size: 99pt)""#)
    );

    let hostile_css = Theme {
        body_family: "x\"; background: red; }</style><script>".to_string(),
        ..Theme::default()
    };
    let css =
        emit_html(&document, &hostile_css, &LayoutProfile::web(720)).expect("escaped CSS theme");
    assert!(!css.source.contains("</style><script>"));
    assert!(
        css.source
            .contains(r#""x\"; background: red; }\3c /style\3e \3c script\3e ""#)
    );

    let project = Project::new();
    let path = project.write(&print.source);
    let options = Options {
        font_dir: Some(chapter_font_dir()),
        ..Default::default()
    };
    if let Err(error) = compile(&path, &options) {
        panic!("hostile Typst must still compile: {error}");
    }
}

#[test]
fn theme_and_layout_validation_reject_wrong_targets_and_invalid_values() {
    let document = parse(SOURCE).expect("sample parses");
    assert_eq!(
        emit_typst(&document, &Theme::default(), &LayoutProfile::web(720),).unwrap_err(),
        EditionError::WrongLayout { expected: "print" }
    );
    assert_eq!(
        emit_html(
            &document,
            &Theme::default(),
            &LayoutProfile::print_one_column(),
        )
        .unwrap_err(),
        EditionError::WrongLayout { expected: "web" }
    );
    assert!(matches!(
        Theme::default().scaled(0.0),
        Err(EditionError::InvalidConfig {
            field: "font_scale",
            ..
        })
    ));
    assert!(matches!(
        Theme::default().scaled(f32::NAN),
        Err(EditionError::InvalidConfig {
            field: "font_scale",
            ..
        })
    ));
    let invalid_columns = LayoutProfile::Print {
        paper_width_pt: 420.0,
        paper_height_pt: 595.0,
        margin_pt: 36.0,
        columns: 3,
    };
    assert!(matches!(
        emit_typst(&document, &Theme::default(), &invalid_columns),
        Err(EditionError::InvalidConfig {
            field: "columns",
            ..
        })
    ));
    assert!(matches!(
        emit_html(&document, &Theme::default(), &LayoutProfile::web(0)),
        Err(EditionError::InvalidConfig {
            field: "viewport_width_px",
            ..
        })
    ));
    let mut bad_theme = Theme::default();
    bad_theme.body_family.clear();
    assert!(matches!(
        emit_html(&document, &bad_theme, &LayoutProfile::web(720)),
        Err(EditionError::InvalidConfig {
            field: "body_family",
            ..
        })
    ));

    assert!(matches!(
        Bookmark::from_document(&document, "missing", REPEATED),
        Err(LocateError::UnknownNode { .. })
    ));
    assert!(matches!(
        Bookmark::from_document(&document, "p-close", "不存在的句子"),
        Err(LocateError::QuoteNotFound { .. })
    ));
    assert!(matches!(
        Bookmark::from_document(&document, "p-close", ""),
        Err(LocateError::QuoteNotFound { .. })
    ));
}

trait LocatedSlice {
    fn text_slice<'a>(&self, map: &'a inkfacet_content::LayoutMap) -> Option<&'a str>;
}

impl LocatedSlice for inkfacet_content::Located {
    fn text_slice<'a>(&self, map: &'a inkfacet_content::LayoutMap) -> Option<&'a str> {
        let node = map.node(self.node_id.as_str())?;
        node.text.get(self.range.start..self.range.end)
    }
}
