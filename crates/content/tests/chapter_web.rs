use inkfacet_content::{
    Bookmark, BuiltinVersion, ChapterBlock, ChapterDocument, ChapterImagePart, ChapterImageTable,
    ChapterNodeKind, ChapterParagraph, ChapterSection, ContentId, EditionError, EditionKind,
    EmbeddedImage, EmbeddedPng, FormulaExpr, ImagePath, Inline, LayoutProfile, LayoutRecipe,
    NodeKind, RecipeField, RecipeId, ResolvedRecipe, SourceSpan, TextRange, Theme,
    chapter_content_id, emit_chapter_html, emit_chapter_recipe_html, emit_html, parse,
    resolve_builtin, resolve_recipe_with_defaults,
};
use std::collections::{HashMap, HashSet};

const PNG: &str = concat!(
    "iVBORw0KGgoAAAANSUhEUgAAAAwAAAAMCAYAAABWdVznAAAATElEQVR4nJWRyQ0AIAzDEiZjtI7G",
    "ZvChokI9wO+4Z4PDFAwEMAtT0FPBq8xL4tMYciRWYUUlvoSt9N8Bm68dMim8kieVf7CSFw6FjAU4",
    "tyBNPK5jwgAAAABJRU5ErkJggg=="
);
const JPEG: &str = concat!(
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAIBAQEBAQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYF",
    "BgYGBwkIBgcJBwYGCAsICQoKCgoKBggLDAsKDAkKCgr/wAALCAAMABgBAREA/8QAFQABAQAAAAAA",
    "AAAAAAAAAAAABwj/xAAYEAEAAwEAAAAAAAAAAAAAAAAACEWEw//aAAgBAQAAPwCUxnIqn0chmpgZ",
    "yKp9HIZv/9k="
);
const TABLE_DESCRIPTION: &str = "表格图像，不能传达图内单元格。";
const REPEATED_SENTENCE: &str = "先记下读数，再复核一次。";

const ROOT_TITLE: &str = "1 总览 & <标题> \"引号\" <script>alert(1)</script>";
const SINGLE_CAPTION: &str = "表 1 测点 & \"读数\" <原> </figcaption>";
const MULTI_CAPTION: &str = "表 2 上下片 & <复核>";
const REPEAT_CAPTION: &str = "表 3 重复图";

#[derive(Default)]
struct Fixture {
    pos: usize,
}

enum InlineSpec {
    Text(String),
    Reference(String, ContentId),
    Math(String, String, FormulaExpr),
}

impl Fixture {
    fn span(&mut self, length: usize) -> SourceSpan {
        let start = self.pos;
        self.pos += length.max(1);
        SourceSpan::new(start, self.pos).unwrap()
    }

    fn paragraph(&mut self, key: &str, parts: Vec<InlineSpec>) -> ChapterParagraph {
        let start = self.pos;
        let mut content = Vec::new();
        for part in parts {
            let span = match &part {
                InlineSpec::Text(text) | InlineSpec::Reference(text, _) => self.span(text.len()),
                InlineSpec::Math(source, _, _) => self.span(source.len()),
            };
            content.push(match part {
                InlineSpec::Text(text) => Inline::Text { text, span },
                InlineSpec::Reference(label, target) => Inline::Reference {
                    label,
                    target,
                    span,
                },
                InlineSpec::Math(source, alt, expr) => Inline::Math {
                    source,
                    alt,
                    expr,
                    span,
                },
            });
        }
        let span = SourceSpan::new(start, self.pos).unwrap();
        ChapterParagraph::new(key, span, content).unwrap()
    }

    fn table(&mut self, key: &str, caption: &str, paths: &[&str]) -> ChapterImageTable {
        let start = self.pos;
        let caption_span = self.span(caption.len());
        let mut parts = Vec::with_capacity(paths.len());
        for path in paths {
            let span = self.span(path.len());
            parts.push(ChapterImagePart::new(ImagePath::new(*path).unwrap(), span));
        }
        let span = SourceSpan::new(start, self.pos).unwrap();
        ChapterImageTable::new(key, span, caption, caption_span, parts).unwrap()
    }

    fn section<F>(
        &mut self,
        key: &str,
        level: u8,
        parent: Option<usize>,
        title: &str,
        build: F,
    ) -> ChapterSection
    where
        F: FnOnce(&mut Self) -> Vec<ChapterBlock>,
    {
        let start = self.pos;
        let blocks = build(self);
        if blocks.is_empty() {
            let _ = self.span(1);
        }
        let span = SourceSpan::new(start, self.pos).unwrap();
        ChapterSection::new(key, level, parent, title, span, blocks).unwrap()
    }

    fn finish(self, sections: Vec<ChapterSection>) -> ChapterDocument {
        ChapterDocument::new(SourceSpan::new(0, self.pos.max(1)).unwrap(), sections).unwrap()
    }
}

