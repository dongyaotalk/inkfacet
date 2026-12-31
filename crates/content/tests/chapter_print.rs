use inkfacet_content::{
    BuiltinVersion, ChapterBlock, ChapterDocument, ChapterImageGeometry, ChapterImagePart,
    ChapterImageTable, ChapterParagraph, ChapterSection, ContentId, EditionError, EditionKind,
    ImagePath, Inline, LayoutProfile, LayoutRecipe, RecipeField, RecipeId, ResolvedRecipe,
    SourceSpan, StyleRole, Theme, TypstEdition, emit_chapter_recipe_typst, emit_chapter_typst,
    resolve_recipe_with_defaults,
};
use inkfacet_import_typst::{Document, ImportLimits, Options, PageText, compile as compile_typst};
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::{Item, Region, Request};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const PAGE_WIDTH: f32 = 420.0;
const PAGE_HEIGHT: f32 = 595.0;
const MARGIN: f32 = 36.0;
const GUTTER: f32 = 13.92;
const ONE_COL_WIDTH: f32 = 348.0;
const TWO_COL_WIDTH: f32 = 167.04;

const IMAGE_A: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/a.png");
const IMAGE_B1: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/b1.jpg");
const IMAGE_B2: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/b2.jpg");
const IMAGE_C: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/c.png");
const IMAGE_TALL: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 50, 0, 0, 1, 144, 8, 2,
    0, 0, 0, 99, 254, 164, 183, 0, 0, 1, 8, 73, 68, 65, 84, 120, 218, 237, 206, 49, 13, 0, 0, 8, 3,
    176, 201, 65, 19, 58, 17, 136, 141, 29, 77, 42, 160, 185, 157, 66, 209, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210, 210,
    234, 240, 101, 231, 160, 67, 50, 167, 34, 131, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn number(value: f32) -> String {
    let mut text = format!("{value:.4}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

fn print_theme() -> Theme {
    Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Chapter".to_string(),
        ..Theme::default()
    }
}

fn profile(two: bool) -> LayoutProfile {
    if two {
        LayoutProfile::print_two_columns()
    } else {
        LayoutProfile::print_one_column()
    }
}

fn path(value: &str) -> ImagePath {
    ImagePath::new(value).unwrap()
}

fn id_for_key(chapter: &ChapterDocument, key: &str) -> ContentId {
    chapter
        .walk()
        .find(|node| node.key() == key)
        .unwrap()
        .id()
        .clone()
}

struct ChapterBuilder {
    cursor: usize,
    sections: Vec<ChapterSection>,
}

impl ChapterBuilder {
    fn new() -> Self {
        Self {
            cursor: 1,
            sections: Vec::new(),
        }
    }

    fn alloc(&mut self, bytes: usize) -> SourceSpan {
        let start = self.cursor;
        self.cursor += bytes.max(1);
        SourceSpan::new(start, self.cursor).unwrap()
    }

    fn paragraph(&mut self, key: &str, text: &str) -> ChapterBlock {
        let span = self.alloc(text.len());
        ChapterParagraph::new(
            key,
            span,
            vec![Inline::Text {
                text: text.to_string(),
                span,
            }],
        )
        .unwrap()
        .into()
    }

    fn table(&mut self, key: &str, caption: &str, parts: &[(&str, &str)]) -> ChapterBlock {
        let start = self.cursor;
        let caption_span = self.alloc(caption.len());
        let parts = parts
            .iter()
            .map(|(part_path, part_key)| {
                let span = self.alloc(part_key.len());
                ChapterImagePart::new(path(part_path), span)
            })
            .collect();
        let span = SourceSpan::new(start, self.cursor).unwrap();
        ChapterImageTable::new(key, span, caption, caption_span, parts)
            .unwrap()
            .into()
    }

    fn section(
        &mut self,
        key: &str,
        level: u8,
        parent: Option<usize>,
        title: &str,
        build: impl FnOnce(&mut Self) -> Vec<ChapterBlock>,
    ) {
        let start = self.cursor;
        // Reserve the title bytes inside the section span before its blocks.
        let _ = self.alloc(title.len());
        let blocks = build(self);
        let end = self.cursor;
        let span = SourceSpan::new(start, end).unwrap();
        self.sections
            .push(ChapterSection::new(key, level, parent, title, span, blocks).unwrap());
    }

    fn finish(self) -> ChapterDocument {
        ChapterDocument::new(SourceSpan::new(0, self.cursor).unwrap(), self.sections).unwrap()
    }
}

fn fixture_geometry() -> HashMap<ImagePath, ChapterImageGeometry> {
    HashMap::from([
        (
            path("tables/a.png"),
            ChapterImageGeometry {
                width_px: 96,
                height_px: 64,
            },
        ),
        (
            path("tables/b1.jpg"),
            ChapterImageGeometry {
                width_px: 128,
                height_px: 80,
            },
        ),
        (
            path("tables/b2.jpg"),
            ChapterImageGeometry {
                width_px: 128,
                height_px: 96,
            },
        ),
        (
            path("tables/c.png"),
            ChapterImageGeometry {
                width_px: 80,
                height_px: 64,
            },
        ),
    ])
}

const LONG_CJK: &str =
    "雨停以后，桥洞里露出一圈浅色的石边。站在河岸看过去，左右两头已经埋在泥里，只剩当中一段弧。";
const MIXED: &str = "读数InkFacet读数，用钢尺读出弦长，把它记成L，在细线上找到中点，从中点向拱顶作垂线。读数InkFacet读数在读数与Latin字母之间留出间隔。雨停以后，桥洞里露出一圈浅色的石边，站在河岸看过去，左右两头已经埋在泥里，只剩当中一段弧。";
const PUNCTUATION: &str = "读数，读数、读数。读数？读数，读数、读数。读数？读数，读数、读数。读数？读数，读数、读数。读数？";
const REPEATED_SENTENCE: &str = "我们先在纸上画出端点和基准线，再保留各自的数值。";

fn fixture_chapter(filler_before_table_two: usize) -> ChapterDocument {
    let mut b = ChapterBuilder::new();
    b.section("s1", 1, None, "1 留下可以复查的记号", |b| {
        vec![
            b.paragraph("p1", LONG_CJK),
            b.paragraph("p2", MIXED),
            b.paragraph("p9", PUNCTUATION),
            b.table("t1", "表 1 弦长与弓高", &[("tables/a.png", "a")]),
        ]
    });
    b.section(
        "s2",
        2,
        Some(0),
        "2 把看不见的圆心放回图中",
        |b| {
            let mut blocks = vec![
                b.paragraph("p3", LONG_CJK),
                b.paragraph("p4", REPEATED_SENTENCE),
            ];
            for index in 0..filler_before_table_two {
                blocks.push(b.paragraph(
                    &format!("f{index:02}"),
                    &format!("第{}次，{}", index + 1, LONG_CJK),
                ));
            }
            blocks.push(b.table(
                "t2",
                "表 2 两侧的读数",
                &[("tables/b1.jpg", "b1"), ("tables/b2.jpg", "b2")],
            ));
            blocks
        },
    );
    b.section("s3", 3, Some(1), "2.1 在木板上交叉检验", |b| {
        vec![
            b.paragraph("p5", LONG_CJK),
            b.paragraph("p6", MIXED),
            b.table("t3", "表 3 最后一道练习", &[("tables/c.png", "c")]),
        ]
    });
    b.section("s4", 2, Some(0), "3 把结论交给下一组", |b| {
        vec![
            b.paragraph("p7", REPEATED_SENTENCE),
            b.paragraph("p8", LONG_CJK),
        ]
    });
    b.finish()
}

fn emit(chapter: &ChapterDocument, two: bool) -> TypstEdition {
    emit_chapter_typst(chapter, &print_theme(), &profile(two), &fixture_geometry()).unwrap()
}

fn try_compile(source: &str) -> Result<Document, inkfacet_import_typst::Error> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let temp = std::env::temp_dir().join(format!(
        "inkfacet-chapter-print-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let tables = temp.join("tables");
    fs::create_dir_all(&tables).unwrap();
    fs::write(temp.join("main.typ"), source).unwrap();
    fs::write(tables.join("a.png"), IMAGE_A).unwrap();
    fs::write(tables.join("b1.jpg"), IMAGE_B1).unwrap();
    fs::write(tables.join("b2.jpg"), IMAGE_B2).unwrap();
    fs::write(tables.join("c.png"), IMAGE_C).unwrap();
    fs::write(tables.join("tall.png"), IMAGE_TALL).unwrap();
    let result = compile_typst(
        &temp.join("main.typ"),
        &Options {
            font_dir: Some(examples().join("chapter")),
            ..Default::default()
        },
    );
    fs::remove_dir_all(&temp).unwrap();
    result
}

fn compile(source: &str) -> Document {
    let document = try_compile(source).expect("chapter print compiles");
    assert!(
        document.warnings.is_empty(),
        "warnings: {:?}",
        document.warnings
    );
    document
}

fn cluster_bounds(
    cluster: &inkfacet_import_typst::text_index::TextCluster,
) -> Option<(f32, f32, f32, f32)> {
    if let Some(selection) = cluster.selection {
        let bounds = selection.bounds();
        return Some((bounds.min.0, bounds.min.1, bounds.max.0, bounds.max.1));
    }
    cluster
        .ink
        .map(|rect| (rect.min.0, rect.min.1, rect.max.0, rect.max.1))
}

fn page_texts(doc: &Document) -> Vec<PageText> {
    (1..=doc.pages())
        .map(|number| doc.page_text(number).unwrap())
        .collect()
}

fn compose(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn map_point(transform: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (
        transform[0] * x + transform[2] * y + transform[4],
        transform[1] * x + transform[3] * y + transform[5],
    )
}

#[derive(Clone, Debug)]
struct ImageBox {
    page: usize,
    name: &'static str,
    source_size: (u32, u32),
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clipped: bool,
}

fn identify_image(scene: &inkfacet_scene::PageScene, index: usize) -> (&'static str, (u32, u32)) {
    let image = &scene.images[index];
    let name = match (image.width, image.height) {
        (96, 64) => "a",
        (128, 80) => "b1",
        (128, 96) => "b2",
        (80, 64) => "c",
        (50, 400) => "tall",
        other => panic!("unexpected image size {other:?}"),
    };
    (name, (image.width, image.height))
}

fn collect_images_items(
    page: usize,
    items: &[Item],
    transform: [f32; 6],
    clipped: bool,
    scene: &inkfacet_scene::PageScene,
    out: &mut Vec<ImageBox>,
) {
    for item in items {
        match item {
            Item::Group {
                transform: local,
                items,
            } => collect_images_items(
                page,
                items,
                compose(transform, local.0),
                clipped,
                scene,
                out,
            ),
            Item::Clip(_, items) => collect_images_items(page, items, transform, true, scene, out),
            Item::Image {
                image,
                origin,
                size,
            }
            | Item::SmoothImage {
                image,
                origin,
                size,
            } => {
                let corners = [
                    map_point(transform, origin.0, origin.1),
                    map_point(transform, origin.0 + size.0, origin.1),
                    map_point(transform, origin.0, origin.1 + size.1),
                    map_point(transform, origin.0 + size.0, origin.1 + size.1),
                ];
                let min_x = corners.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
                let max_x = corners
                    .iter()
                    .map(|p| p.0)
                    .fold(f32::NEG_INFINITY, f32::max);
                let min_y = corners.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
                let max_y = corners
                    .iter()
                    .map(|p| p.1)
                    .fold(f32::NEG_INFINITY, f32::max);
                let (name, source_size) = identify_image(scene, *image);
                out.push(ImageBox {
                    page,
                    name,
                    source_size,
                    x: min_x,
                    y: min_y,
                    width: max_x - min_x,
                    height: max_y - min_y,
                    clipped,
                });
            }
            _ => {}
        }
    }
}

fn collect_images(doc: &Document) -> Vec<ImageBox> {
    let mut images = Vec::new();
    for page_number in 1..=doc.pages() {
        let imported = doc.import(page_number, ImportLimits::default()).unwrap();
        collect_images_items(
            page_number,
            &imported.scene.items,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            false,
            &imported.scene,
            &mut images,
        );
    }
    images
}

fn rect_union(a: Option<(f32, f32, f32, f32)>, b: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    match a {
        None => b,
        Some((min_x, min_y, max_x, max_y)) => (
            min_x.min(b.0),
            min_y.min(b.1),
            max_x.max(b.2),
            max_y.max(b.3),
        ),
    }
}

fn text_rect(page: &PageText, needle: &str) -> (f32, f32, f32, f32) {
    let text = page.text();
    let start = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing text {needle:?} in {:?}", text));
    let end = start + needle.len();
    let mut out = None;
    for cluster in page.clusters() {
        if cluster.page_bytes.start >= start
            && cluster.page_bytes.end <= end
            && !cluster.page_bytes.is_empty()
        {
            let Some(bounds) = cluster_bounds(cluster) else {
                continue;
            };
            out = Some(rect_union(out, bounds));
        }
    }
    out.expect("text cluster bounds")
}

fn white(pixel: &[u8]) -> bool {
    pixel[0] >= 250 && pixel[1] >= 250 && pixel[2] >= 250
}

fn pixel_at(pixels: &[u8], width: usize, x: usize, y: usize) -> &[u8] {
    &pixels[(y * width + x) * 4..(y * width + x) * 4 + 4]
}

type Rgb = (f32, f32, f32);
type ExpectedColor = (Rgb, Rgb, (f32, f32), (f32, f32));

fn expected_color(name: &str) -> ExpectedColor {
    // name, corner rgb, band rgb, corner normalized position, band normalized position
    match name {
        "a" => (
            (30.0, 142.0, 62.0),
            (26.0, 115.0, 232.0),
            (8.0 / 96.0, 8.0 / 64.0),
            (48.0 / 96.0, 60.0 / 64.0),
        ),
        "b1" => (
            (242.0, 153.0, 0.0),
            (179.0, 38.0, 29.0),
            (8.0 / 128.0, 8.0 / 80.0),
            (64.0 / 128.0, 76.0 / 80.0),
        ),
        "b2" => (
            (122.0, 31.0, 162.0),
            (0.0, 121.0, 106.0),
            (8.0 / 128.0, 8.0 / 96.0),
            (64.0 / 128.0, 92.0 / 96.0),
        ),
        "c" => (
            (197.0, 34.0, 31.0),
            (249.0, 171.0, 0.0),
            (8.0 / 80.0, 8.0 / 64.0),
            (40.0 / 80.0, 60.0 / 64.0),
        ),
        other => panic!("unknown fixture image {other}"),
    }
}

fn assert_pixel_near(pixel: &[u8], expected: (f32, f32, f32), context: &str) {
    let delta = (pixel[0] as f32 - expected.0)
        .abs()
        .max((pixel[1] as f32 - expected.1).abs())
        .max((pixel[2] as f32 - expected.2).abs());
    assert!(
        delta <= 14.0,
        "{context}: pixel {:?} differs from {expected:?} by {delta}",
        &pixel[..3]
    );
}

#[test]
fn source_preserves_numbering_hierarchy_and_table_structure() {
    let chapter = fixture_chapter(6);
    for two in [false, true] {
        let edition = emit(&chapter, two);
        let source = &edition.source;
        assert!(source.contains(&format!("columns: {}", if two { 2 } else { 1 })));
        assert!(source.contains("width: 420pt"));
        assert!(source.contains("height: 595pt"));
        assert!(source.contains("margin: 36pt"));
        assert!(source.contains("#set heading(numbering: none, outlined: false)"));
        assert!(source.contains("#show heading: set block(sticky: true)"));
        assert!(source.contains("first-line-indent: (amount: 2em, all: true)"));
        assert!(source.contains("lang: \"zh\", fallback: false, overhang: false"));
        for size in ["20pt", "16.4pt", "13.6pt"] {
            assert!(source.contains(size), "missing heading size {size}");
        }
        for (title, level) in [
            ("1 留下可以复查的记号", 1),
            ("2 把看不见的圆心放回图中", 2),
            ("2.1 在木板上交叉检验", 3),
            ("3 把结论交给下一组", 2),
        ] {
            let expected = format!("#heading(level: {level})[#text({title:?})]");
            assert_eq!(
                source.matches(&expected).count(),
                1,
                "heading {title} must appear once without renumbering"
            );
            assert_eq!(source.matches(title).count(), 1);
        }
        assert!(!source.contains("表 1 表 1"));
        assert!(!source.contains("1 1 "));
        assert!(!source.contains("1.1 "));
        assert!(source.contains(
            "#show figure.where(kind: \"inkfacet-image-table\"): set figure.caption(position: top)"
        ));
        assert_eq!(source.matches("kind: \"inkfacet-image-table\"").count(), 4);
        assert_eq!(source.matches("caption: text(").count(), 3);
        assert_eq!(source.matches("numbering: none").count(), 4); // heading rule + three figures
        for (caption, parts) in [
            ("表 1 弦长与弓高", 1usize),
            ("表 2 两侧的读数", 2),
            ("表 3 最后一道练习", 1),
        ] {
            assert_eq!(
                source.matches(caption).count(),
                1 + parts,
                "caption {caption}"
            );
        }
        for alt in [
            "表 1 弦长与弓高",
            "表 2 两侧的读数 第 1 片",
            "表 2 两侧的读数 第 2 片",
            "表 3 最后一道练习",
        ] {
            assert!(source.contains(&format!("alt: {alt:?}")), "alt {alt}");
        }
        // Four table parts: one figure for each first part, and one bare block for each continuation.
        assert_eq!(source.matches("#figure(image(").count(), 3);
        assert_eq!(source.matches("breakable: false)[#image(").count(), 1);
        let continuation = source
            .find("breakable: false)[#image(\"tables/b2.jpg\"")
            .expect("second part is a consecutive block");
        let continuation_line = source[continuation..].lines().next().unwrap();
        assert!(!continuation_line.contains("caption:"));
        assert!(!continuation_line.contains("<t2>"));
        let t2 = id_for_key(&chapter, "t2");
        let figure_two = source
            .find(&format!("kind: \"inkfacet-image-table\", numbering: none, outlined: false, placement: none, gap: 4.5pt) <{t2}>"))
            .expect("first part figure label");
        assert!(figure_two < continuation);
        assert!(!source[continuation..].contains(&format!("<{t2}>")));

        let width = if two { TWO_COL_WIDTH } else { ONE_COL_WIDTH };
        let widths = [96.0, 128.0, 128.0, 80.0];
        let heights = [64.0, 80.0, 96.0, 64.0];
        let names = ["a.png", "b1.jpg", "b2.jpg", "c.png"];
        for index in 0..4 {
            let expected_w = width;
            let expected_h = width * heights[index] / widths[index];
            assert!(
                source.contains(&format!(
                    "width: {}pt, height: {}pt",
                    number(expected_w),
                    number(expected_h)
                )),
                "missing scaled geometry for {} width {expected_w} height {expected_h}\n{source}",
                names[index]
            );
        }
        assert_eq!(edition.layout.edition, EditionKind::PrintTypst);
        assert_eq!(edition.layout.profile, profile(two));
        assert_eq!(edition.layout.nodes.len(), chapter.walk().count());
        let ids: BTreeSet<_> = edition
            .layout
            .nodes
            .iter()
            .map(|node| node.id.clone())
            .collect();
        let expected_ids: BTreeSet<_> = chapter.walk().map(|node| node.id().clone()).collect();
        assert_eq!(ids, expected_ids);
        assert!(
            edition
                .layout
                .nodes
                .iter()
                .all(|node| !node.anchor.is_empty())
        );
        assert!(
            edition
                .layout
                .nodes
                .iter()
                .all(|node| node.page_location.is_none())
        );
    }
}

#[test]
fn geometry_is_checked_against_pixel_ratio_and_readable_minimum() {
    let chapter = fixture_chapter(2);
    for two in [false, true] {
        let mut geometry = fixture_geometry();
        geometry.remove(&path("tables/b2.jpg"));
        let error =
            emit_chapter_typst(&chapter, &print_theme(), &profile(two), &geometry).unwrap_err();
        assert_eq!(
            error,
            EditionError::MissingImageGeometry(path("tables/b2.jpg"))
        );

        let mut geometry = fixture_geometry();
        geometry.insert(
            path("tables/b2.jpg"),
            ChapterImageGeometry {
                width_px: 0,
                height_px: 96,
            },
        );
        let error =
            emit_chapter_typst(&chapter, &print_theme(), &profile(two), &geometry).unwrap_err();
        assert!(
            matches!(error, EditionError::InvalidImageGeometry { path: ref p, .. } if *p == path("tables/b2.jpg"))
        );
        assert!(error.to_string().contains("tables/b2.jpg"));

        // A tall first part scales down to the printable height but stays above the minimum width.
        let mut geometry = fixture_geometry();
        geometry.insert(
            path("tables/b1.jpg"),
            ChapterImageGeometry {
                width_px: 100,
                height_px: 900,
            },
        );
        let edition =
            emit_chapter_typst(&chapter, &print_theme(), &profile(two), &geometry).unwrap();
        assert!(edition.source.contains("height: "));
        // Tall but too narrow for the minimum readable width.
        geometry.insert(
            path("tables/b1.jpg"),
            ChapterImageGeometry {
                width_px: 100,
                height_px: 5000,
            },
        );
        let error =
            emit_chapter_typst(&chapter, &print_theme(), &profile(two), &geometry).unwrap_err();
        assert_eq!(
            error,
            EditionError::ChapterPartTooSmall {
                table: id_for_key(&chapter, "t2"),
                part: 1,
                path: path("tables/b1.jpg"),
            }
        );
        let message = error.to_string();
        assert!(
            message.contains(&id_for_key(&chapter, "t2").to_string())
                && message.contains("part 1")
                && message.contains("48pt x 32pt")
        );

        // The second part is too flat after width scaling.
        let mut geometry = fixture_geometry();
        geometry.insert(
            path("tables/b2.jpg"),
            ChapterImageGeometry {
                width_px: 5000,
                height_px: 10,
            },
        );
        let error =
            emit_chapter_typst(&chapter, &print_theme(), &profile(two), &geometry).unwrap_err();
        assert_eq!(
            error,
            EditionError::ChapterPartTooSmall {
                table: id_for_key(&chapter, "t2"),
                part: 2,
                path: path("tables/b2.jpg"),
            }
        );
    }
}

#[test]
fn compiled_chapter_has_cjk_indent_spacing_kinsoku_and_no_overflow() {
    let chapter = fixture_chapter(2);
    for two in [false, true] {
        let edition = emit(&chapter, two);
        let doc = compile(&edition.source);
        assert!(
            doc.pages() >= 2,
            "expected multiple pages for {} columns",
            if two { 2 } else { 1 }
        );
        let page_texts = page_texts(&doc);
        let all_text: String = page_texts.iter().map(|page| page.text()).collect();
        let normalized: String = all_text.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(normalized.contains("读数InkFacet读数"));
        assert!(normalized.contains("雨停以后，桥洞里露出一圈浅色的石边"));
        assert_eq!(normalized.matches(REPEATED_SENTENCE).count(), 2);

        let column_width = if two { TWO_COL_WIDTH } else { ONE_COL_WIDTH };
        let left_bounds = if two {
            vec![
                (MARGIN, MARGIN + column_width),
                (MARGIN + column_width + GUTTER, PAGE_WIDTH - MARGIN),
            ]
        } else {
            vec![(MARGIN, PAGE_WIDTH - MARGIN)]
        };
        for (index, page) in page_texts.iter().enumerate() {
            for cluster in page.clusters() {
                let Some(bounds) = cluster_bounds(cluster) else {
                    continue;
                };
                let min_x = bounds.0;
                let max_x = bounds.2;
                assert!(
                    min_x >= MARGIN - 0.6,
                    "page {} cluster starts left of margin: {min_x}",
                    index + 1
                );
                assert!(
                    max_x <= PAGE_WIDTH - MARGIN + 0.6,
                    "page {} cluster exceeds right margin: {max_x}",
                    index + 1
                );
                assert!(
                    bounds.1 >= 20.0 && bounds.3 <= PAGE_HEIGHT - 20.0,
                    "page {} text outside safe box: {bounds:?}",
                    index + 1
                );
                let in_column = left_bounds
                    .iter()
                    .any(|(start, end)| min_x >= *start - 0.6 && max_x <= *end + 0.6);
                assert!(
                    in_column,
                    "page {} text crosses gutter: {bounds:?}",
                    index + 1
                );
            }
        }

        // First paragraph begins with a two-em first-line indent, then returns to the column edge.
        let first_page = &page_texts[0];
        let first_page_clusters: Vec<_> = first_page
            .clusters()
            .iter()
            .filter_map(|cluster| {
                let bounds = cluster_bounds(cluster)?;
                let slice = first_page.text().get(cluster.page_bytes.clone())?;
                Some((slice.to_string(), bounds, cluster.baseline_start.1))
            })
            .collect();
        let start_index = first_page_clusters
            .iter()
            .position(|(slice, _, _)| slice == "雨")
            .expect("first paragraph start");
        let expected_chars = LONG_CJK.chars().filter(|c| !c.is_whitespace()).count();
        let mut consumed = 0usize;
        let mut lines: BTreeMap<i32, Vec<(f32, f32)>> = BTreeMap::new();
        for (slice, bounds, baseline) in &first_page_clusters[start_index..] {
            consumed += slice.chars().filter(|c| !c.is_whitespace()).count();
            let line = (baseline * 10.0).round() as i32;
            lines.entry(line).or_default().push((bounds.0, bounds.2));
            if consumed >= expected_chars {
                break;
            }
        }
        assert_eq!(
            consumed, expected_chars,
            "paragraph clusters did not cover the full text"
        );
        let line_starts: Vec<f32> = lines
            .values()
            .map(|clusters| {
                clusters
                    .iter()
                    .map(|(min_x, _)| *min_x)
                    .fold(f32::INFINITY, f32::min)
            })
            .collect();
        assert!(
            line_starts.len() >= 2,
            "first paragraph should wrap: {line_starts:?}"
        );
        let column_left = MARGIN;
        assert!(
            (line_starts[0] - (column_left + 24.0)).abs() <= 1.5,
            "first-line indent missing: {line_starts:?}"
        );
        assert!(
            (line_starts[1] - column_left).abs() <= 1.5,
            "second line should start at column edge: {line_starts:?}"
        );

        // No line may start with closing punctuation or end with opening punctuation.
        const FORBIDDEN_START: &str = "，。；：？！、）》」』】”’";
        const FORBIDDEN_END: &str = "（《「『【“‘";
        let mut checked_lines = 0;
        for page in &page_texts {
            let text = page.text();
            let mut groups: BTreeMap<(i32, i32), Vec<(f32, String)>> = BTreeMap::new();
            for cluster in page.clusters() {
                if cluster.page_bytes.is_empty() {
                    continue;
                }
                let Some(slice) = text.get(cluster.page_bytes.clone()) else {
                    continue;
                };
                if slice.trim().is_empty() {
                    continue;
                }
                let Some(bounds) = cluster_bounds(cluster) else {
                    continue;
                };
                let column = if two && bounds.0 >= MARGIN + TWO_COL_WIDTH + GUTTER / 2.0 {
                    1
                } else {
                    0
                };
                let line = (cluster.baseline_start.1 * 5.0).round() as i32;
                groups
                    .entry((column, line))
                    .or_default()
                    .push((bounds.0, slice.to_string()));
            }
            for clusters in groups.values_mut() {
                clusters.sort_by(|a, b| a.0.total_cmp(&b.0));
                let first = clusters.first().unwrap().1.chars().next().unwrap();
                let last = clusters.last().unwrap().1.chars().last().unwrap();
                assert!(
                    !FORBIDDEN_START.contains(first),
                    "line starts with forbidden punctuation {first:?}: {:?}",
                    clusters
                        .iter()
                        .map(|entry| entry.1.as_str())
                        .collect::<String>()
                );
                assert!(
                    !FORBIDDEN_END.contains(last),
                    "line ends with forbidden opening punctuation {last:?}: {:?}",
                    clusters
                        .iter()
                        .map(|entry| entry.1.as_str())
                        .collect::<String>()
                );
                checked_lines += 1;
            }
        }
        assert!(checked_lines > 1, "no line clusters inspected");

        // Mixed CJK/Latin text retains a visible separation without overlap.
        let mixed_page = page_texts
            .iter()
            .find(|page| page.text().contains("读数InkFacet读数"))
            .unwrap();
        let clusters: Vec<_> = mixed_page
            .clusters()
            .iter()
            .filter(|cluster| !cluster.page_bytes.is_empty())
            .filter_map(|cluster| {
                let bounds = cluster_bounds(cluster)?;
                mixed_page
                    .text()
                    .get(cluster.page_bytes.clone())
                    .map(|slice| (slice.to_string(), bounds))
            })
            .collect();
        let phrase = "读数InkFacet读数";
        let phrase_start = (0..clusters.len())
            .find(|&start| {
                let mut accumulated = String::new();
                for (slice, _) in &clusters[start..] {
                    accumulated.push_str(slice);
                    if !phrase.starts_with(&accumulated) {
                        return false;
                    }
                    if accumulated == phrase {
                        return true;
                    }
                }
                false
            })
            .expect("mixed phrase clusters");
        let boundary = phrase.find("Ink").unwrap();
        let mut offset = 0usize;
        let mut cjk_bounds = None;
        let mut latin_bounds = None;
        for (slice, bounds) in &clusters[phrase_start..] {
            let start = offset;
            offset += slice.len();
            if offset <= boundary {
                cjk_bounds = Some(*bounds);
            }
            if start == boundary {
                latin_bounds = Some(*bounds);
                break;
            }
        }
        let cjk_bounds = cjk_bounds.unwrap();
        let latin_bounds = latin_bounds.unwrap();
        assert!(
            latin_bounds.0 >= cjk_bounds.2 - 0.01,
            "CJK/Latin clusters overlap: {cjk_bounds:?} -> {latin_bounds:?}"
        );
        assert!(cjk_bounds.0 < latin_bounds.0);
        // Typst's automatic CJK/Latin spacing widens the CJK cluster advance before Latin text.
        let plain = clusters[phrase_start].1;
        let plain_width = plain.2 - plain.0;
        let boundary_width = cjk_bounds.2 - cjk_bounds.0;
        assert!(
            boundary_width - plain_width > 1.0 && boundary_width - plain_width < 4.0,
            "expected CJK/Latin spacing on the boundary cluster: plain {plain_width}, boundary {boundary_width}"
        );

        // Every heading shares its page and column with the first block that follows it.
        let positions: HashMap<String, (usize, (f32, f32))> = doc
            .label_positions()
            .into_iter()
            .map(|position| (position.label, (position.page, position.point)))
            .collect();
        let column_of = |x: f32, two: bool| {
            if two && x >= MARGIN + TWO_COL_WIDTH + GUTTER / 2.0 {
                1
            } else {
                0
            }
        };
        for section in chapter.sections() {
            let Some(first) = section.blocks().first() else {
                continue;
            };
            let first_id = match first {
                ChapterBlock::Paragraph(paragraph) => paragraph.id().to_string(),
                ChapterBlock::ImageTable(table) => table.id().to_string(),
            };
            let heading = positions
                .get(section.id().to_string().as_str())
                .unwrap_or_else(|| panic!("missing heading label {}", section.id()));
            let block = positions
                .get(&first_id)
                .unwrap_or_else(|| panic!("missing block label {first_id}"));
            assert_eq!(
                heading.0,
                block.0,
                "heading {} left its first block on another page",
                section.id()
            );
            assert_eq!(
                column_of(heading.1.0, two),
                column_of(block.1.0, two),
                "heading {} left its first block in another column",
                section.id()
            );
            assert!(heading.1.1 <= block.1.1 + 2.0);
        }

        // Heading levels use three distinct sizes and the body/caption use their own sizes.
        let mut sizes = BTreeSet::new();
        for page_number in 1..=doc.pages() {
            let imported = doc.import(page_number, ImportLimits::default()).unwrap();
            fn collect_sizes(items: &[Item], sizes: &mut BTreeSet<u32>) {
                for item in items {
                    match item {
                        Item::Group { items, .. } | Item::Clip(_, items) => {
                            collect_sizes(items, sizes)
                        }
                        Item::Glyphs { size, .. } => {
                            sizes.insert((*size * 10.0).round() as u32);
                        }
                        _ => {}
                    }
                }
            }
            collect_sizes(&imported.scene.items, &mut sizes);
        }
        for expected in [200, 164, 136, 120, 100] {
            assert!(
                sizes.contains(&expected),
                "missing glyph size {expected} in {sizes:?}"
            );
        }
    }
}

#[test]
fn natural_flow_keeps_caption_with_first_part_and_breaks_between_parts() {
    // Ten filler paragraphs move the second part of table t2 to the right column
    // in the two-column edition; eight place it on the next physical page in one column.
    let two_chapter = fixture_chapter(10);
    let two_edition = emit(&two_chapter, true);
    let two_doc = compile(&two_edition.source);
    let two_images = collect_images(&two_doc);
    assert_eq!(
        two_images
            .iter()
            .map(|image| image.name)
            .collect::<Vec<_>>(),
        vec!["a", "b1", "b2", "c"]
    );
    let b1 = two_images.iter().find(|image| image.name == "b1").unwrap();
    let b2 = two_images.iter().find(|image| image.name == "b2").unwrap();
    assert_eq!(
        b1.page, b2.page,
        "two-column continuation should share the physical page"
    );
    let left_column = (MARGIN, MARGIN + TWO_COL_WIDTH);
    let right_column = (MARGIN + TWO_COL_WIDTH + GUTTER, PAGE_WIDTH - MARGIN);
    let in_left = |image: &ImageBox| {
        image.x >= left_column.0 - 0.5 && image.x + image.width <= left_column.1 + 0.5
    };
    let in_right = |image: &ImageBox| {
        image.x >= right_column.0 - 0.5 && image.x + image.width <= right_column.1 + 0.5
    };
    assert!(in_left(b1) && in_right(b2), "b1 {b1:?}, b2 {b2:?}");
    assert!(
        b2.x >= b1.x + TWO_COL_WIDTH,
        "b2 must move to the right column in natural flow"
    );

    // Caption of group t2 stays with b1 in the left column and is not repeated with b2.
    let page_two = two_doc.page_text(b1.page).unwrap();
    let caption_rect = text_rect(&page_two, "表 2 两侧的读数");
    assert!(caption_rect.0 >= left_column.0 - 0.5 && caption_rect.2 <= left_column.1 + 0.5);
    assert!(
        caption_rect.3 <= b1.y + 0.5,
        "caption {caption_rect:?} should be above image {}",
        b1.y
    );
    assert!(
        b1.y - caption_rect.3 <= 12.0,
        "caption and image gap too large"
    );
    let caption_count: usize = page_texts(&two_doc)
        .iter()
        .map(|page| page.text().matches("表 2 两侧的读数").count())
        .sum();
    assert_eq!(
        caption_count, 1,
        "caption must not be repeated for continuation"
    );

    let one_chapter = fixture_chapter(8);
    let one_edition = emit(&one_chapter, false);
    let one_doc = compile(&one_edition.source);
    let one_images = collect_images(&one_doc);
    let b1 = one_images.iter().find(|image| image.name == "b1").unwrap();
    let b2 = one_images.iter().find(|image| image.name == "b2").unwrap();
    assert_ne!(
        b1.page, b2.page,
        "one-column second part should move to another page: {b1:?} {b2:?}"
    );
    let one_page_b1 = one_doc.page_text(b1.page).unwrap();
    let caption_rect = text_rect(&one_page_b1, "表 2 两侧的读数");
    assert!(caption_rect.3 <= b1.y + 0.5 && b1.y - caption_rect.3 <= 12.0);
    let caption_count: usize = page_texts(&one_doc)
        .iter()
        .map(|page| page.text().matches("表 2 两侧的读数").count())
        .sum();
    assert_eq!(caption_count, 1);
    let one_page_b2 = one_doc.page_text(b2.page).unwrap();
    assert!(!one_page_b2.text().contains("表 2 两侧的读数"));

    for (doc, two) in [(&two_doc, true), (&one_doc, false)] {
        let images = collect_images(doc);
        let page_texts = page_texts(doc);
        for (caption, first_name) in [
            ("表 1 弦长与弓高", "a"),
            ("表 2 两侧的读数", "b1"),
            ("表 3 最后一道练习", "c"),
        ] {
            let image = images
                .iter()
                .find(|image| image.name == first_name)
                .unwrap();
            let page = &page_texts[image.page - 1];
            let caption_rect = text_rect(page, caption);
            assert!(
                caption_rect.3 <= image.y + 0.5,
                "{caption} must stay above {first_name}"
            );
            assert!(image.y - caption_rect.3 <= 12.0);
            let caption_left = caption_rect.0;
            let caption_right = caption_rect.2;
            let image_right = image.x + image.width;
            let in_same_column = if two {
                let left = (MARGIN, MARGIN + TWO_COL_WIDTH);
                let right = (MARGIN + TWO_COL_WIDTH + GUTTER, PAGE_WIDTH - MARGIN);
                (caption_left >= left.0 - 0.5
                    && caption_right <= left.1 + 0.5
                    && image.x >= left.0 - 0.5
                    && image_right <= left.1 + 0.5)
                    || (caption_left >= right.0 - 0.5
                        && caption_right <= right.1 + 0.5
                        && image.x >= right.0 - 0.5
                        && image_right <= right.1 + 0.5)
            } else {
                caption_left >= MARGIN - 0.5 && caption_right <= PAGE_WIDTH - MARGIN + 0.5
            };
            assert!(
                in_same_column,
                "{caption} is not in the same column as {first_name}"
            );
        }
    }

    for doc in [&two_doc, &one_doc] {
        let images = collect_images(doc);
        assert_eq!(
            images.iter().map(|image| image.name).collect::<Vec<_>>(),
            vec!["a", "b1", "b2", "c"]
        );
        for image in &images {
            assert!(!image.clipped, "image {} is clipped", image.name);
            let (source_w, source_h) = image.source_size;
            let ratio = image.width / image.height;
            let expected = source_w as f32 / source_h as f32;
            assert!(
                (ratio - expected).abs() < 0.002,
                "{} ratio {ratio} != {expected}",
                image.name
            );
            assert!(image.x >= MARGIN - 0.5 && image.x + image.width <= PAGE_WIDTH - MARGIN + 0.5);
            assert!(
                image.y >= MARGIN - 0.5 && image.y + image.height <= PAGE_HEIGHT - MARGIN + 0.5
            );
        }
    }
}

#[test]
fn forced_breaks_are_allowed_between_parts_and_never_split_a_figure() {
    let chapter = fixture_chapter(4);
    let two_edition = emit(&chapter, true);
    let one_edition = emit(&chapter, false);
    let t2 = id_for_key(&chapter, "t2");
    for (two, edition) in [(false, &one_edition), (true, &two_edition)] {
        // Insert a forced page break immediately after the first part of table t2.
        let needle = format!("gap: 4.5pt) <{t2}>");
        let needle = needle.as_str();
        let at = edition.source.find(needle).unwrap() + needle.len();
        let forced = format!(
            "{}\n#pagebreak()\n{}",
            &edition.source[..at],
            &edition.source[at..]
        );
        let doc = compile(&forced);
        let images = collect_images(&doc);
        assert_eq!(
            images.iter().map(|image| image.name).collect::<Vec<_>>(),
            vec!["a", "b1", "b2", "c"]
        );
        let b1 = images.iter().find(|image| image.name == "b1").unwrap();
        let b2 = images.iter().find(|image| image.name == "b2").unwrap();
        assert_eq!(
            b2.page,
            b1.page + 1,
            "forced page break must place b2 on the next page at {} columns",
            if two { 2 } else { 1 }
        );
        let page_b1 = doc.page_text(b1.page).unwrap();
        let caption = text_rect(&page_b1, "表 2 两侧的读数");
        assert!(caption.3 <= b1.y + 0.5);
        let page_b2 = doc.page_text(b2.page).unwrap();
        assert!(!page_b2.text().contains("表 2 两侧的读数"));
        for image in &images {
            assert!(!image.clipped);
            assert!(image.width > 48.0 && image.height > 32.0);
        }
    }

    // A weak page break before the figure keeps caption and first part indivisible.
    let needle = "#figure(image(\"tables/b1.jpg\"";
    let at = one_edition.source.find(needle).unwrap();
    let forced = format!(
        "{}\n#pagebreak()\n{}",
        &one_edition.source[..at],
        &one_edition.source[at..]
    );
    let doc = compile(&forced);
    let images = collect_images(&doc);
    let b1 = images.iter().find(|image| image.name == "b1").unwrap();
    let page_text = doc.page_text(b1.page).unwrap();
    assert!(page_text.text().contains("表 2 两侧的读数"));
    let caption = text_rect(&page_text, "表 2 两侧的读数");
    assert!(caption.3 <= b1.y + 0.5 && b1.y - caption.3 <= 12.0);

    // A forced column break between parts is legal in the two-column edition.
    let two_chapter = fixture_chapter(10);
    let two_edition = emit(&two_chapter, true);
    let t2 = id_for_key(&two_chapter, "t2");
    let needle = format!("gap: 4.5pt) <{t2}>");
    let at = two_edition.source.find(&needle).unwrap() + needle.len();
    let forced = format!(
        "{}\n#colbreak()\n{}",
        &two_edition.source[..at],
        &two_edition.source[at..]
    );
    let doc = compile(&forced);
    let images = collect_images(&doc);
    let b1 = images.iter().find(|image| image.name == "b1").unwrap();
    let b2 = images.iter().find(|image| image.name == "b2").unwrap();
    assert_eq!(b1.page, b2.page);
    assert!(b1.x < MARGIN + TWO_COL_WIDTH);
    assert!(b2.x >= MARGIN + TWO_COL_WIDTH + GUTTER - 0.5);
    let page_b1 = doc.page_text(b1.page).unwrap();
    let caption = text_rect(&page_b1, "表 2 两侧的读数");
    assert!(caption.3 <= b1.y + 0.5);
}

#[test]
fn render_scales_reassemble_viewports_and_preserve_image_marks() {
    let chapter = fixture_chapter(10);
    for two in [false, true] {
        let edition = emit(&chapter, two);
        let doc = compile(&edition.source);
        assert_render_scales_and_marks(&doc, two);
    }
}

fn assert_render_scales_and_marks(doc: &Document, two: bool) {
    for page_number in 1..=doc.pages() {
        let imported = doc.import(page_number, ImportLimits::default()).unwrap();
        let prepared = PreparedPage::new(&imported.scene).unwrap();
        let images: Vec<ImageBox> = {
            let mut out = Vec::new();
            collect_images_items(
                page_number,
                &imported.scene.items,
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                false,
                &imported.scene,
                &mut out,
            );
            out
        };
        for (scale, expected_size) in [(1.25f32, (525u32, 744u32)), (2.0, (840, 1190))] {
            let raster = prepared
                .render(Request {
                    scale,
                    ..Request::default()
                })
                .unwrap();
            assert_eq!(raster.size(), expected_size);
            let pixels = raster.pixels();
            let (width, height) = (expected_size.0 as usize, expected_size.1 as usize);
            // Margins remain blank and the two-column gutter is blank.
            let safe_px = (20.0 * scale).floor() as usize;
            for y in 0..height {
                for x in 0..width {
                    if x < safe_px || x >= width - safe_px || y < safe_px || y >= height - safe_px {
                        assert!(
                            white(pixel_at(pixels, width, x, y)),
                            "margin ink page {page_number} {scale}x at ({x},{y})"
                        );
                    }
                }
            }
            if two {
                let gutter_start = (205.0 * scale).ceil() as usize;
                let gutter_end = (215.0 * scale).floor() as usize;
                for y in 0..height {
                    for x in gutter_start..=gutter_end {
                        assert!(
                            white(pixel_at(pixels, width, x, y)),
                            "gutter ink page {page_number} {scale}x at ({x},{y})"
                        );
                    }
                }
            }
            // Per-image marks and full ink bounds.
            for image in &images {
                let (corner, band, corner_uv, band_uv) = expected_color(image.name);
                let samples = [(corner_uv, corner, "corner"), (band_uv, band, "band")];
                for ((u, v), expected, kind) in samples {
                    let x = ((image.x + u * image.width) * scale).floor() as usize;
                    let y = ((image.y + v * image.height) * scale).floor() as usize;
                    let pixel = pixel_at(pixels, width, x, y);
                    assert_pixel_near(
                        pixel,
                        expected,
                        &format!("page {page_number} {} {kind} at {scale}x", image.name),
                    );
                }
            }
            // Reassemble four non-grid-aligned viewports exactly.
            let cuts = [(width / 3 + 7) as u32, (height * 61 / 100 + 3) as u32];
            let regions = [
                (0, 0, cuts[0], cuts[1]),
                (cuts[0], 0, width as u32 - cuts[0], cuts[1]),
                (0, cuts[1], cuts[0], height as u32 - cuts[1]),
                (
                    cuts[0],
                    cuts[1],
                    width as u32 - cuts[0],
                    height as u32 - cuts[1],
                ),
            ];
            let mut reassembled = vec![0u8; pixels.len()];
            for (rx, ry, rw, rh) in regions {
                let region = Region {
                    x: rx,
                    y: ry,
                    width: rw,
                    height: rh,
                };
                let part = prepared
                    .render(Request {
                        scale,
                        region: Some(region),
                        ..Request::default()
                    })
                    .unwrap();
                assert_eq!(part.size(), (rw, rh));
                for row in 0..rh as usize {
                    let dest = (((ry as usize + row) * width) + rx as usize) * 4;
                    let src = row * rw as usize * 4;
                    reassembled[dest..dest + rw as usize * 4]
                        .copy_from_slice(&part.pixels()[src..src + rw as usize * 4]);
                }
            }
            assert_eq!(
                reassembled, pixels,
                "viewport reassembly mismatch page {page_number} at {scale}x"
            );
        }
    }
}

#[test]
fn tall_first_part_scales_to_the_printable_height_with_its_caption() {
    let mut builder = ChapterBuilder::new();
    builder.section("s1", 1, None, "1 高图", |builder| {
        vec![builder.table("t1", "表 1 高图", &[("tables/tall.png", "tall")])]
    });
    let chapter = builder.finish();
    let mut geometry = fixture_geometry();
    geometry.insert(
        path("tables/tall.png"),
        ChapterImageGeometry {
            width_px: 50,
            height_px: 400,
        },
    );
    for two in [false, true] {
        let edition =
            emit_chapter_typst(&chapter, &print_theme(), &profile(two), &geometry).unwrap();
        let doc = compile(&edition.source);
        let images = collect_images(&doc);
        let tall = images.iter().find(|image| image.name == "tall").unwrap();
        assert!(!tall.clipped);
        assert!(tall.width >= 48.0 && tall.height >= 32.0);
        let ratio = tall.width / tall.height;
        assert!((ratio - 50.0 / 400.0).abs() < 1e-4);
        assert!(tall.height >= 480.0, "two={two} height {}", tall.height);
        assert!(tall.x >= MARGIN - 0.5 && tall.x + tall.width <= PAGE_WIDTH - MARGIN + 0.5);
        assert!(tall.y >= MARGIN - 0.5 && tall.y + tall.height <= PAGE_HEIGHT - MARGIN + 0.5);
        let table_top = doc
            .label_position(id_for_key(&chapter, "t1").as_ref())
            .unwrap()
            .1;
        let caption_gap = tall.y - table_top.1;
        assert!(
            caption_gap > 0.0 && caption_gap <= 30.0,
            "two={two} caption height {caption_gap}"
        );
        assert!(
            tall.y + tall.height <= PAGE_HEIGHT - MARGIN + 0.05,
            "two={two} image bottom {}",
            tall.y + tall.height
        );
    }
}

fn reading_recipe(two: bool) -> ResolvedRecipe {
    let recipe = LayoutRecipe::new(
        RecipeId::new("chapter-paper-test").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::PrintColumns, if two { 2 } else { 1 });
    resolve_recipe_with_defaults(&recipe).unwrap()
}

#[test]
fn chapter_recipe_resolves_actual_roles_and_keeps_image_groups() {
    let chapter = fixture_chapter(10);
    let legacy = emit(&chapter, true);
    for two in [false, true] {
        let recipe = reading_recipe(two);
        let edition =
            emit_chapter_recipe_typst(&chapter, &print_theme(), &recipe, &fixture_geometry())
                .unwrap();
        let doc = compile(&edition.source);
        let roles = recipe.roles();
        let mut sizes = BTreeSet::new();
        fn collect(items: &[Item], sizes: &mut BTreeSet<u32>) {
            for item in items {
                match item {
                    Item::Group { items, .. } | Item::Clip(_, items) => collect(items, sizes),
                    Item::Glyphs { size, .. } => {
                        sizes.insert((*size * 100.).round() as u32);
                    }
                    _ => {}
                }
            }
        }
        for page in 1..=doc.pages() {
            let imported = doc.import(page, ImportLimits::default()).unwrap();
            collect(&imported.scene.items, &mut sizes);
        }
        for role in [
            StyleRole::Body,
            StyleRole::Heading1,
            StyleRole::Heading2,
            StyleRole::Heading3,
            StyleRole::Caption,
        ] {
            assert!(
                sizes.contains(&(roles.style(role).size_cpt as u32)),
                "missing {role:?}: {sizes:?}"
            );
        }
        assert_eq!(edition.layout.nodes.len(), chapter.walk().count());
        let positions = doc.label_positions();
        assert_eq!(positions.len(), edition.layout.nodes.len());
        assert_eq!(
            positions
                .iter()
                .map(|p| &p.label)
                .collect::<BTreeSet<_>>()
                .len(),
            positions.len()
        );
        for node in &edition.layout.nodes {
            assert!(positions.iter().any(|p| p.label == node.anchor));
        }
        let texts = page_texts(&doc);
        let normalized: String = texts
            .iter()
            .map(|p| p.text())
            .collect::<String>()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert_eq!(normalized.matches(REPEATED_SENTENCE).count(), 2);
        let images = collect_images(&doc);
        assert_eq!(
            images.iter().map(|i| i.name).collect::<Vec<_>>(),
            vec!["a", "b1", "b2", "c"]
        );
        let columns = if two {
            vec![
                (MARGIN, MARGIN + TWO_COL_WIDTH),
                (MARGIN + TWO_COL_WIDTH + GUTTER, PAGE_WIDTH - MARGIN),
            ]
        } else {
            vec![(MARGIN, PAGE_WIDTH - MARGIN)]
        };
        for image in &images {
            assert!(!image.clipped, "clipped part {image:?}");
            assert!(
                image.width >= 48. && image.height >= 32.,
                "unreadable {image:?}"
            );
            assert!(
                image.y >= MARGIN - 0.5 && image.y + image.height <= PAGE_HEIGHT - MARGIN + 0.5
            );
            assert!(columns.iter().any(
                |(left, right)| image.x >= *left - 0.5 && image.x + image.width <= *right + 0.5
            ));
            let ratio = image.source_size.0 as f32 / image.source_size.1 as f32;
            assert!((image.width / image.height - ratio).abs() <= 0.002);
        }
        for (caption, first) in [
            ("表 1 弦长与弓高", "a"),
            ("表 2 两侧的读数", "b1"),
            ("表 3 最后一道练习", "c"),
        ] {
            let image = images.iter().find(|i| i.name == first).unwrap();
            let rect = text_rect(&texts[image.page - 1], caption);
            assert!(columns.iter().any(|(l, r)| rect.0 >= *l - 0.5
                && rect.2 <= *r + 0.5
                && image.x >= *l - 0.5
                && image.x + image.width <= *r + 0.5));
            assert!(
                rect.3 <= image.y + 0.5 && image.y - rect.3 <= 15.,
                "caption {caption}: {rect:?}, image {image:?}"
            );
            assert_eq!(
                texts
                    .iter()
                    .map(|t| t.text().matches(caption).count())
                    .sum::<usize>(),
                1
            );
        }
        // The same fixture markers and non-grid-aligned four-region renderer
        // oracle used by the legacy tests must still hold for each recipe.
        assert_render_scales_and_marks(&doc, two);
        // All four corners: compare rendered pixels against independently decoded
        // source pixels retained by the scene, with tolerance for smooth resampling.
        for page in 1..=doc.pages() {
            let imported = doc.import(page, ImportLimits::default()).unwrap();
            let prepared = PreparedPage::new(&imported.scene).unwrap();
            for scale in [1.25_f32, 2.] {
                let raster = prepared
                    .render(Request {
                        scale,
                        ..Request::default()
                    })
                    .unwrap();
                for image in images.iter().filter(|i| i.page == page) {
                    let src = imported
                        .scene
                        .images
                        .iter()
                        .find(|src| (src.width, src.height) == image.source_size)
                        .unwrap();
                    for (x, y) in [
                        (8, 8),
                        (src.width - 9, 8),
                        (8, src.height - 9),
                        (src.width - 9, src.height - 9),
                    ] {
                        let expected =
                            pixel_at(&src.pixels, src.width as usize, x as usize, y as usize);
                        let px = ((image.x + (x as f32 + 0.5) / src.width as f32 * image.width)
                            * scale)
                            .floor() as usize;
                        let py = ((image.y + (y as f32 + 0.5) / src.height as f32 * image.height)
                            * scale)
                            .floor() as usize;
                        let actual = pixel_at(raster.pixels(), raster.size().0 as usize, px, py);
                        assert_pixel_near(
                            actual,
                            (expected[0] as f32, expected[1] as f32, expected[2] as f32),
                            &format!("{} corner ({x},{y}) {scale}x", image.name),
                        );
                    }
                }
            }
        }
    }
    assert_eq!(
        legacy.source,
        emit(&chapter, true).source,
        "legacy output changed after opt-in recipe"
    );
}

#[test]
fn recipe_rejects_second_part_that_cannot_fit_the_readable_minimum() {
    let chapter = fixture_chapter(0);
    let mut geometry = fixture_geometry();
    // Keep the first image realistic, but make the second part so tall that
    // it cannot attain the minimum width even using the entire printable page.
    geometry.insert(
        path("tables/b2.jpg"),
        ChapterImageGeometry {
            width_px: 48,
            height_px: 20_000,
        },
    );
    let result =
        emit_chapter_recipe_typst(&chapter, &print_theme(), &reading_recipe(true), &geometry);
    let Err(EditionError::RecipeImageOverflow {
        table,
        part,
        path: image_path,
        required_width_cpt,
        required_height_cpt,
        available_width_cpt,
        available_height_cpt,
        suggestion,
    }) = result
    else {
        panic!("expected object-specific image overflow");
    };
    assert_eq!(table, id_for_key(&chapter, "t2"));
    assert_eq!(part, 2);
    assert_eq!(image_path, path("tables/b2.jpg"));
    assert!(required_width_cpt > 0 && available_width_cpt > 0);
    assert!(required_height_cpt > available_height_cpt);
    assert!(suggestion.contains("one column"));
}

#[test]
fn measured_caption_can_make_an_otherwise_readable_narrow_image_impossible() {
    let narrow = LayoutRecipe::new(
        RecipeId::new("caption-narrow").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::PrintPageWidthCpt, 15_000)
    .with(RecipeField::PrintPageHeightCpt, 10_000)
    .with(RecipeField::PrintMarginCpt, 1_000)
    .with(RecipeField::PrintColumns, 2)
    .with(RecipeField::BodyFirstLineCem, 0);
    let narrow = resolve_recipe_with_defaults(&narrow).unwrap();
    let mut builder = ChapterBuilder::new();
    builder.section("s1", 1, None, "表", |b| {
        vec![b.table("t1", &"圆".repeat(65), &[("tables/a.png", "a")])]
    });
    let chapter = builder.finish();
    let edition =
        emit_chapter_recipe_typst(&chapter, &print_theme(), &narrow, &fixture_geometry()).unwrap();
    let Err(err) = try_compile(&edition.source) else {
        panic!("the measured caption leaves too little vertical space for the image");
    };
    let diagnostic = err.to_string();
    assert!(
        diagnostic.contains(id_for_key(&chapter, "t1").as_str()),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("part 1") && diagnostic.contains("available"),
        "{diagnostic}"
    );
}
