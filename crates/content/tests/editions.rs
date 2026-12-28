use inkfacet_content::{
    BinaryOp, Block, Bookmark, Document, EditionError, EditionKind, EmbeddedPng, FormulaExpr,
    ImagePath, Inline, LayoutMap, LayoutProfile, LocateError, MAX_FORMULA_BYTES, NodeKind,
    PageLocation, TextRange, Theme, emit_html, emit_html_with_pngs, emit_typst, parse, resolve,
};
use inkfacet_import_typst::{ImportLimits, Imported, Options, compile};
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::{Item, Region, Request};
use std::{
    collections::HashMap,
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

const MATH_SOURCE: &str = r#"## 式子 {#sec-math}

$$ a^2 + b^2 = c^2 $$ {#eq-powers alt="半径等于弦长。"}

$$ sqrt(r^2 - d^2) $$ {#eq-root alt="半径等于弦长。"}

$$ frac(a_1 + a_2, 2) $$ {#eq-mean alt="半径等于弦长。"}

$$ sin(x) <= 1 $$ {#eq-sine alt="半径等于弦长。"}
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

#[test]
fn embedded_html_requires_the_map_and_charges_each_escaped_figure() {
    // Standard Base64 of the project's examples/mark.png.
    let payload = concat!(
        "iVBORw0KGgoAAAANSUhEUgAAAAwAAAAMCAYAAABWdVznAAAATElEQVR4nJWRyQ0AIAzDEiZjtI7G",
        "ZvChokI9wO+4Z4PDFAwEMAtT0FPBq8xL4tMYciRWYUUlvoSt9N8Bm68dMim8kieVf7CSFw6FjAU4",
        "tyBNPK5jwgAAAABJRU5ErkJggg=="
    );
    for bad in [
        "https://example.org/x".into(),
        format!("data:image/png;base64,{payload}"),
        payload.replace("JWRy", "\"<> "),
        payload.replace("JWRy", "===="),
    ] {
        assert!(EmbeddedPng::from_base64(bad).is_err());
    }
    let doc = parse("## 图 {#s}\n\n![图 & <一>](a.png) {#a}\n\n![图二](a.png) {#b}\n").unwrap();
    let theme = Theme::default();
    let web = LayoutProfile::web(360);
    let relative = emit_html(&doc, &theme, &web).unwrap();
    assert_eq!(relative.source.matches("src=\"a.png\"").count(), 2);
    let emit =
        |assets: &HashMap<_, _>, limit| emit_html_with_pngs(&doc, &theme, &web, assets, limit);
    let path = ImagePath::new("a.png").unwrap();
    assert_eq!(
        emit(&HashMap::new(), usize::MAX),
        Err(EditionError::MissingPng(path.clone()))
    );
    let assets = HashMap::from([(path, EmbeddedPng::from_base64(payload.into()).unwrap())]);
    let embedded = emit(&assets, usize::MAX).unwrap();
    assert_eq!(embedded.layout, relative.layout);
    assert!(embedded.source.contains("alt=\"图 &amp; &lt;一&gt;\""));
    let url = format!("data:image/png;base64,{payload}");
    assert_eq!(embedded.source, relative.source.replace("a.png", &url));
    let exact = embedded.source.len();
    assert_eq!(emit(&assets, exact).unwrap(), embedded);
    for limit in [0, exact - url.len(), exact - 1] {
        assert_eq!(
            emit(&assets, limit),
            Err(EditionError::HtmlTooLarge { limit })
        );
    }
}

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

fn compile_imported(label: &str, source: &str) -> (usize, Imported) {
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
    (document.pages(), imported)
}

fn compile_and_draw(label: &str, source: &str) -> (usize, usize) {
    let (pages, imported) = compile_imported(label, source);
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
    (pages, ink)
}

const REPEATED_PRINT: &str = "弦长与弓高都变成原来的三倍";
const FILLER_PRINT: &str = "可以量出弦长，再算半径。";

fn paged_print_source(extra_leading: usize, fillers_before_close: usize) -> String {
    let mut source = String::from("## 第一节 弦长 {#sec-intro}\n\n");
    source.push_str(&format!(
        "{REPEATED_PRINT}。[第二节的式子](#sec-proof)给出了图与半径。 {{#p-open}}\n\n"
    ));
    for index in 0..extra_leading {
        source.push_str(&format!(
            "{FILLER_PRINT}{FILLER_PRINT} {{#lead-{index}}}\n\n"
        ));
    }
    source.push_str("## 第二节 式子 {#sec-proof}\n\n");
    source.push_str("$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt=\"半径等于弦长。\"}\n\n");
    for index in 0..fillers_before_close {
        source.push_str(&format!(
            "{FILLER_PRINT}{FILLER_PRINT} {{#fill-{index}}}\n\n"
        ));
    }
    source.push_str(&format!(
        "{REPEATED_PRINT}。[第一节](#sec-intro)可以复核两处。 {{#p-close}}\n"
    ));
    source
}

fn page_locations(compiled: &inkfacet_import_typst::Document) -> Vec<(String, PageLocation)> {
    compiled
        .label_positions()
        .into_iter()
        .map(|position| {
            (
                position.label,
                PageLocation {
                    page: position.page,
                    point_pt: position.point,
                },
            )
        })
        .collect()
}

fn compile_print_document(label: &str, source: &str) -> inkfacet_import_typst::Document {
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
    document
}

fn assert_page_location_has_ink(
    label: &str,
    compiled: &inkfacet_import_typst::Document,
    layout: &LayoutMap,
    bookmark: &Bookmark,
) -> PageLocation {
    let located = bookmark
        .resolve(layout)
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    assert_eq!(located.node_id.as_str(), "p-close", "{label}");
    assert_eq!(located.anchor, "p-close", "{label}");
    assert_eq!(located.text_slice(layout), Some(REPEATED_PRINT), "{label}");
    let location = located
        .page_location
        .unwrap_or_else(|| panic!("{label}: print node lacks a page location"));
    assert_eq!(
        compiled
            .label_position("p-close")
            .map(|(page, point)| PageLocation {
                page,
                point_pt: point,
            }),
        Some(location),
        "{label}"
    );
    assert!(
        location.page >= 1 && location.page <= compiled.pages(),
        "{label}"
    );
    assert!(
        location.point_pt.0 >= 0.0
            && location.point_pt.0 < 420.0
            && location.point_pt.1 >= 0.0
            && location.point_pt.1 < 595.0,
        "{label}: point {:?} outside the page",
        location.point_pt
    );

    let imported = compiled
        .import(location.page, ImportLimits::default())
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    let page = PreparedPage::new(&imported.scene).unwrap();
    let (width, height) = (120u32, 44u32);
    let x = (location.point_pt.0.round() as i64 - i64::from(width) / 2)
        .clamp(0, 420 - i64::from(width)) as u32;
    let y = (location.point_pt.1.round() as i64 - i64::from(height) / 2)
        .clamp(0, 595 - i64::from(height)) as u32;
    let region = Region {
        x,
        y,
        width,
        height,
    };
    let raster = page
        .render(Request {
            scale: 1.0,
            region: Some(region),
            ..Default::default()
        })
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    assert_eq!(raster.size(), (width, height), "{label}");
    let pixels = raster.pixels().as_chunks::<4>().0;
    let ink = pixels
        .iter()
        .filter(|pixel| **pixel != [255, 255, 255, 255])
        .count();
    assert!(
        ink > 0,
        "{label}: viewport {region:?} centered on page {} point {:?} is blank",
        location.page,
        location.point_pt
    );
    let anchor_x = (location.point_pt.0 - x as f32).floor().max(0.0) as u32;
    let anchored_ink = (0..height)
        .flat_map(|row| (anchor_x.min(width)..width).map(move |column| (column, row)))
        .filter(|(column, row)| pixels[(row * width + column) as usize] != [255, 255, 255, 255])
        .count();
    assert!(
        anchored_ink > 0,
        "{label}: no ink immediately after the resolved anchor at {region:?}"
    );
    location
}

fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn font_postscript_name(bytes: &[u8]) -> Option<String> {
    let table_count = usize::from(be_u16(bytes, 4)?);
    for index in 0..table_count {
        let record = 12 + index * 16;
        if bytes.get(record..record + 4)? != b"name" {
            continue;
        }
        let table = be_u32(bytes, record + 8)? as usize;
        let count = usize::from(be_u16(bytes, table + 2)?);
        let strings = table + usize::from(be_u16(bytes, table + 4)?);
        for name_index in 0..count {
            let entry = table + 6 + name_index * 12;
            if be_u16(bytes, entry + 6)? != 6 {
                continue;
            }
            let length = usize::from(be_u16(bytes, entry + 8)?);
            let offset = strings + usize::from(be_u16(bytes, entry + 10)?);
            let data = bytes.get(offset..offset + length)?;
            if !data.len().is_multiple_of(2) {
                continue;
            }
            let units: Vec<u16> = data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            return String::from_utf16(&units).ok();
        }
    }
    None
}

fn compose_affine(parent: [f32; 6], child: [f32; 6]) -> [f32; 6] {
    let [a, b, c, d, e, f] = child;
    let [pa, pb, pc, pd, pe, pf] = parent;
    [
        pa * a + pc * b,
        pb * a + pd * b,
        pa * c + pc * d,
        pb * c + pd * d,
        pa * e + pc * f + pe,
        pb * e + pd * f + pf,
    ]
}

fn map_point(transform: [f32; 6], point: (f32, f32)) -> (f32, f32) {
    let [a, b, c, d, e, f] = transform;
    (a * point.0 + c * point.1 + e, b * point.0 + d * point.1 + f)
}

fn collect_font_baselines(
    items: &[Item],
    transform: [f32; 6],
    target_font: usize,
    baselines: &mut Vec<f32>,
) {
    for item in items {
        match item {
            Item::Group {
                transform: local,
                items,
            } => collect_font_baselines(
                items,
                compose_affine(transform, local.0),
                target_font,
                baselines,
            ),
            Item::Clip(_, items) => {
                collect_font_baselines(items, transform, target_font, baselines);
            }
            Item::Glyphs { font, glyphs, .. } if *font == target_font => {
                baselines.extend(
                    glyphs
                        .iter()
                        .map(|glyph| map_point(transform, glyph.baseline).1),
                );
            }
            _ => {}
        }
    }
}

fn font_baselines(imported: &Imported, font: usize) -> Vec<f32> {
    let mut baselines = Vec::new();
    collect_font_baselines(
        &imported.scene.items,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        font,
        &mut baselines,
    );
    baselines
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
    assert!(
        print_one
            .layout
            .nodes
            .iter()
            .all(|node| node.page_location.is_none()),
        "unattached print nodes must not invent physical page coordinates"
    );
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
    assert!(
        print_one.source.contains(
            "#show math.equation: set text(font: \"New Computer Modern Math\", size: 12pt)"
        )
    );
    assert!(print_one.source.contains("$ a^2 + b^2 = c^2 $"));
    assert!(!print_one.source.contains("#text(\"a^2 + b^2 = c^2\""));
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
        html.layout
            .nodes
            .iter()
            .all(|node| node.page_location.is_none())
    );
    assert!(
        html.source
            .starts_with("<!doctype html>\n<html lang=\"zh-CN\">")
    );
    assert!(html.source.contains("font-size: 12pt"));
    assert!(html.source.contains("max-width: 720px"));
    assert!(
        html.source
            .contains("<a href=\"#sec-proof\" tabindex=\"0\">第二节的推导</a>")
    );
    assert!(html.source.contains(
        "<details id=\"note-terms\" class=\"note\" data-content-id=\"note-terms\"><summary>注释</summary><p>"
    ));
    assert!(html.source.contains(
        "<figure id=\"fig-chord\" data-content-id=\"fig-chord\"><img src=\"images/mark.png\" alt=\"弦与弦心距示意图\">"
    ));
    assert!(html.source.contains(
        "<figure id=\"eq-pythagoras\" class=\"formula\" tabindex=\"0\" data-content-id=\"eq-pythagoras\"><math display=\"block\" aria-label=\"a squared plus b squared equals c squared\"><mrow><mrow><msup><mi>a</mi><mn>2</mn></msup><mo>+</mo><msup><mi>b</mi><mn>2</mn></msup></mrow><mo>=</mo><msup><mi>c</mi><mn>2</mn></msup></mrow></math><span class=\"formula-alt\">a squared plus b squared equals c squared</span></figure>"
    ));
    assert!(html.source.contains(
        "<p id=\"p-close\" data-content-id=\"p-close\">同一句话在版面里出现两次，身份却由作者显式指定。"
    ));
    assert!(html.source.contains(
        "<section id=\"sec-intro\" data-content-id=\"sec-intro\" aria-labelledby=\"_if_heading_sec-intro\">"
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
fn formulas_lower_to_native_typst_math_and_structured_escaping_mathml() {
    let source = r#"## 数学 {#sec-math}

$$ sqrt(r^2 - d^2) $$ {#eq-root alt="根号 & <说明>"}

$$ frac(a_1 + a_2, 2) $$ {#eq-mean alt="平均值"}

$$ x^2_i $$ {#eq-script alt="脚本"}

$$ sin(x) <= 1 $$ {#eq-function alt="正弦"}

$$ -x + (a - b) / {c + d} $$ {#eq-groups alt="分组"}
"#;
    let document = parse(source).expect("formula source parses");
    let print = emit_typst(
        &document,
        &Theme::default(),
        &LayoutProfile::print_one_column(),
    )
    .expect("native math print edition");
    assert!(
        print.source.contains(
            "#show math.equation: set text(font: \"New Computer Modern Math\", size: 12pt)"
        )
    );
    for expected in [
        "$ sqrt(r^2 - d^2) $",
        "$ frac(a_1 + a_2, 2) $",
        "$ x_i^2 $",
        "$ sin(x) <= 1 $",
        "$ -x + frac((a - b), c + d) $",
    ] {
        assert!(
            print.source.contains(expected),
            "missing native Typst math {expected:?} in:\n{}",
            print.source
        );
    }
    assert!(!print.source.contains("$ x^2_i $"));
    assert!(!print.source.contains("#text(\"sqrt(r^2 - d^2)\""));
    assert!(print.source.contains("#text(\"根号 & <说明>\","));

    let html = emit_html(&document, &Theme::default(), &LayoutProfile::web(720))
        .expect("MathML HTML edition");
    assert!(!html.source.contains("<code class=\"formula-source\""));
    assert!(!html.source.contains("x^2_i"));
    assert!(html.source.contains(
        "<figure id=\"eq-root\" class=\"formula\" tabindex=\"0\" data-content-id=\"eq-root\"><math display=\"block\" aria-label=\"根号 &amp; &lt;说明&gt;\"><mrow><msqrt><mrow><msup><mi>r</mi><mn>2</mn></msup><mo>-</mo><msup><mi>d</mi><mn>2</mn></msup></mrow></msqrt></mrow></math><span class=\"formula-alt\">根号 &amp; &lt;说明&gt;</span></figure>"
    ));
    assert!(html.source.contains(
        "<mfrac><mrow><msub><mi>a</mi><mn>1</mn></msub><mo>+</mo><msub><mi>a</mi><mn>2</mn></msub></mrow><mn>2</mn></mfrac>"
    ));
    assert!(
        html.source
            .contains("<msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup>")
    );
    assert!(html.source.contains(
        "<mrow><mi>sin</mi><mo>(</mo><mi>x</mi><mo>)</mo></mrow><mo>&lt;=</mo><mn>1</mn>"
    ));
    assert!(html.source.contains("<mo>&lt;=</mo>"));
    assert!(!html.source.contains("<mo><=</mo>"));
    assert!(html.source.contains(
        "<mfrac><mrow><mo>(</mo><mi>a</mi><mo>-</mo><mi>b</mi><mo>)</mo></mrow><mrow><mi>c</mi><mo>+</mo><mi>d</mi></mrow></mfrac>"
    ));
}

const GROUPS: &[(&str, &str, &str)] = &[
    (
        "a / {b + c}",
        "frac(a, b + c)",
        "<mfrac><mi>a</mi><mrow><mi>b</mi><mo>+</mo><mi>c</mi></mrow></mfrac>",
    ),
    (
        "a - {b - c}",
        "a - (b - c)",
        "<mi>a</mi><mo>-</mo><mrow><mo>(</mo><mi>b</mi><mo>-</mo><mi>c</mi><mo>)</mo></mrow>",
    ),
    (
        "{a + b} * c",
        "(a + b) * c",
        "<mrow><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><mo>)</mo></mrow><mo>*</mo><mi>c</mi>",
    ),
    (
        "-{a + b}",
        "-(a + b)",
        "<mo>-</mo><mrow><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><mo>)</mo></mrow>",
    ),
    (
        "{a + b}^2",
        "(a + b)^2",
        "<msup><mrow><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><mo>)</mo></mrow><mn>2</mn></msup>",
    ),
    (
        "a / {b / c}",
        "frac(a, frac(b, c))",
        "<mfrac><mi>a</mi><mfrac><mi>b</mi><mi>c</mi></mfrac></mfrac>",
    ),
];

fn math_sample(expression: &str) -> Document {
    parse(&format!(
        "## 式子 {{#intro}}\n\n$$ {expression} $$ {{#eq alt=\"半径\"}}"
    ))
    .unwrap()
}

#[test]
fn both_editions_preserve_visible_grouping() {
    for &(input, typst, mathml) in GROUPS {
        let doc = math_sample(input);
        let print = emit_typst(&doc, &print_theme(), &LayoutProfile::print_one_column()).unwrap();
        let web = emit_html(&doc, &print_theme(), &LayoutProfile::web(360)).unwrap();
        assert!(print.source.contains(&format!("$ {typst} $")), "{input}");
        assert!(
            web.source
                .contains(&format!("<mrow>{mathml}</mrow></math>")),
            "{input}"
        );
    }
}

#[test]
fn structural_slots_and_explicit_parentheses_are_preserved() {
    for (input, typst, pairs) in [
        ("a - b - c", "a - b - c", 0),
        ("a / b / c", "frac(frac(a, b), c)", 0),
        ("a + {b - c}", "a + (b - c)", 1),
        ("{a = b} < c", "(a = b) < c", 1),
        ("a < {b = c}", "a < (b = c)", 1),
        ("{-a}^2", "(-a)^2", 1),
        ("{a^2}^3", "(a^2)^3", 1),
        ("sqrt({a + b})", "sqrt(a + b)", 0),
        ("x_{i+1}^{(a+b)}", "x_(i + 1)^((a + b))", 1),
        ("(x) / (y)", "frac((x), (y))", 2),
        ("mass2 + alpha", "\"mass2\" + \"alpha\"", 0),
    ] {
        let doc = math_sample(input);
        let print = emit_typst(&doc, &print_theme(), &LayoutProfile::print_one_column()).unwrap();
        assert!(print.source.contains(&format!("$ {typst} $")), "{input}");
        compile_imported(input, &print.source);
        let web = emit_html(&doc, &print_theme(), &LayoutProfile::web(360)).unwrap();
        assert_eq!(web.source.matches("<mo>(</mo>").count(), pairs, "{input}");
        assert_eq!(web.source.matches("<mo>)</mo>").count(), pairs, "{input}");
    }
}

#[test]
fn grouped_print_objects_and_ink_at_two_scales() {
    for input in GROUPS.iter().map(|case| case.0).chain(["sqrt({a + b}^2)"]) {
        let print = emit_typst(
            &math_sample(input),
            &print_theme(),
            &LayoutProfile::print_one_column(),
        )
        .unwrap();
        let (pages, imported) = compile_imported(input, &print.source);
        assert_eq!(pages, 1);
        let baselines = math_baselines(&imported);
        let shapes = imported.counts.shapes;
        // Each sample isolates one equation in the embedded math face.
        match input {
            "a / {b + c}" => {
                assert_eq!(shapes, 1);
                assert!(
                    matches!(&baselines[..], [a, b, plus, c] if a < b && b == plus && plus == c)
                );
            }
            "a / {b / c}" => {
                assert_eq!(shapes, 2);
                assert!(matches!(&baselines[..], [a, b, c] if a < b && b < c));
            }
            "{a + b}^2" | "sqrt({a + b}^2)" => {
                let radical = input.starts_with("sqrt");
                assert_eq!(shapes, usize::from(radical));
                let base = &baselines[usize::from(radical)..];
                assert_eq!(base.len(), 6); // ( a + b ) and a raised 2
                assert!(base[..5].iter().all(|y| *y == base[0]));
                assert!(base[5] < base[0]);
            }
            _ => {
                // Both delimiters must contribute glyphs on the main line.
                assert_eq!(baselines.len(), if input.starts_with('-') { 6 } else { 7 });
                assert!(baselines.iter().all(|y| *y == baselines[0]));
            }
        }
        let page = PreparedPage::new(&imported.scene).unwrap();
        for scale in [1.25, 2.0] {
            let raster = page
                .render(Request {
                    scale,
                    ..Request::default()
                })
                .unwrap();
            let width = raster.size().0 as usize;
            let pixels = raster.pixels().as_chunks::<4>().0;
            for y in &baselines {
                let row = (y * scale) as usize;
                let start = row - (5.0 * scale) as usize;
                assert!(
                    pixels[start * width..row * width]
                        .iter()
                        .any(|pixel| *pixel != [255; 4]),
                    "{input} at {scale}x, row {row}"
                );
            }
        }
    }
}

const EXTENDED_MATH_SOURCE: &str = r#"## 半径与弓高 {#extended}

图里记下 $points(O, M, B)$，再核对 $0 < e < h$。 {#p-extended}

$$ r = frac((L/2)^2 + h^2, 2 * h) = frac(L^2, 8 * h) + frac(h, 2) $$ {#eq-chain alt="半径连续等式"}

$$ apply(y, x) = sqrt(r^2 - x^2) - sqrt(r^2 - (L/2)^2) $$ {#eq-height alt="高度式"}

$$ E = sqrt(frac(1, n) * sum(i, 1, n, (y_i - apply(y, x_i))^2)) $$ {#eq-rmse alt="误差式"}

$$ points(O, M, B) $$ {#eq-points alt="三个点"}
"#;

#[test]
fn extended_math_structures_emit_native_typst_and_accessible_mathml() {
    let doc = parse(EXTENDED_MATH_SOURCE).unwrap();
    let print = emit_typst(&doc, &print_theme(), &LayoutProfile::print_one_column()).unwrap();
    for expected in [
        "$O M B$",
        "$0 < e < h$",
        "$ r = frac((frac(L, 2))^2 + h^2, 2 * h) = frac(L^2, 8 * h) + frac(h, 2) $",
        "$ y(x) = sqrt(r^2 - x^2) - sqrt(r^2 - (frac(L, 2))^2) $",
        "$ E = sqrt(frac(1, n) * sum_(i=1)^n (y_i - y(x_i))^2) $",
        "$ O M B $",
    ] {
        assert!(
            print.source.contains(expected),
            "missing native Typst math {expected:?} in:\n{}",
            print.source
        );
    }
    for raw in ["apply(", "sum(", "points("] {
        assert!(
            !print.source.contains(raw),
            "raw author syntax leaked: {raw}"
        );
    }
    let (_, imported) = compile_imported("extended math structures", &print.source);
    assert!(
        !math_baselines(&imported).is_empty(),
        "extended math must draw with the embedded math face"
    );

    let web = emit_html(&doc, &print_theme(), &LayoutProfile::web(360)).unwrap();
    for expected in [
        "<math display=\"inline\" aria-label=\"点 O、点 M、点 B\"><mrow><mrow><mi>O</mi><mi>M</mi><mi>B</mi></mrow></mrow></math>",
        "<math display=\"inline\" aria-label=\"0 小于 e 小于 h\"><mrow><mn>0</mn><mo>&lt;</mo><mi>e</mi><mo>&lt;</mo><mi>h</mi></mrow></math>",
        "<mi>r</mi><mo>=</mo><mfrac><mrow><msup><mrow><mo>(</mo><mfrac><mi>L</mi><mn>2</mn></mfrac><mo>)</mo></mrow><mn>2</mn></msup><mo>+</mo><msup><mi>h</mi><mn>2</mn></msup></mrow><mrow><mn>2</mn><mo>*</mo><mi>h</mi></mrow></mfrac><mo>=</mo>",
        "<mrow><mi>y</mi><mo>(</mo><mi>x</mi><mo>)</mo></mrow><mo>=</mo><mrow><msqrt>",
        "<munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover>",
        "<msup><mrow><mo>(</mo><msub><mi>y</mi><mi>i</mi></msub><mo>-</mo><mrow><mi>y</mi><mo>(</mo><msub><mi>x</mi><mi>i</mi></msub><mo>)</mo></mrow><mo>)</mo></mrow><mn>2</mn></msup>",
        "aria-label=\"半径连续等式\"",
    ] {
        assert!(
            web.source.contains(expected),
            "missing structured Web math {expected:?} in:\n{}",
            web.source
        );
    }
    for raw in ["apply(", "sum(", "points(", "frac("] {
        assert!(
            !web.source.contains(raw),
            "raw restricted math leaked: {raw}"
        );
    }
}

#[test]
fn heading_ids_do_not_collide_with_author_anchors() {
    let doc = parse("## A {#intro}\n\n[B](#intro-title) {#p}\n\n## B {#intro-title}\n\n[A](#intro) {#intro-title-title}").unwrap();
    let html = emit_html(&doc, &Theme::default(), &LayoutProfile::web(360))
        .unwrap()
        .source;
    let ids: Vec<_> = html
        .split(" id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert_eq!(ids.len(), 6);
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        ids.len(),
        "{ids:?}"
    );
    for id in ["intro", "intro-title"] {
        assert!(html.contains(&format!(
            "<section id=\"{id}\" data-content-id=\"{id}\" aria-labelledby=\"_if_heading_{id}\">"
        )));
        assert!(html.contains(&format!("<h2 id=\"_if_heading_{id}\">")));
        assert!(html.contains(&format!("href=\"#{id}\"")));
    }
}

fn reject_both(doc: &Document) {
    let print = emit_typst(doc, &Theme::default(), &LayoutProfile::print_one_column());
    let web = emit_html(doc, &Theme::default(), &LayoutProfile::web(360));
    let Err(EditionError::InvalidDocument(error)) = print else {
        panic!("expected print document rejection");
    };
    assert_eq!(web.unwrap_err(), EditionError::InvalidDocument(error));
}

fn formula_mut(doc: &mut Document) -> &mut inkfacet_content::Formula {
    let Block::Formula(formula) = &mut doc.sections[0].blocks[0] else {
        unreachable!()
    };
    formula
}

#[test]
fn public_formula_cannot_bypass_validation() {
    let mut doc = math_sample("x");
    let id = |name: &str| FormulaExpr::Identifier(name.into());
    let one = || FormulaExpr::Number("1".into());
    for expr in [
        FormulaExpr::Number("1 $ #pagebreak() $".into()),
        FormulaExpr::Number("1.".into()),
        FormulaExpr::Number(".5".into()),
        FormulaExpr::Number("1.2.3".into()),
        FormulaExpr::Number("-1".into()),
        FormulaExpr::Identifier("x #let".into()),
        FormulaExpr::Identifier("2x".into()),
        FormulaExpr::Identifier("x_y".into()),
        FormulaExpr::Identifier("".into()),
        FormulaExpr::Sqrt(Box::new(FormulaExpr::Identifier("a</mi>".into()))),
        FormulaExpr::Script {
            base: Box::new(FormulaExpr::Number("1".into())),
            sub: None,
            sup: None,
        },
        FormulaExpr::RelationChain {
            terms: vec![id("x")],
            relations: vec![BinaryOp::Equal],
        },
        FormulaExpr::RelationChain {
            terms: vec![id("x"), id("x")],
            relations: vec![BinaryOp::Add],
        },
        FormulaExpr::RelationChain {
            terms: vec![id("x"), id("x"), id("x")],
            relations: vec![BinaryOp::Equal, BinaryOp::Less],
        },
        FormulaExpr::Apply {
            function: "".into(),
            argument: Box::new(id("x")),
        },
        FormulaExpr::Apply {
            function: "sin".into(),
            argument: Box::new(id("x")),
        },
        FormulaExpr::Apply {
            function: "y".into(),
            argument: Box::new(id("x #let")),
        },
        FormulaExpr::Sum {
            index: "1".into(),
            lower: Box::new(one()),
            upper: Box::new(id("n")),
            body: Box::new(id("i")),
        },
        FormulaExpr::Sum {
            index: "ii".into(),
            lower: Box::new(one()),
            upper: Box::new(id("n")),
            body: Box::new(id("ii")),
        },
        FormulaExpr::Sum {
            index: "i".into(),
            lower: Box::new(one()),
            upper: Box::new(id("n")),
            body: Box::new(id("x")),
        },
        FormulaExpr::Sum {
            index: "i".into(),
            lower: Box::new(id("i")),
            upper: Box::new(id("n")),
            body: Box::new(id("i")),
        },
        FormulaExpr::Sum {
            index: "i".into(),
            lower: Box::new(one()),
            upper: Box::new(id("i")),
            body: Box::new(id("i")),
        },
        FormulaExpr::Sum {
            index: "i".into(),
            lower: Box::new(one()),
            upper: Box::new(id("n")),
            body: Box::new(id("i #let")),
        },
        FormulaExpr::Points(vec![]),
        FormulaExpr::Points(vec!["O".into()]),
        FormulaExpr::Points(vec!["o".into(), "M".into()]),
        FormulaExpr::Points(vec!["O".into(), "MB".into()]),
    ] {
        formula_mut(&mut doc).expr = expr;
        reject_both(&doc);
    }
}

#[test]
fn both_emitters_recheck_public_tree_budgets_even_with_short_source() {
    let mut tree = FormulaExpr::Identifier("x".into());
    for _ in 0..9 {
        tree = FormulaExpr::Fraction {
            numerator: Box::new(tree.clone()),
            denominator: Box::new(tree),
        };
    }
    let deep = (0..32).fold(FormulaExpr::Number("1".into()), |expr, _| {
        FormulaExpr::Sqrt(Box::new(expr))
    });
    for expr in [
        deep,
        FormulaExpr::Sqrt(Box::new(tree)),
        FormulaExpr::Identifier("x".repeat(MAX_FORMULA_BYTES)),
    ] {
        let mut doc = math_sample("x");
        formula_mut(&mut doc).expr = expr.clone();
        emit_typst(&doc, &print_theme(), &LayoutProfile::print_one_column()).unwrap();
        emit_html(&doc, &Theme::default(), &LayoutProfile::web(360)).unwrap();
        formula_mut(&mut doc).expr = match expr {
            FormulaExpr::Identifier(mut name) => {
                name.push('y');
                FormulaExpr::Identifier(name)
            }
            expr => FormulaExpr::Sqrt(Box::new(expr)),
        };
        reject_both(&doc);
    }
    let mut doc = math_sample("x");
    formula_mut(&mut doc).source = "1".repeat(MAX_FORMULA_BYTES + 1);
    reject_both(&doc);
}

#[test]
fn public_document_must_retain_unique_ids_and_section_targets() {
    let mut doc = parse("## A {#intro}\n\n[A](#intro) {#p}").unwrap();
    let mut duplicate = doc.clone();
    duplicate.sections.push(doc.sections[0].clone());
    reject_both(&duplicate);
    duplicate.sections.pop();
    duplicate.sections[0]
        .blocks
        .push(doc.sections[0].blocks[0].clone());
    reject_both(&duplicate);
    duplicate.sections[0].blocks.pop();
    duplicate.sections[0].id = doc.sections[0].blocks[0].id().clone();
    reject_both(&duplicate);
    doc.sections[0].id = "changed".parse().unwrap();
    reject_both(&doc);
    let mut note = parse("## A {#intro}\n\n:::note {#n}\n[A](#intro)\n:::").unwrap();
    let Block::Note(n) = &mut note.sections[0].blocks[0] else {
        unreachable!()
    };
    let inkfacet_content::Inline::Reference { target, .. } = &mut n.content[0] else {
        unreachable!()
    };
    *target = n.id.clone();
    reject_both(&note);
}

fn math_baselines(imported: &Imported) -> Vec<f32> {
    let math_font = imported
        .scene
        .fonts
        .iter()
        .position(|font| font_postscript_name(&font.bytes).as_deref() == Some("NewCMMath-Regular"))
        .expect("New Computer Modern Math font must be embedded in the page scene");
    font_baselines(imported, math_font)
}

#[test]
fn generated_math_uses_embedded_new_computer_modern_math_and_visible_rules() {
    let document = parse(MATH_SOURCE).expect("math sample parses");
    let source = emit_typst(
        &document,
        &print_theme(),
        &LayoutProfile::print_one_column(),
    )
    .expect("print source");
    let (pages, imported) = compile_imported("math font", &source.source);
    assert_eq!(pages, 1);
    let baselines = math_baselines(&imported);
    assert!(
        baselines.len() >= 20,
        "expected radicals, fractions and powers to draw math glyphs on page 1 of {pages}, got {} at {baselines:?}",
        baselines.len()
    );
    assert!(
        imported.counts.shapes > 0,
        "expected fraction bars or radical rules in the scene"
    );

    let page = PreparedPage::new(&imported.scene).unwrap();
    let raster = page.render(Request::default()).unwrap();
    assert_eq!(raster.size(), (420, 595));
    let pixels = raster.pixels().as_chunks::<4>().0;
    let ink = pixels
        .iter()
        .filter(|pixel| **pixel != [255, 255, 255, 255])
        .count();
    assert!(ink > 700, "math page produced too little ink: {ink}");

    let min_y = baselines.iter().copied().fold(f32::INFINITY, f32::min);
    let max_y = baselines.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let top = ((min_y - 12.0).max(0.0) as usize).min(595);
    let bottom = ((max_y + 8.0).ceil() as usize).min(595);
    assert!(top < bottom, "math baselines must lie on the page");
    let mut math_ink = 0;
    for y in top..bottom {
        for x in 0..420 {
            if pixels[y * 420 + x] != [255, 255, 255, 255] {
                math_ink += 1;
            }
        }
    }
    assert!(
        math_ink > 100,
        "math rows {top}..{bottom} produced too few drawn pixels: {math_ink}"
    );
}

#[test]
fn print_bookmarks_resolve_to_physical_pages_and_points_across_reflows() {
    let source = paged_print_source(0, 38);
    let document = parse(&source).expect("paged print sample parses");
    let bookmark = Bookmark::from_document(&document, "p-close", REPEATED_PRINT)
        .expect("bookmark the second duplicate sentence");
    let theme = print_theme();

    let one = emit_typst(&document, &theme, &LayoutProfile::print_one_column())
        .expect("paged one-column source");
    let one_document = compile_print_document("paged one column", &one.source);
    assert!(
        one_document.pages() > 1,
        "sample must span multiple physical pages, got {}",
        one_document.pages()
    );
    let one_layout = one
        .layout
        .with_page_locations(page_locations(&one_document));
    let one_location =
        assert_page_location_has_ink("one column", &one_document, &one_layout, &bookmark);
    assert_eq!(one_location.page, 2);
    assert!((one_location.point_pt.0 - 36.0).abs() < 0.01);
    assert!((one_location.point_pt.1 - 430.212).abs() < 0.01);
    assert_eq!(
        one_layout.node("p-close").unwrap().page_location,
        Some(one_location)
    );

    let two = emit_typst(&document, &theme, &LayoutProfile::print_two_columns())
        .expect("paged two-column source");
    let two_document = compile_print_document("paged two columns", &two.source);
    let mut two_layout = two.layout;
    two_layout.attach_page_locations(page_locations(&two_document));
    let two_location =
        assert_page_location_has_ink("two columns", &two_document, &two_layout, &bookmark);
    assert_eq!(two_location.page, 2);
    assert!((two_location.point_pt.0 - 216.96).abs() < 0.01);
    assert!((two_location.point_pt.1 - 36.0).abs() < 0.01);
    assert_ne!(two_location.point_pt, one_location.point_pt);

    let inserted_source = paged_print_source(24, 38);
    let inserted = parse(&inserted_source).expect("inserted sample parses");
    let inserted_edition = emit_typst(&inserted, &theme, &LayoutProfile::print_one_column())
        .expect("inserted one-column source");
    let inserted_document = compile_print_document("inserted one column", &inserted_edition.source);
    assert!(
        inserted_document.pages() > one_document.pages(),
        "prepended content must add physical pages"
    );
    let inserted_layout = inserted_edition
        .layout
        .with_page_locations(page_locations(&inserted_document));
    let inserted_location = assert_page_location_has_ink(
        "inserted one column",
        &inserted_document,
        &inserted_layout,
        &bookmark,
    );
    assert_eq!(inserted_location.page, 3);
    assert!((inserted_location.point_pt.0 - 36.0).abs() < 0.01);
    assert!((inserted_location.point_pt.1 - 409.464).abs() < 0.01);
    assert_eq!(
        inserted_layout.node("p-close").unwrap().page_location,
        Some(inserted_location)
    );
    assert!(
        inserted_location.page > one_location.page,
        "prepended content must move p-close to a later physical page"
    );
}

#[test]
fn context_disambiguated_resolution_keeps_the_new_nodes_page_location() {
    let document = parse(SOURCE).expect("sample parses");
    let bookmark = Bookmark::from_document(&document, "p-close", REPEATED).expect("bookmark");
    let contextual_source = format!(
        "## 标题 {{#sec-intro}}\n\n{REPEATED}[第一节](#sec-intro)解释了为什么两处同文各有编号。 {{#cand-match}}\n\n{REPEATED}。 {{#cand-other}}\n"
    );
    let contextual = parse(&contextual_source).expect("contextual document parses");
    let edition = emit_typst(
        &contextual,
        &print_theme(),
        &LayoutProfile::print_one_column(),
    )
    .expect("contextual print edition");
    let compiled = compile_print_document("contextual print", &edition.source);
    let layout = edition
        .layout
        .with_page_locations(page_locations(&compiled));
    let found = bookmark
        .resolve(&layout)
        .expect("context should disambiguate to the matching candidate");
    assert_eq!(found.node_id.as_str(), "cand-match");
    let location = found.page_location.expect("contextual node location");
    assert_eq!(
        compiled.label_position("cand-match"),
        Some((location.page, location.point_pt))
    );
    assert_eq!(
        layout.node("cand-match").unwrap().page_location,
        Some(location)
    );
    assert!(layout.node("cand-other").unwrap().page_location.is_some());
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
            .contains("aria-label=\"&lt;b&gt;可读&lt;/b&gt; &amp; 说明\"")
    );
    assert!(
        web.source
            .contains("<span class=\"formula-alt\">&lt;b&gt;可读&lt;/b&gt; &amp; 说明</span>")
    );
    assert!(!web.source.contains("<b>可读</b>"));
    assert!(
        web.source
            .contains("<a href=\"#sec-safe\" tabindex=\"0\">&lt;b&gt;标签&lt;/b&gt;</a>")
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

const INLINE_SOURCE: &str = r#"## 弦长 {#sec-chord}

把弦长记成 $L$，把弓高记成 $h$。[第二节](#sec-proof)中的 $x_i$ 与 $r-h$ 决定 $x_i^2$ 与 $sqrt(r^2 - d^2)$。 {#p-inline}

:::note {#note-inline}
注释写 $L$ 和 $a < b$，并提醒 $  x_i  $。 [第一节](#sec-chord)
:::

## 第二节 {#sec-proof}

结尾 $h$ 重复。 {#p-end}
"#;

// Every character is covered by the reviewed InkFacet Chapter subset used by
// the offline print test, while all inline expressions exercise variables,
// subtraction, scripts, wrapping and a footnote.
const INLINE_PRINT_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

弦长与弓高都变成原来的三倍。把弦长记成 $L$，把弓高记成 $h$。弓高 $h$ 与 $x_i$ 都变成原来的三倍。[第二节的式子](#sec-proof)，可以量出弦长，再算半径，复核两处。 {#p-open}

:::note {#note-terms}
可以量出弦长，再算半径。当 $x_i$ 与 $r-h$ 同时出现，$x_i^2$ 和 $x_i$ 都变成原来的三倍。 [第一节](#sec-intro)
:::

## 第二节 式子 {#sec-proof}

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="半径等于弦长。"}

弦长与弓高都变成原来的三倍。把弦长记成 $L$，把弓高记成 $h$。弓高 $h$ 与 $x_i$ 都变成原来的三倍。[第一节](#sec-intro)。 {#p-close}
"#;

#[test]
fn inline_math_emits_native_typst_inline_math_and_accessible_inline_mathml() {
    let document = parse(INLINE_SOURCE).expect("inline source parses");
    let theme = Theme::default();
    let print = emit_typst(&document, &theme, &LayoutProfile::print_one_column())
        .expect("inline print edition");
    for expected in [
        "$L$",
        "$h$",
        "$x_i$",
        "$r - h$",
        "$x_i^2$",
        "$sqrt(r^2 - d^2)$",
        "$a < b$",
    ] {
        assert!(
            print.source.contains(expected),
            "missing inline Typst math {expected:?} in:\n{}",
            print.source
        );
    }
    for forbidden in ["$ L $", "$ x_i $", "#text(\"L\")", "#text(\"r-h\")"] {
        assert!(
            !print.source.contains(forbidden),
            "unexpected block or text fallback {forbidden:?} in:\n{}",
            print.source
        );
    }
    let footnote = print
        .source
        .lines()
        .find(|line| line.starts_with("#footnote["))
        .expect("note emits a Typst footnote");
    assert!(footnote.contains("$L$"));
    assert!(footnote.contains("$a < b$"));
    assert!(footnote.contains("$x_i$"));
    assert!(!footnote.contains("$  x_i  $"));

    let html = emit_html(&document, &theme, &LayoutProfile::web(720))
        .expect("inline semantic HTML edition");
    for expected in [
        "<math display=\"inline\" aria-label=\"L\"><mrow><mi>L</mi></mrow></math>",
        "<math display=\"inline\" aria-label=\"h\"><mrow><mi>h</mi></mrow></math>",
        "<math display=\"inline\" aria-label=\"x_i\"><mrow><msub><mi>x</mi><mi>i</mi></msub></mrow></math>",
        "<math display=\"inline\" aria-label=\"r 减 h\"><mrow><mi>r</mi><mo>-</mo><mi>h</mi></mrow></math>",
        "<math display=\"inline\" aria-label=\"x_i^2\"><mrow><msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup></mrow></math>",
        "<math display=\"inline\" aria-label=\"根号下 r 的 2 次方 减 d 的 2 次方\"><mrow><msqrt><mrow><msup><mi>r</mi><mn>2</mn></msup><mo>-</mo><msup><mi>d</mi><mn>2</mn></msup></mrow></msqrt></mrow></math>",
        "<math display=\"inline\" aria-label=\"a 小于 b\"><mrow><mi>a</mi><mo>&lt;</mo><mi>b</mi></mrow></math>",
        "math[display=\"inline\"] { font-family: \"New Computer Modern Math\", math; font-size: 1em;",
    ] {
        assert!(
            html.source.contains(expected),
            "missing inline HTML/accessibility output {expected:?}"
        );
    }
    assert!(!html.source.contains("display=\"block\""));
    for raw in ["$L$", "$x_i$", "$  x_i  $", "$sqrt(r^2 - d^2)$"] {
        assert!(
            !html.source.contains(raw),
            "raw author math {raw:?} leaked into HTML"
        );
    }

    let paragraph_text = print
        .layout
        .node("p-inline")
        .expect("paragraph node")
        .text
        .clone();
    assert_eq!(
        paragraph_text,
        "把弦长记成 L，把弓高记成 h。第二节中的 x_i 与 r 减 h 决定 x_i^2 与 根号下 r 的 2 次方 减 d 的 2 次方。"
    );
    assert_eq!(
        print.layout.node("note-inline").expect("note node").text,
        "注释写 L 和 a 小于 b，并提醒 x_i。 第一节"
    );
    assert_eq!(
        print.layout.node("p-end").expect("tail node").text,
        "结尾 h 重复。"
    );
    assert_eq!(html.layout.nodes, print.layout.nodes);
}

#[test]
fn web_inline_math_scales_to_150_percent_without_changing_ids_or_accessible_names() {
    let document = parse(INLINE_SOURCE).expect("inline source parses");
    let base_theme = Theme::default();
    let web = LayoutProfile::web(720);
    let base = emit_html(&document, &base_theme, &web).expect("100% inline HTML");
    let scaled = emit_html(
        &document,
        &base_theme.scaled(1.5).expect("150% theme"),
        &web,
    )
    .expect("150% inline HTML");

    assert!(base.source.contains("font-size: 12pt"));
    assert!(scaled.source.contains("font-size: 18pt"));
    assert!(scaled.source.contains("font-size: 30pt"));
    assert!(scaled.source.contains("font-size: 15pt"));
    assert!(scaled
        .source
        .contains("math[display=\"inline\"] { font-family: \"New Computer Modern Math\", math; font-size: 1em;"));
    assert_eq!(
        base.source.matches("<math display=\"inline\"").count(),
        scaled.source.matches("<math display=\"inline\"").count()
    );
    assert_eq!(
        scaled.source.matches("aria-label=\"r 减 h\"").count(),
        base.source.matches("aria-label=\"r 减 h\"").count()
    );
    assert_eq!(base.layout.nodes, scaled.layout.nodes);
}

fn inline_math_baselines(imported: &Imported) -> (Vec<f32>, Vec<f32>) {
    let math_font = imported
        .scene
        .fonts
        .iter()
        .position(|font| font_postscript_name(&font.bytes).as_deref() == Some("NewCMMath-Regular"))
        .expect("New Computer Modern Math font must be embedded in the page scene");
    let math = font_baselines(imported, math_font);
    let mut body = Vec::new();
    for font in 0..imported.scene.fonts.len() {
        if font != math_font {
            body.extend(font_baselines(imported, font));
        }
    }
    (body, math)
}

#[test]
fn inline_math_compiles_offline_in_one_and_two_columns_and_draws_at_two_scales() {
    let document = parse(INLINE_PRINT_SOURCE).expect("print inline source parses");
    let theme = print_theme();
    let one = emit_typst(&document, &theme, &LayoutProfile::print_one_column())
        .expect("single-column inline source");
    let two = emit_typst(&document, &theme, &LayoutProfile::print_two_columns())
        .expect("two-column inline source");
    for source in [&one.source, &two.source] {
        assert!(source.contains("$L$"));
        assert!(source.contains("$h$"));
        assert!(source.contains("$x_i$"));
        assert!(source.contains("$r - h$"));
        assert!(source.contains("$x_i^2$"));
        assert!(source.contains("#footnote["));
        assert!(!source.contains("$ L $"));
    }

    for (label, generated) in [
        ("single inline", &one.source),
        ("double inline", &two.source),
    ] {
        let (pages, imported) = compile_imported(label, generated);
        assert!(pages >= 1, "{label}: expected at least one page");
        let (body, math) = inline_math_baselines(&imported);
        assert!(!body.is_empty(), "{label}: body glyphs missing");
        assert!(!math.is_empty(), "{label}: inline math glyphs missing");

        let aligned = math
            .iter()
            .filter(|math_y| body.iter().any(|body_y| (*math_y - *body_y).abs() < 0.25))
            .count();
        assert!(
            aligned >= 4,
            "{label}: expected inline variables to share body baselines, got {aligned} shared of {} math baselines",
            math.len()
        );
        let min_math = math.iter().copied().fold(f32::INFINITY, f32::min);
        let max_math = math.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_math - min_math > 1.0,
            "{label}: subscripts and superscripts did not leave the main baseline ({min_math}..{max_math})"
        );

        let mut body_lines: Vec<i32> = body.iter().map(|y| (y * 10.0).round() as i32).collect();
        body_lines.sort_unstable();
        body_lines.dedup();
        assert!(
            body_lines.len() >= 2,
            "{label}: expected wrapped or paginated body lines, got {body_lines:?}"
        );

        let page = PreparedPage::new(&imported.scene).unwrap();
        for (scale, expected_size) in [(1.25f32, (525u32, 744u32)), (2.0, (840, 1190))] {
            let raster = page
                .render(Request {
                    scale,
                    ..Request::default()
                })
                .unwrap();
            assert_eq!(raster.size(), expected_size, "{label} at {scale}x");
            let width = raster.size().0 as usize;
            let pixels = raster.pixels().as_chunks::<4>().0;
            let ink = pixels
                .iter()
                .filter(|pixel| **pixel != [255, 255, 255, 255])
                .count();
            assert!(
                ink > 2000,
                "{label} at {scale}x produced too little ink: {ink}"
            );
            for baseline in math
                .iter()
                .filter(|y| body.iter().any(|body_y| (*y - *body_y).abs() < 0.25))
            {
                let row = (baseline * scale) as usize;
                let start = row.saturating_sub((5.0 * scale) as usize);
                assert!(
                    pixels[start * width..row * width]
                        .iter()
                        .any(|pixel| *pixel != [255; 4]),
                    "{label} at {scale}x: no math ink near aligned baseline {baseline}"
                );
            }
        }
    }
}

const INLINE_BOOKMARK_SOURCE: &str = r#"## 第一节 弦长 {#sec-intro}

把弦长记成 $L$，把弓高记成 $h$。弓高 $h$ 与 $x_i$ 见[第二节](#sec-proof)。 {#p-open}

:::note {#note-inline}
注释中的 $x_i$ 与 $r-h$。 [第一节](#sec-intro)
:::

## 第二节 式子 {#sec-proof}

把弦长记成 $L$，把弓高记成 $h$。弓高 $h$ 与 $x_i$ 见[第一节](#sec-intro)。 {#p-close}
"#;

#[test]
fn inline_math_logical_text_preserves_bookmarks_across_editions_scales_and_insertion() {
    const QUOTE: &str = "弓高 h 与 x_i";
    const SPANNING_QUOTE: &str = "记成 h。弓高 h 与 x_i 见第一节。";
    let document = parse(INLINE_BOOKMARK_SOURCE).expect("bookmark source parses");
    let theme = Theme::default();
    let print_one = emit_typst(&document, &theme, &LayoutProfile::print_one_column()).unwrap();
    let print_two = emit_typst(&document, &theme, &LayoutProfile::print_two_columns()).unwrap();
    let web = emit_html(&document, &theme, &LayoutProfile::web(720)).unwrap();
    let web_large = emit_html(
        &document,
        &theme.scaled(1.5).unwrap(),
        &LayoutProfile::web(720),
    )
    .unwrap();

    let expected_text = "把弦长记成 L，把弓高记成 h。弓高 h 与 x_i 见第一节。";
    let expected_range = TextRange::new(
        expected_text.find(QUOTE).expect("quote offset"),
        expected_text.find(QUOTE).expect("quote offset") + QUOTE.len(),
    );
    for layout in [
        &print_one.layout,
        &print_two.layout,
        &web.layout,
        &web_large.layout,
    ] {
        let node = layout.node("p-close").expect("p-close node");
        assert_eq!(node.text, expected_text);
        assert_eq!(node.text.matches('h').count(), 2, "repeated h formula");
        assert!(node.text.contains("x_i"));
        assert!(node.text.contains("见第一节"));
    }
    assert_eq!(print_one.layout.nodes, web.layout.nodes);
    assert_eq!(web.layout.nodes, web_large.layout.nodes);

    let bookmark = Bookmark::from_document(&document, "p-close", QUOTE).expect("bookmark");
    assert_eq!(bookmark.range, expected_range);
    assert_eq!(bookmark.prefix, "把弦长记成 L，把弓高记成 h。");
    assert_eq!(bookmark.suffix, " 见第一节。");
    for layout in [
        &print_one.layout,
        &print_two.layout,
        &web.layout,
        &web_large.layout,
    ] {
        let located = bookmark.resolve(layout).expect("bookmark resolves");
        assert_eq!(located.node_id.as_str(), "p-close");
        assert_eq!(located.range, expected_range);
        assert_eq!(located.text_slice(layout), Some(QUOTE));
    }

    let spanning =
        Bookmark::from_document(&document, "p-close", SPANNING_QUOTE).expect("spanning bookmark");
    for layout in [
        &print_one.layout,
        &print_two.layout,
        &web.layout,
        &web_large.layout,
    ] {
        let located = spanning
            .resolve(layout)
            .expect("spanning bookmark resolves");
        assert_eq!(located.node_id.as_str(), "p-close");
        assert_eq!(located.text_slice(layout), Some(SPANNING_QUOTE));
    }

    let inserted_source = INLINE_BOOKMARK_SOURCE.replace(
        "## 第一节 弦长 {#sec-intro}\n\n",
        "## 第一节 弦长 {#sec-intro}\n\n开头新增段落。 {#p-inserted}\n\n",
    );
    let inserted = parse(&inserted_source).expect("inserted source parses");
    let inserted_print =
        emit_typst(&inserted, &theme, &LayoutProfile::print_two_columns()).unwrap();
    let inserted_web = emit_html(
        &inserted,
        &theme.scaled(1.5).unwrap(),
        &LayoutProfile::web(720),
    )
    .unwrap();
    for layout in [&inserted_print.layout, &inserted_web.layout] {
        let located = bookmark
            .resolve(layout)
            .expect("bookmark survives insertion");
        assert_eq!(located.node_id.as_str(), "p-close");
        assert_eq!(located.range, expected_range);
        assert_eq!(located.text_slice(layout), Some(QUOTE));
        let spanning_located = spanning
            .resolve(layout)
            .expect("spanning bookmark survives insertion");
        assert_eq!(spanning_located.node_id.as_str(), "p-close");
        assert_eq!(spanning_located.text_slice(layout), Some(SPANNING_QUOTE));
    }
}

fn reject_inline_mutation(doc: &Document, mutate: impl FnOnce(&mut Inline)) {
    let mut bad = doc.clone();
    mutate(inline_math_mut(&mut bad));
    reject_both(&bad);
}

fn inline_math_mut(doc: &mut Document) -> &mut Inline {
    let Block::Paragraph(paragraph) = &mut doc.sections[0].blocks[0] else {
        unreachable!()
    };
    let Inline::Math { .. } = &mut paragraph.content[1] else {
        unreachable!()
    };
    &mut paragraph.content[1]
}

#[test]
fn public_inline_math_cannot_bypass_validation_and_alt_is_escaped() {
    let doc = parse(INLINE_SOURCE).expect("inline source parses");

    let mut tree = FormulaExpr::Identifier("x".into());
    for _ in 0..10 {
        tree = FormulaExpr::Fraction {
            numerator: Box::new(tree.clone()),
            denominator: Box::new(tree),
        };
    }
    let deep = (0..33).fold(FormulaExpr::Number("1".into()), |expr, _| {
        FormulaExpr::Sqrt(Box::new(expr))
    });
    reject_inline_mutation(&doc, |inline| {
        if let Inline::Math { alt, .. } = inline {
            *alt = "   ".into();
        }
    });
    reject_inline_mutation(&doc, |inline| {
        if let Inline::Math { source, .. } = inline {
            *source = " ".into();
        }
    });
    reject_inline_mutation(&doc, |inline| {
        if let Inline::Math { source, .. } = inline {
            *source = "1".repeat(MAX_FORMULA_BYTES + 1);
        }
    });
    reject_inline_mutation(&doc, |inline| {
        if let Inline::Math { expr, .. } = inline {
            *expr = FormulaExpr::Number("1 $ #pagebreak() $".into());
        }
    });
    reject_inline_mutation(&doc, |inline| {
        if let Inline::Math { expr, .. } = inline {
            *expr = FormulaExpr::Sqrt(Box::new(tree.clone()));
        }
    });
    reject_inline_mutation(&doc, |inline| {
        if let Inline::Math { expr, .. } = inline {
            *expr = deep.clone();
        }
    });

    let mut hostile = doc.clone();
    if let Inline::Math { alt, .. } = inline_math_mut(&mut hostile) {
        *alt = "\" onmouseover=\"x <script> &".into();
    }
    let html = emit_html(&hostile, &Theme::default(), &LayoutProfile::web(360)).unwrap();
    assert!(
        html.source
            .contains("aria-label=\"&quot; onmouseover=&quot;x &lt;script&gt; &amp;\"")
    );
    assert!(!html.source.contains("onmouseover=\"x <script>"));
}

#[test]
fn web_html_guards_formula_overflow_without_clipping_or_shrinking_type() {
    let document = parse(SOURCE).expect("sample parses");
    let base_theme = Theme::default();
    for (factor, body, heading, note) in [
        (1.0, "12pt", "20pt", "10pt"),
        (1.5, "18pt", "30pt", "15pt"),
        (2.0, "24pt", "40pt", "20pt"),
    ] {
        let theme = base_theme.scaled(factor).expect("valid theme scale");
        let html = emit_html(&document, &theme, &LayoutProfile::web(720)).expect("Web HTML");
        assert!(html.source.contains(
            ".formula { box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain;"
        ));
        assert!(html.source.contains(
            ".formula math { display: block; width: max-content; min-width: 100%; max-width: none;"
        ));
        assert!(
            html.source
                .contains("figure img { max-width: 100%; height: auto; }")
        );
        assert!(
            html.source.contains(
                "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
            )
        );
        assert!(html.source.contains(&format!("font-size: {body};")));
        assert!(html.source.contains(&format!("font-size: {heading};")));
        assert!(html.source.contains(&format!("font-size: {note};")));
        for forbidden in [
            "overflow: hidden",
            "overflow-x: hidden",
            "overflow: clip",
            "text-overflow:",
            "transform: scale",
            "zoom:",
        ] {
            assert!(
                !html.source.contains(forbidden),
                "unexpected clipping or shrinking CSS {forbidden:?}"
            );
        }
    }

    let narrow = emit_html(&document, &base_theme, &LayoutProfile::web(320)).expect("narrow HTML");
    assert!(narrow.source.contains("max-width: 320px"));
}

#[test]
fn logical_text_offsets_handle_chinese_supplementary_combining_and_repeated_sentences() {
    let source = "## 第一节 字符 {#sec-unicode}\n\n\
         中文字符\u{1F600}e\u{301}先求半弦长，再求弦长。 {#p-open}\n\n\
         先求半弦长，再求弦长。前插后的重复句仍在这里，补充平面\u{1F600}和组合e\u{301}都保留。 {#p-close}\n";
    let document = parse(source).expect("unicode source parses");
    let expected = "中文字符\u{1F600}e\u{301}先求半弦长，再求弦长。";
    let expected_close =
        "先求半弦长，再求弦长。前插后的重复句仍在这里，补充平面\u{1F600}和组合e\u{301}都保留。";
    let logical = document.logical_text("p-open").expect("logical text");
    assert_eq!(logical.text, expected);
    assert_eq!(expected.chars().count(), 18);
    assert_eq!(expected.encode_utf16().count(), 19);
    assert_eq!(expected.len(), 52);
    let quote = "先求半弦长，再求弦长。";
    let start = expected.find(quote).expect("quote present");
    let end = start + quote.len();
    assert_eq!(start, 19);
    assert_eq!(expected[..start].chars().count(), 7);
    assert_eq!(expected[..start].encode_utf16().count(), 8);
    assert_eq!(&expected[start..end], quote);

    let open_bookmark = Bookmark::from_document(&document, "p-open", quote).expect("open bookmark");
    assert_eq!(open_bookmark.range, TextRange::new(start, end));
    assert_eq!(&logical.text[start..end], quote);

    let bookmark = Bookmark::from_document(&document, "p-close", quote).expect("bookmark");
    assert_eq!(bookmark.node_id.as_str(), "p-close");
    assert_eq!(bookmark.range, TextRange::new(0, quote.len()));
    assert!(bookmark.prefix.is_empty());
    assert!(bookmark.suffix.starts_with("前插后的重复句"));

    let base_theme = Theme::default();
    let inserted_source = source.replace(
        "## 第一节 字符 {#sec-unicode}\n\n",
        "## 第一节 字符 {#sec-unicode}\n\n开头新增段落。 {#p-inserted}\n\n",
    );
    let inserted = parse(&inserted_source).expect("inserted unicode source parses");
    for factor in [1.0, 1.5, 2.0] {
        let theme = base_theme.scaled(factor).expect("theme scale");
        let web = emit_html(&document, &theme, &LayoutProfile::web(720)).expect("unicode Web");
        assert_eq!(web.layout.node("p-open").expect("p-open").text, expected);
        assert_eq!(
            web.layout.node("p-close").expect("p-close").text,
            expected_close
        );
        let inserted_web =
            emit_html(&inserted, &theme, &LayoutProfile::web(720)).expect("inserted unicode Web");
        let located = bookmark
            .resolve(&inserted_web.layout)
            .expect("bookmark after insertion");
        assert_eq!(located.node_id.as_str(), "p-close");
        assert_eq!(located.range, TextRange::new(0, quote.len()));
        assert_eq!(located.text_slice(&inserted_web.layout), Some(quote));
        let open_located = open_bookmark
            .resolve(&inserted_web.layout)
            .expect("open bookmark after insertion");
        assert_eq!(open_located.node_id.as_str(), "p-open");
        assert_eq!(open_located.range, TextRange::new(start, end));
        assert_eq!(open_located.text_slice(&inserted_web.layout), Some(quote));
    }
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

#[test]
fn mixed_html_stays_attribute_safe_and_rejects_media_path_disagreement() {
    use inkfacet_content::{EmbeddedImage, emit_html_with_images};
    let payload = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAIBAQEBAQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYFBgYGBwkIBgcJBwYGCAsICQoKCgoKBggLDAsKDAkKCgr/wAALCAAMABgBAREA/8QAFQABAQAAAAAAAAAAAAAAAAAABwj/xAAYEAEAAwEAAAAAAAAAAAAAAAAACEWEw//aAAgBAQAAPwCUxnIqn0chmpgZyKp9HIZv/9k="; // Original grayscale cjpeg split-field fixture.
    assert!(EmbeddedImage::jpeg_from_base64(format!("{payload}\"")).is_err());
    assert!(EmbeddedImage::jpeg_from_base64("iVBORw0KGgoAAAANSUhE".into()).is_err());
    let doc = parse("## Title {#title}\n\n![Plate](img.JpEg) {#plate}\n").unwrap();
    let image = || EmbeddedImage::jpeg_from_base64(payload.into()).unwrap();
    let mut map = HashMap::new();
    map.insert(ImagePath::new("img.JpEg").unwrap(), image());
    let emit = |d: &Document, m: &HashMap<_, _>, n| {
        emit_html_with_images(d, &Theme::default(), &LayoutProfile::web(400), m, n)
    };
    let html = emit(&doc, &map, usize::MAX).unwrap().source;
    assert!(html.contains(&format!("data:image/jpeg;base64,{payload}")));
    assert!(emit(&doc, &map, html.len() - 1).is_err());
    let wrong = parse("## Title {#title}\n\n![Plate](img.png) {#plate}\n").unwrap();
    map.insert(ImagePath::new("img.png").unwrap(), image());
    assert!(matches!(
        emit(&wrong, &map, usize::MAX),
        Err(EditionError::InvalidResource { .. })
    ));
}