fn fixture_chapter() -> ChapterDocument {
    let child_b_id = chapter_content_id(ChapterNodeKind::Section, "child-b").unwrap();
    let mut fixture = Fixture::default();
    let root = fixture.section("root", 1, None, ROOT_TITLE, |fixture| {
        vec![ChapterBlock::Paragraph(fixture.paragraph(
            "p-mix",
            vec![
                InlineSpec::Text("混合文本 chord / 中英 & <tag> \"引号\" '单引号'。".to_string()),
                InlineSpec::Reference("引用 & <标签>".to_string(), child_b_id),
                InlineSpec::Text("。".to_string()),
                InlineSpec::Math(
                    "x_1".to_string(),
                    "x 与 & <二>".to_string(),
                    FormulaExpr::Identifier("x".to_string()),
                ),
            ],
        ))]
    });
    let child_a = fixture.section("child-a", 2, Some(0), "2 子节 \"A\" & <B>", |fixture| {
        let first = fixture.paragraph(
            "p-copy-a",
            vec![InlineSpec::Text(format!("{REPEATED_SENTENCE}第一处。"))],
        );
        let table = fixture.table("t-one", SINGLE_CAPTION, &["tables/one.png"]);
        let after = fixture.paragraph(
            "p-after",
            vec![InlineSpec::Text("表 1 后的一段。".to_string())],
        );
        vec![
            ChapterBlock::Paragraph(first),
            ChapterBlock::ImageTable(table),
            ChapterBlock::Paragraph(after),
        ]
    });
    let grand_a = fixture.section("grand-a", 3, Some(1), "3.1 三级 & <表>", |fixture| {
        let text = fixture.paragraph(
            "p-grand",
            vec![InlineSpec::Text("第三层 & <说明>。".to_string())],
        );
        let table = fixture.table(
            "t-multi",
            MULTI_CAPTION,
            &["tables/first.jpg", "tables/second.jpeg"],
        );
        vec![
            ChapterBlock::Paragraph(text),
            ChapterBlock::ImageTable(table),
        ]
    });
    let grand_b = fixture.section("grand-b", 3, Some(1), "3.2 兄弟", |fixture| {
        let table = fixture.table(
            "t-repeat",
            REPEAT_CAPTION,
            &["images/same.png", "images/same.png"],
        );
        let after = fixture.paragraph(
            "p-repeat-after",
            vec![InlineSpec::Text("重复图之后。".to_string())],
        );
        vec![
            ChapterBlock::ImageTable(table),
            ChapterBlock::Paragraph(after),
        ]
    });
    let child_b = fixture.section("child-b", 2, Some(0), "4 结论 & \"终\"", |fixture| {
        let repeated = fixture.paragraph(
            "p-copy-b",
            vec![InlineSpec::Text(format!(
                "{REPEATED_SENTENCE}第二处。实体写法 &amp; 与 &#x5F26; 保留。"
            ))],
        );
        vec![ChapterBlock::Paragraph(repeated)]
    });
    fixture.finish(vec![root, child_a, grand_a, grand_b, child_b])
}

fn png_image() -> EmbeddedImage {
    EmbeddedImage::Png(EmbeddedPng::from_base64(PNG.to_string()).unwrap())
}

fn jpeg_image() -> EmbeddedImage {
    EmbeddedImage::jpeg_from_base64(JPEG.to_string()).unwrap()
}

fn fixture_images() -> HashMap<ImagePath, EmbeddedImage> {
    HashMap::from([
        (ImagePath::new("tables/one.png").unwrap(), png_image()),
        (ImagePath::new("tables/first.jpg").unwrap(), jpeg_image()),
        (ImagePath::new("tables/second.jpeg").unwrap(), jpeg_image()),
        (ImagePath::new("images/same.png").unwrap(), png_image()),
    ])
}

fn single_image_chapter(path: &str, parts: usize) -> ChapterDocument {
    let mut fixture = Fixture::default();
    let root = fixture.section("root", 1, None, "标题", |fixture| {
        let paths = vec![path; parts];
        let table = fixture.table("t-one", "表 1 重复", &paths);
        vec![ChapterBlock::ImageTable(table)]
    });
    fixture.finish(vec![root])
}

fn esc(value: &str) -> String {
    let mut out = String::new();
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            character => out.push(character),
        }
    }
    out
}

#[derive(Debug)]
struct Tag {
    name: String,
    attrs: Vec<(String, String)>,
    closing: bool,
}

impl Tag {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find_map(|(key, value)| (key == name).then_some(value.as_str()))
    }
}

fn scan_tags(html: &str) -> Vec<Tag> {
    let mut tags = Vec::new();
    let mut index = 0;
    while index < html.len() {
        let rest = &html[index..];
        if rest.starts_with("<!") {
            let end = rest.find('>').expect("doctype end");
            index += end + 1;
            continue;
        }
        if !rest.starts_with('<') {
            let next = rest.find('<').unwrap_or(rest.len());
            index += next;
            continue;
        }
        let end = rest.find('>').expect("tag end");
        let inner = &rest[1..end];
        if let Some(name) = inner.strip_prefix('/') {
            tags.push(Tag {
                name: name.trim().to_string(),
                attrs: Vec::new(),
                closing: true,
            });
        } else {
            let (name, attributes) = inner
                .split_once(char::is_whitespace)
                .map_or((inner, ""), |(name, attributes)| (name, attributes));
            let mut attrs = Vec::new();
            let mut remaining = attributes.trim_start();
            while !remaining.is_empty() {
                let equals = remaining.find('=').expect("attribute equals");
                let key = remaining[..equals].trim().to_string();
                let after = &remaining[equals + 1..];
                assert!(after.starts_with('"'), "quoted attribute value");
                let value_end = after[1..].find('"').expect("attribute close") + 1;
                attrs.push((key, after[1..value_end].to_string()));
                remaining = after[value_end + 1..].trim_start();
            }
            tags.push(Tag {
                name: name.to_string(),
                attrs,
                closing: false,
            });
        }
        index += end + 1;
    }
    tags
}

fn assert_balanced(html: &str) {
    let mut stack = Vec::new();
    for tag in scan_tags(html) {
        if tag.closing {
            assert_eq!(stack.pop().as_deref(), Some(tag.name.as_str()));
        } else if !matches!(tag.name.as_str(), "meta" | "img") {
            stack.push(tag.name);
        }
    }
    assert!(stack.is_empty());
}

#[test]
fn chapter_html_preserves_outline_toc_landmarks_and_unique_anchors() {
    let chapter = fixture_chapter();
    let theme = Theme::default();
    let profile = LayoutProfile::web(390);
    let edition =
        emit_chapter_html(&chapter, &theme, &profile, &fixture_images(), usize::MAX).unwrap();
    let html = &edition.source;

    assert_eq!(
        edition.layout,
        inkfacet_content::LayoutMap::from_chapter(
            &chapter,
            EditionKind::SemanticHtml,
            &theme,
            profile
        )
    );
    assert_eq!(edition.layout.nodes.len(), chapter.walk().count());
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Figure)
            .count(),
        3
    );
    assert_balanced(html);
    assert!(html.starts_with("<!doctype html>\n<html lang=\"zh-CN\">\n"));
    assert!(
        html.contains("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
    );
    assert!(html.contains("<title>"));
    assert!(html.contains(&format!("<title>{}</title>", esc(ROOT_TITLE))));
    assert!(html.contains("max-width: 390px"));
    assert!(html.contains(
        "figure img { display: block; max-width: 100%; height: auto; margin: 0.5rem 0 0; }"
    ));
    assert!(html.contains("overflow-wrap: anywhere"));
    assert!(html.contains("nav > ol"));

    let tags = scan_tags(html);
    let sections = chapter.sections();
    let nav = tags
        .iter()
        .find(|tag| !tag.closing && tag.name == "nav")
        .expect("navigation landmark");
    assert_eq!(nav.attr("id"), Some("_if_chapter_toc"));
    assert_eq!(nav.attr("aria-label"), Some("目录"));

    let mut in_nav = false;
    let mut list_depth = 0usize;
    let mut toc_links = Vec::new();
    for tag in &tags {
        if tag.name == "nav" {
            in_nav = !tag.closing;
            assert_eq!(list_depth, 0);
        } else if in_nav && tag.name == "ol" {
            if tag.closing {
                list_depth -= 1;
            } else {
                list_depth += 1;
            }
        } else if in_nav && !tag.closing && tag.name == "a" {
            toc_links.push((tag.attr("href").expect("toc href").to_string(), list_depth));
        }
    }
    let expected_toc: Vec<_> = sections
        .iter()
        .map(|section| {
            (
                format!("#{}", section.id().as_str()),
                section.level() as usize,
            )
        })
        .collect();
    assert_eq!(toc_links, expected_toc);

    let mut section_depth = 0usize;
    let mut opening_sections = Vec::new();
    let mut heading_names = Vec::new();
    for tag in &tags {
        if tag.name == "section" {
            if tag.closing {
                section_depth -= 1;
            } else {
                opening_sections.push((section_depth, tag));
                section_depth += 1;
            }
        } else if !tag.closing && matches!(tag.name.as_str(), "h1" | "h2" | "h3") {
            heading_names.push(tag.name.as_str());
        }
    }
    assert_eq!(section_depth, 0);
    assert_eq!(
        opening_sections
            .iter()
            .map(|(depth, _)| *depth)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 2, 1]
    );
    assert_eq!(heading_names, vec!["h1", "h2", "h3", "h3", "h2"]);
    for ((depth, tag), section) in opening_sections.iter().zip(sections.iter()) {
        assert_eq!(*depth, section.level() as usize - 1);
        let id = section.id().as_str();
        assert_eq!(tag.attr("id"), Some(id));
        assert_eq!(tag.attr("data-content-id"), Some(id));
        let heading_id = format!("_if_chapter_heading_{id}");
        assert_eq!(tag.attr("aria-labelledby"), Some(heading_id.as_str()));
        let heading = format!("h{}", section.level());
        assert!(html.contains(&format!(
            "<{heading} id=\"{heading_id}\">{}</{heading}>",
            esc(section.title())
        )));
    }

    let heading_ids: HashSet<_> = tags
        .iter()
        .filter(|tag| !tag.closing && matches!(tag.name.as_str(), "h1" | "h2" | "h3"))
        .map(|tag| tag.attr("id").expect("heading id"))
        .collect();
    assert_eq!(heading_ids.len(), sections.len());
    for tag in &tags {
        if !tag.closing && tag.name == "section" {
            let target = tag.attr("aria-labelledby").expect("section label");
            assert!(heading_ids.contains(target));
        }
    }

    let mut ids = Vec::new();
    let mut content_ids = HashSet::new();
    for tag in &tags {
        if let Some(id) = tag.attr("id") {
            ids.push(id.to_string());
        }
        if let Some(content_id) = tag.attr("data-content-id") {
            assert_eq!(Some(content_id), tag.attr("id"));
            assert!(content_ids.insert(content_id.to_string()));
        }
    }
    let unique_ids: HashSet<_> = ids.iter().map(String::as_str).collect();
    assert_eq!(unique_ids.len(), ids.len());
    for node in &edition.layout.nodes {
        let matches: Vec<_> = ids.iter().filter(|id| *id == &node.anchor).collect();
        assert_eq!(matches.len(), 1, "anchor {} in DOM", node.anchor);
        assert!(content_ids.contains(&node.anchor));
    }
    let expected_content_ids: HashSet<_> = edition
        .layout
        .nodes
        .iter()
        .map(|node| node.anchor.clone())
        .collect();
    assert_eq!(content_ids, expected_content_ids);

    let generated: Vec<_> = ids
        .iter()
        .filter(|id| id.starts_with("_if_chapter_"))
        .collect();
    assert_eq!(generated.len(), 1 + sections.len());
    for id in generated {
        assert!(!expected_content_ids.contains(id));
    }
    assert!(ids.contains(&"_if_chapter_toc".to_string()));

    for copied in [
        "<div",
        "ChapterWrap",
        "figure-center",
        "data-image",
        "anchor=",
        "role=",
        "class=",
        "type=\"table\"",
        " style=",
        "onerror",
        "onclick",
        "<script",
        "javascript:",
    ] {
        assert!(!html.contains(copied), "unexpected copied input: {copied}");
    }
}

#[test]
fn chapter_html_escapes_text_alternatives_media_and_preserves_ranges() {
    let chapter = fixture_chapter();
    let theme = Theme::default();
    let profile = LayoutProfile::web(390);
    let edition =
        emit_chapter_html(&chapter, &theme, &profile, &fixture_images(), usize::MAX).unwrap();
    let html = &edition.source;

    assert_eq!(html.matches(&esc(ROOT_TITLE)).count(), 3);
    assert!(
        html.contains(
            "混合文本 chord / 中英 &amp; &lt;tag&gt; &quot;引号&quot; &#39;单引号&#39;。"
        )
    );
    let child_b_id = chapter_content_id(ChapterNodeKind::Section, "child-b").unwrap();
    assert!(html.contains(&format!(
        "<a href=\"#{}\" tabindex=\"0\">引用 &amp; &lt;标签&gt;</a>",
        child_b_id.as_str()
    )));
    assert!(html.contains(
        "<math display=\"inline\" aria-label=\"x 与 &amp; &lt;二&gt;\"><mrow><mi>x</mi></mrow></math>"
    ));
    assert_eq!(html.matches(REPEATED_SENTENCE).count(), 2);
    assert!(html.contains("实体写法 &amp;amp; 与 &amp;#x5F26; 保留。"));
    assert!(!html.contains("&amp; 与 &#x5F26; 保留。"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("<table"));
    assert!(!html.contains("<tr"));
    assert!(!html.contains("<td"));
    assert!(!html.contains("<th"));
    assert!(!html.contains("role=\"table\""));
    assert!(!html.contains("role=\"grid\""));

    let tags = scan_tags(html);
    let figures: Vec<_> = tags
        .iter()
        .enumerate()
        .filter(|(_, tag)| !tag.closing && tag.name == "figure")
        .collect();
    assert_eq!(figures.len(), 3);
    assert_eq!(
        tags.iter().filter(|tag| tag.name == "figcaption").count(),
        6
    );
    let one_id = chapter_content_id(ChapterNodeKind::ImageTable, "t-one").unwrap();
    let multi_id = chapter_content_id(ChapterNodeKind::ImageTable, "t-multi").unwrap();
    let repeat_id = chapter_content_id(ChapterNodeKind::ImageTable, "t-repeat").unwrap();
    let expected_figures = [
        (
            one_id.as_str(),
            SINGLE_CAPTION,
            vec![("tables/one.png", "image/png", PNG, SINGLE_CAPTION)],
        ),
        (
            multi_id.as_str(),
            MULTI_CAPTION,
            vec![
                (
                    "tables/first.jpg",
                    "image/jpeg",
                    JPEG,
                    "表 2 上下片 & <复核> 第 1 片",
                ),
                (
                    "tables/second.jpeg",
                    "image/jpeg",
                    JPEG,
                    "表 2 上下片 & <复核> 第 2 片",
                ),
            ],
        ),
        (
            repeat_id.as_str(),
            REPEAT_CAPTION,
            vec![
                ("images/same.png", "image/png", PNG, "表 3 重复图 第 1 片"),
                ("images/same.png", "image/png", PNG, "表 3 重复图 第 2 片"),
            ],
        ),
    ];
    let mut global_images = Vec::new();
    for ((tag_index, figure), (table_id, caption, expected_parts)) in
        figures.iter().zip(expected_figures)
    {
        let table = chapter
            .walk()
            .filter_map(|node| node.as_image_table())
            .find(|table| table.id().as_str() == table_id)
            .expect("expected table");
        assert_eq!(table.caption(), caption);
        assert_eq!(figure.attr("id"), Some(table_id));
        assert_eq!(figure.attr("data-content-id"), Some(table_id));
        assert_eq!(figure.attr("data-source-kind"), Some("table"));
        let closing_index = tags
            .iter()
            .enumerate()
            .skip(tag_index + 1)
            .find(|(_, tag)| tag.closing && tag.name == "figure")
            .map(|(index, _)| index)
            .expect("figure close");
        let children: Vec<_> = tags[tag_index + 1..closing_index]
            .iter()
            .filter(|tag| !tag.closing)
            .collect();
        assert_eq!(children.len(), 1 + expected_parts.len());
        assert_eq!(children[0].name, "figcaption");
        for part in &children[1..] {
            assert_eq!(part.name, "img");
        }
        assert!(html.contains(&format!("<figcaption>{}</figcaption>", esc(caption))));
        for (image, (path, media, payload, alt)) in children[1..].iter().zip(expected_parts.clone())
        {
            assert_eq!(
                image.attr("src"),
                Some(format!("data:{media};base64,{payload}").as_str())
            );
            let escaped_alt = esc(alt);
            let escaped_path = esc(path);
            assert_eq!(image.attr("alt"), Some(escaped_alt.as_str()));
            assert_eq!(image.attr("data-source-kind"), Some("table"));
            assert_eq!(image.attr("data-source-path"), Some(escaped_path.as_str()));
            assert_eq!(image.attr("aria-description"), Some(TABLE_DESCRIPTION));
            assert_eq!(image.attr("role"), None);
            assert_eq!(image.attr("type"), None);
            global_images.push((path, media, payload, alt));
        }
    }
    assert_eq!(
        global_images
            .iter()
            .map(|(path, _, _, _)| *path)
            .collect::<Vec<_>>(),
        vec![
            "tables/one.png",
            "tables/first.jpg",
            "tables/second.jpeg",
            "images/same.png",
            "images/same.png",
        ]
    );
    assert_eq!(
        html.matches(&format!("data:image/png;base64,{PNG}"))
            .count(),
        3
    );
    assert_eq!(
        html.matches(&format!("data:image/jpeg;base64,{JPEG}"))
            .count(),
        2
    );

    let paragraph_id = chapter_content_id(ChapterNodeKind::Paragraph, "p-copy-b").unwrap();
    let bookmark =
        Bookmark::from_chapter_document(&chapter, paragraph_id.as_str(), REPEATED_SENTENCE)
            .unwrap();
    assert_eq!(bookmark.range, TextRange::new(0, REPEATED_SENTENCE.len()));
    let located = bookmark
        .resolve_strict(&edition.layout, (1, 1), (1, 1))
        .unwrap();
    assert_eq!(located.node_id, paragraph_id);
    assert_eq!(located.anchor, paragraph_id.as_str());
    assert_eq!(
        located.source_span,
        chapter.node(paragraph_id.as_str()).unwrap().span()
    );
    assert_eq!(located.range, TextRange::new(0, REPEATED_SENTENCE.len()));
    assert_eq!(located.edition, EditionKind::SemanticHtml);
    assert!(html.contains(&format!(" id=\"{}\"", located.anchor)));
    let repeated_nodes = edition
        .layout
        .nodes
        .iter()
        .filter(|node| node.text.contains(REPEATED_SENTENCE))
        .count();
    assert_eq!(repeated_nodes, 2);
}

#[test]
fn chapter_html_budget_charges_repeated_base64_and_rejects_missing_or_mismatch() {
    let theme = Theme::default();
    let profile = LayoutProfile::web(390);
    let images = fixture_images();
    let chapter = fixture_chapter();
    let full = emit_chapter_html(&chapter, &theme, &profile, &images, usize::MAX).unwrap();
    let exact = full.source.len();
    assert_eq!(
        emit_chapter_html(&chapter, &theme, &profile, &images, exact)
            .unwrap()
            .source,
        full.source
    );
    assert_eq!(
        emit_chapter_html(&chapter, &theme, &profile, &images, exact - 1),
        Err(EditionError::HtmlTooLarge { limit: exact - 1 })
    );
    assert_eq!(
        emit_chapter_html(&chapter, &theme, &profile, &images, 0),
        Err(EditionError::HtmlTooLarge { limit: 0 })
    );

    let single = single_image_chapter("images/same.png", 1);
    let repeated = single_image_chapter("images/same.png", 2);
    let map = HashMap::from([(ImagePath::new("images/same.png").unwrap(), png_image())]);
    let single_html = emit_chapter_html(&single, &theme, &profile, &map, usize::MAX).unwrap();
    let repeated_html = emit_chapter_html(&repeated, &theme, &profile, &map, usize::MAX).unwrap();
    let payload_url = format!("data:image/png;base64,{PNG}");
    assert_eq!(single_html.source.matches(&payload_url).count(), 1);
    assert_eq!(repeated_html.source.matches(&payload_url).count(), 2);
    assert!(
        repeated_html.source.len() >= single_html.source.len() + payload_url.len(),
        "every occurrence must pay the complete Base64 payload"
    );
    let repeated_len = repeated_html.source.len();
    assert_eq!(
        emit_chapter_html(&repeated, &theme, &profile, &map, repeated_len)
            .unwrap()
            .source,
        repeated_html.source
    );
    assert_eq!(
        emit_chapter_html(&repeated, &theme, &profile, &map, repeated_len - PNG.len()),
        Err(EditionError::HtmlTooLarge {
            limit: repeated_len - PNG.len()
        })
    );

    let mut missing = fixture_images();
    let missing_path = ImagePath::new("tables/second.jpeg").unwrap();
    missing.remove(&missing_path);
    assert_eq!(
        emit_chapter_html(&chapter, &theme, &profile, &missing, exact),
        Err(EditionError::MissingResource(missing_path))
    );

    let mut mismatched = fixture_images();
    let png_path = ImagePath::new("tables/one.png").unwrap();
    mismatched.insert(png_path.clone(), jpeg_image());
    assert_eq!(
        emit_chapter_html(&chapter, &theme, &profile, &mismatched, exact),
        Err(EditionError::InvalidResource {
            path: png_path,
            message: "asset extension and validated media disagree",
        })
    );

    let mut mismatched_jpeg = fixture_images();
    let jpeg_path = ImagePath::new("tables/first.jpg").unwrap();
    mismatched_jpeg.insert(jpeg_path.clone(), png_image());
    assert_eq!(
        emit_chapter_html(&chapter, &theme, &profile, &mismatched_jpeg, exact),
        Err(EditionError::InvalidResource {
            path: jpeg_path,
            message: "asset extension and validated media disagree",
        })
    );

    assert_eq!(
        emit_chapter_html(
            &chapter,
            &theme,
            &LayoutProfile::print_one_column(),
            &images,
            exact
        ),
        Err(EditionError::WrongLayout { expected: "web" })
    );
    let invalid_theme = Theme {
        body_size_pt: 0.0,
        ..Theme::default()
    };
    assert_eq!(
        emit_chapter_html(&chapter, &invalid_theme, &profile, &images, exact),
        Err(EditionError::InvalidConfig {
            field: "body_size_pt",
            message: "must be positive and finite",
        })
    );
}

#[test]
fn chapter_html_reflows_for_narrow_profile_and_scales_with_theme() {
    let chapter = fixture_chapter();
    let profile = LayoutProfile::web(320);
    let html = emit_chapter_html(
        &chapter,
        &Theme::default(),
        &profile,
        &fixture_images(),
        usize::MAX,
    )
    .unwrap()
    .source;
    assert!(html.contains("main { box-sizing: border-box; width: 100%; max-width: 320px;"));
    assert!(html.contains("figure img { display: block; max-width: 100%; height: auto;"));
    assert!(!html.contains("figure img { width:"));
    let levels: Vec<_> = chapter
        .sections()
        .iter()
        .map(|section| section.level())
        .collect();
    assert_eq!(levels, vec![1, 2, 3, 3, 2]);

    let scaled = Theme::default().scaled(1.5).unwrap();
    let scaled_edition = emit_chapter_html(
        &chapter,
        &scaled,
        &LayoutProfile::web(390),
        &fixture_images(),
        usize::MAX,
    )
    .unwrap();
    assert!(scaled_edition.source.contains("font-size: 18pt"));
    assert!(scaled_edition.source.contains("h1 { font-size: 30pt; }"));
    assert!(scaled_edition.source.contains("h2 { font-size: 24pt; }"));
    assert!(scaled_edition.source.contains("h3 { font-size: 20.4pt; }"));
    assert!(scaled_edition.source.contains("font-size: 15pt"));
    assert!(
        scaled_edition
            .source
            .contains("overflow-wrap: anywhere; overflow-x: auto;")
    );
    assert_eq!(scaled_edition.layout.theme.body_size_pt, 18.0);
}

#[test]
fn legacy_markdown_html_output_is_byte_identical() {
    let document = parse(
        "## 标题 {#s}\n\n正文 & <tag> \"引号\"。 {#p}\n\n![图 & <一>](images/mark.png) {#fig}\n",
    )
    .unwrap();
    let legacy = emit_html(&document, &Theme::default(), &LayoutProfile::web(720)).unwrap();
    assert_eq!(
        legacy.source,
        r##"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>标题</title>
<style>
html { color: #172d38; background: #ffffff; }
body { margin: 0; background: #ffffff; color: #172d38; font-family: "Libertinus Serif", serif; font-size: 12pt; line-height: 1.75; }
main { box-sizing: border-box; max-width: 720px; margin: 0 auto; padding: 2rem 1.25rem 4rem; }
section { margin-block: 2.5rem; }
h2 { margin: 0 0 1rem; color: #9b432d; font-family: "Libertinus Serif", serif; font-size: 20pt; line-height: 1.3; }
p { margin: 0 0 1rem; }
a { color: #9b432d; }
.note { margin: 1rem 0; padding: 0.65rem 0.9rem; border: 1px solid #4c5f69; border-radius: 0.35rem; background: #ffffff; color: #172d38; }
.note summary { cursor: pointer; color: #9b432d; font-size: 10pt; }
figure { margin: 1.5rem 0; }
figure img { max-width: 100%; height: auto; }
figcaption { margin-top: 0.4rem; color: #4c5f69; font-size: 10pt; }
.formula { box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain; padding: 0.75rem 0.9rem; border-left: 0.2rem solid #9b432d; background: #ffffff; }
.formula math { display: block; width: max-content; min-width: 100%; max-width: none; color: #172d38; font-family: "New Computer Modern Math", math; font-size: 12pt; }
.formula-alt { display: block; margin-top: 0.35rem; color: #4c5f69; font-size: 10pt; }
math[display="inline"] { font-family: "New Computer Modern Math", math; font-size: 1em; color: #172d38; }
</style>
</head>
<body>
<main>
<section id="s" data-content-id="s" aria-labelledby="_if_heading_s">
<h2 id="_if_heading_s">标题</h2>
<p id="p" data-content-id="p">正文 &amp; &lt;tag&gt; &quot;引号&quot;。</p>
<figure id="fig" data-content-id="fig"><img src="images/mark.png" alt="图 &amp; &lt;一&gt;"><figcaption>图 &amp; &lt;一&gt;</figcaption></figure>
</section>
</main>
</body>
</html>
"##
    );
}

fn reading_recipe() -> ResolvedRecipe {
    resolve_builtin(BuiltinVersion::ReadingV1).unwrap()
}

fn custom_recipe() -> ResolvedRecipe {
    let recipe = LayoutRecipe::new(
        RecipeId::new("my-handout").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::BodySizeCpt, 1125)
    .with(RecipeField::BodyFirstLineCem, 175)
    .with(RecipeField::BodySpaceAfterCem, 0)
    .with(RecipeField::WebMeasureEm, 39);
    resolve_recipe_with_defaults(&recipe).unwrap()
}

fn chapter_body_suffix(html: &str) -> &str {
    html.split_once("<body>\n")
        .unwrap_or_else(|| panic!("missing body element"))
        .1
}

#[test]
fn chapter_recipe_html_uses_contract_roles_and_preserves_markup_and_media() {
    let chapter = fixture_chapter();
    let images = fixture_images();
    let theme = Theme::default();
    let profile = LayoutProfile::web(960);
    let legacy = emit_chapter_html(&chapter, &theme, &profile, &images, usize::MAX).unwrap();
    for (recipe, scale, body_rem, measure, h1, h2, h3, caption, indent, spacing) in [
        (
            reading_recipe(),
            1.0_f32,
            "1rem",
            36,
            "1.5em",
            "1.333333em",
            "1.166667em",
            "0.791667em",
            "2em",
            "0.65em",
        ),
        (
            reading_recipe(),
            2.0,
            "2rem",
            36,
            "1.5em",
            "1.333333em",
            "1.166667em",
            "0.791667em",
            "2em",
            "0.65em",
        ),
        (
            resolve_builtin(BuiltinVersion::CompactV1).unwrap(),
            1.0,
            "0.875rem",
            44,
            "1.52381em",
            "1.349524em",
            "1.174286em",
            "0.809524em",
            "1.5em",
            "0.4em",
        ),
        (
            custom_recipe(),
            2.0,
            "1.875rem",
            39,
            "1.6em",
            "1.4em",
            "1.2em",
            "0.844444em",
            "1.75em",
            "0em",
        ),
    ] {
        let edition = emit_chapter_recipe_html(
            &chapter,
            &theme,
            &profile,
            &recipe,
            scale,
            &images,
            usize::MAX,
        )
        .unwrap();
        let html = &edition.source;
        let css = html.split("</style>").next().unwrap();
        assert!(!css.contains("pt;"), "recipe CSS must not use point sizes");
        assert!(!css.contains("column-count"));
        assert!(css.contains(&format!(
            "body {{ margin: 0; background: #ffffff; color: #172d38; font-family: \"Libertinus Serif\", serif; font-size: {body_rem}; line-height: 1.75; }}"
        )));
        assert!(css.contains(&format!(
            "main {{ box-sizing: border-box; width: 100%; max-width: {measure}em; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}"
        )));
        assert!(css.contains(&format!("h1 {{ font-size: {h1}; }}")));
        assert!(css.contains(&format!("h2 {{ font-size: {h2}; }}")));
        assert!(css.contains(&format!("h3 {{ font-size: {h3}; }}")));
        assert!(css.contains(&format!(
            "figcaption {{ margin: 0 0 0.6rem; color: #4c5f69; font-size: {caption}; overflow-wrap: anywhere; }}"
        )));
        assert!(css.contains(&format!(
            "section > p {{ text-indent: {indent}; overflow-wrap: anywhere; overflow-x: auto; }}"
        )));
        assert!(css.contains(&format!("section > p + p {{ margin-top: {spacing}; }}")));
        assert!(css.contains("p { margin: 0; }"));
        assert_eq!(
            chapter_body_suffix(html),
            chapter_body_suffix(&legacy.source)
        );
        assert_eq!(edition.layout, legacy.layout);
        assert!(html.contains("id=\"_if_chapter_toc\""));
        assert_eq!(html.matches("<img ").count(), 5);
        assert_eq!(html.matches("src=\"data:image/").count(), 5);
        assert!(!html.contains("src=\"tables/"));
    }
}

#[test]
fn chapter_recipe_html_ignores_paper_profile_and_theme_sizes_but_keeps_offline_media() {
    let chapter = fixture_chapter();
    let images = fixture_images();
    let recipe = reading_recipe();
    let profile = LayoutProfile::web(960);
    let base = emit_chapter_recipe_html(
        &chapter,
        &Theme::default(),
        &profile,
        &recipe,
        1.0,
        &images,
        usize::MAX,
    )
    .unwrap();
    let paper_recipe = LayoutRecipe::new(
        RecipeId::new("paper-only").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::PrintPageWidthCpt, 60_000)
    .with(RecipeField::PrintPageHeightCpt, 90_000)
    .with(RecipeField::PrintMarginCpt, 5_000)
    .with(RecipeField::PrintColumns, 2);
    let paper_recipe = resolve_recipe_with_defaults(&paper_recipe).unwrap();
    let paper = emit_chapter_recipe_html(
        &chapter,
        &Theme::default(),
        &profile,
        &paper_recipe,
        1.0,
        &images,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(base.source, paper.source);
    assert_eq!(base.layout, paper.layout);

    let other_sizes = Theme {
        body_size_pt: 31.0,
        heading_size_pt: 57.0,
        note_size_pt: 44.0,
        ..Theme::default()
    };
    let resized = emit_chapter_recipe_html(
        &chapter,
        &other_sizes,
        &profile,
        &recipe,
        1.0,
        &images,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(base.source, resized.source);
    let narrow = emit_chapter_recipe_html(
        &chapter,
        &Theme::default(),
        &LayoutProfile::web(320),
        &recipe,
        1.0,
        &images,
        usize::MAX,
    )
    .unwrap();
    let wide = emit_chapter_recipe_html(
        &chapter,
        &Theme::default(),
        &LayoutProfile::web(1440),
        &recipe,
        1.0,
        &images,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(base.source, narrow.source);
    assert_eq!(base.source, wide.source);
    assert!(
        base.source
            .contains(&format!("data:image/png;base64,{PNG}"))
    );
    assert!(
        base.source
            .contains(&format!("data:image/jpeg;base64,{JPEG}"))
    );
    assert_eq!(base.source.matches("<img ").count(), 5);
    assert!(!base.source.contains("src=\"tables/"));

    let exact = base.source.len();
    let bounded = emit_chapter_recipe_html(
        &chapter,
        &Theme::default(),
        &profile,
        &recipe,
        1.0,
        &images,
        exact,
    )
    .unwrap();
    assert_eq!(bounded.source, base.source);
    assert_eq!(
        emit_chapter_recipe_html(
            &chapter,
            &Theme::default(),
            &profile,
            &recipe,
            1.0,
            &images,
            exact - 1,
        )
        .unwrap_err(),
        EditionError::HtmlTooLarge { limit: exact - 1 }
    );
}
