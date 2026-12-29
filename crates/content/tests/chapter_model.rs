use inkfacet_content::{
    Bookmark, ChapterBlock, ChapterDocument, ChapterErrorKind, ChapterImagePart, ChapterImageTable,
    ChapterLimits, ChapterNodeKind, ChapterParagraph, ChapterSection, ContentId, EditionKind,
    ImagePath, Inline, LayoutMap, LayoutProfile, LocateError, NodeKind, PageLocation, RangeError,
    SourceSpan, TextRange, Theme, chapter_content_id, chapter_external_key,
};
use std::collections::HashSet;

const CHAPTER_HTML: &str = include_str!("../../../examples/edition/chapter-html/chapter.html");
const REPEATED_SENTENCE: &str = "先记下读数，再复核一次。";

fn span(start: usize, end: usize) -> SourceSpan {
    SourceSpan::new(start, end).expect("valid source span")
}

fn empty_section(key: &str, level: u8, parent: Option<usize>, start: usize) -> ChapterSection {
    ChapterSection::new(
        key,
        level,
        parent,
        format!("标题 {key}"),
        span(start, start + 1),
        Vec::new(),
    )
    .expect("valid section")
}

fn inline_text(text: &str, start: usize) -> Vec<Inline> {
    vec![Inline::Text {
        text: text.to_string(),
        span: span(start, start + text.len()),
    }]
}

fn paragraph_with_span(key: &str, start: usize, end: usize, text: &str) -> ChapterParagraph {
    ChapterParagraph::new(key, span(start, end), inline_text(text, start + 1))
        .expect("valid paragraph")
}

fn single_paragraph_chapter(text: &str) -> ChapterDocument {
    let paragraph_end = text.len() + 2;
    let paragraph = paragraph_with_span("p1", 0, paragraph_end, text);
    let section = ChapterSection::new(
        "s1",
        1,
        None,
        "标题",
        span(0, paragraph_end),
        vec![paragraph.into()],
    )
    .expect("valid section");
    ChapterDocument::new(span(0, paragraph_end), vec![section]).expect("valid chapter")
}

fn chapter_map(chapter: &ChapterDocument) -> LayoutMap {
    chapter.layout_map(
        EditionKind::SemanticHtml,
        &Theme::default(),
        LayoutProfile::web(390),
    )
}

#[test]
fn external_keys_are_reversible_and_byte_distinct() {
    assert_eq!(
        chapter_content_id(ChapterNodeKind::Paragraph, "07")
            .unwrap()
            .as_str(),
        "p3037"
    );
    assert_eq!(
        chapter_content_id(ChapterNodeKind::Paragraph, "7")
            .unwrap()
            .as_str(),
        "p37"
    );
    assert_eq!(
        chapter_content_id(ChapterNodeKind::Section, "01")
            .unwrap()
            .as_str(),
        "s3031"
    );
    assert_eq!(
        chapter_content_id(ChapterNodeKind::Section, "1")
            .unwrap()
            .as_str(),
        "s31"
    );
    assert_eq!(
        chapter_content_id(ChapterNodeKind::ImageTable, "06")
            .unwrap()
            .as_str(),
        "t3036"
    );

    let mut ids = HashSet::new();
    for (kind, key) in [
        (ChapterNodeKind::Section, "01"),
        (ChapterNodeKind::Section, "1"),
        (ChapterNodeKind::Section, "A"),
        (ChapterNodeKind::Section, "a"),
        (ChapterNodeKind::Section, "a_b"),
        (ChapterNodeKind::Paragraph, "a-B"),
        (ChapterNodeKind::Paragraph, "a_b"),
        (ChapterNodeKind::ImageTable, "a_b"),
        (ChapterNodeKind::Paragraph, "测_01A"),
    ] {
        let id = chapter_content_id(kind, key).expect("key maps");
        assert!(ids.insert(id.clone()), "collision for {kind:?} {key:?}");
        assert_eq!(chapter_external_key(&id), Some((kind, key.to_string())));
    }

    assert_eq!(
        chapter_content_id(ChapterNodeKind::Paragraph, ""),
        Err(inkfacet_content::ChapterKeyError::Empty)
    );
    let max = "k".repeat(inkfacet_content::MAX_CHAPTER_KEY_BYTES);
    let max_id = chapter_content_id(ChapterNodeKind::Paragraph, &max).unwrap();
    assert_eq!(chapter_external_key(&max_id).unwrap().1, max);
    assert_eq!(
        chapter_content_id(
            ChapterNodeKind::Paragraph,
            &"k".repeat(inkfacet_content::MAX_CHAPTER_KEY_BYTES + 1)
        ),
        Err(inkfacet_content::ChapterKeyError::TooLong {
            len: inkfacet_content::MAX_CHAPTER_KEY_BYTES + 1
        })
    );

    for bad in ["p", "p0", "pzz", "p303A", "x3037", "p3037ff"] {
        let id = ContentId::new(bad).expect("syntactically valid content ID");
        assert_eq!(chapter_external_key(&id), None, "{bad}");
    }
    assert_eq!(
        chapter_external_key(&ContentId::new("p3037").unwrap()),
        Some((ChapterNodeKind::Paragraph, "07".to_string()))
    );
}

#[test]
fn fixture_exposes_39_stable_nodes_and_one_caption_per_table() {
    let chapter = parse_fixture(CHAPTER_HTML);
    assert_eq!(chapter.source_span(), span(0, CHAPTER_HTML.len()));
    assert_eq!(chapter.sections().len(), 7);

    let keys: Vec<_> = chapter.sections().iter().map(ChapterSection::key).collect();
    assert_eq!(keys, ["04", "12", "02", "17", "031", "08", "25"]);
    let levels: Vec<_> = chapter
        .sections()
        .iter()
        .map(ChapterSection::level)
        .collect();
    assert_eq!(levels, [1, 2, 2, 3, 3, 3, 2]);
    let parents: Vec<_> = chapter
        .sections()
        .iter()
        .map(ChapterSection::parent)
        .collect();
    assert_eq!(
        parents,
        [None, Some(0), Some(0), Some(2), Some(2), Some(2), Some(0)]
    );
    let titles: Vec<_> = chapter
        .sections()
        .iter()
        .map(ChapterSection::title)
        .collect();
    assert_eq!(
        titles,
        [
            "1 量一块圆石板上的弦",
            "2 先定两个测点",
            "3 复核半径与跨度",
            "3.1 读出圆上的弧与弦",
            "3.2 记下两次读数",
            "3.3 核对三组表图",
            "4 总结与再量一次",
        ]
    );

    let expected_blocks: [&[&str]; 7] = [
        &["p:07"],
        &["p:7", "p:13", "p:026", "p:41", "t:06"],
        &["p:9", "p:22", "p:105"],
        &["p:011", "p:14", "p:30", "p:52", "p:68", "p:77"],
        &["p:008", "p:15", "p:33", "p:60", "p:72", "p:88"],
        &["p:10", "p:23", "t:024", "p:47", "p:65", "t:91"],
        &["p:05", "p:16", "p:38", "p:59", "p:81"],
    ];
    let mut paragraph_count = 0;
    let mut table_count = 0;
    for (section, expected) in chapter.sections().iter().zip(expected_blocks) {
        let actual: Vec<_> = section
            .blocks()
            .iter()
            .map(|block| {
                let prefix = match block {
                    ChapterBlock::Paragraph(_) => {
                        paragraph_count += 1;
                        "p"
                    }
                    ChapterBlock::ImageTable(_) => {
                        table_count += 1;
                        "t"
                    }
                };
                format!("{prefix}:{}", block.key())
            })
            .collect();
        assert_eq!(actual, expected);
    }
    assert_eq!((paragraph_count, table_count), (29, 3));

    let nodes: Vec<_> = chapter
        .walk()
        .map(|node| (node.kind(), node.key().to_string(), node.id().to_string()))
        .collect();
    assert_eq!(nodes.len(), 39);
    assert_eq!(
        nodes[0],
        (ChapterNodeKind::Section, "04".into(), "s3034".into())
    );
    assert_eq!(
        nodes[1],
        (ChapterNodeKind::Paragraph, "07".into(), "p3037".into())
    );
    assert_eq!(nodes.last().unwrap().1, "81");
    let unique_ids: HashSet<_> = nodes.iter().map(|(_, _, id)| id.as_str()).collect();
    assert_eq!(unique_ids.len(), 39);
    let kinds = |kind| {
        nodes
            .iter()
            .filter(|(node_kind, _, _)| *node_kind == kind)
            .count()
    };
    assert_eq!(kinds(ChapterNodeKind::Section), 7);
    assert_eq!(kinds(ChapterNodeKind::Paragraph), 29);
    assert_eq!(kinds(ChapterNodeKind::ImageTable), 3);

    assert_eq!(chapter.section("s3034").unwrap().key(), "04");
    assert_eq!(chapter.section("s303331").unwrap().key(), "031");
    assert_eq!(chapter.section("s31"), None);
    assert_eq!(
        chapter.section_by_key("031").unwrap().id().as_str(),
        "s303331"
    );
    assert_eq!(chapter.node("p3037").unwrap().key(), "07");
    assert_eq!(chapter.node("p37").unwrap().key(), "7");
    assert_eq!(chapter.node("p303236").unwrap().key(), "026");
    assert_eq!(chapter.node("p3037").unwrap().section_index(), 0);
    assert_eq!(chapter.node("p303236").unwrap().section_index(), 1);
    assert_eq!(
        chapter.node("t3036").unwrap().kind(),
        ChapterNodeKind::ImageTable
    );
    assert_eq!(chapter.node("t303234").unwrap().section_index(), 5);
    assert_eq!(chapter.node("t3931").unwrap().section_index(), 5);

    let tables: Vec<_> = chapter
        .walk()
        .filter_map(|node| node.as_image_table())
        .collect();
    assert_eq!(tables.len(), 3);
    assert_eq!(
        tables
            .iter()
            .map(|table| (table.key(), table.caption(), table.caption_span()))
            .collect::<Vec<_>>(),
        [
            ("06", "表 1 测点与弦线", tables[0].caption_span()),
            ("024", "表 2 上下片的复核图", tables[1].caption_span()),
            ("91", "表 3 小图记录", tables[2].caption_span()),
        ]
    );
    assert_eq!(
        tables
            .iter()
            .map(|table| {
                table
                    .parts()
                    .iter()
                    .map(|part| part.path().as_str().to_string())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>(),
        [
            vec!["tables/a.png".to_string()],
            vec!["tables/b1.jpg".to_string(), "tables/b2.jpg".to_string()],
            vec!["tables/c.png".to_string()],
        ]
    );

    let references: Vec<_> = chapter.image_references().collect();
    assert_eq!(references.len(), 4);
    assert_eq!(
        references
            .iter()
            .map(|reference| (
                reference.ordinal(),
                reference.table_key(),
                reference.path().as_str()
            ))
            .collect::<Vec<_>>(),
        [
            (1, "06", "tables/a.png"),
            (1, "024", "tables/b1.jpg"),
            (2, "024", "tables/b2.jpg"),
            (1, "91", "tables/c.png"),
        ]
    );
    assert_eq!(references[1].table_id().as_str(), "t303234");
    assert!(
        references[1]
            .span()
            .slice(CHAPTER_HTML)
            .expect("source slice")
            .contains("data-src=\"tables/b1.jpg\"")
            && references[1]
                .span()
                .slice(CHAPTER_HTML)
                .expect("source slice")
                .ends_with("</div>")
    );
    assert!(
        references[2]
            .span()
            .slice(CHAPTER_HTML)
            .expect("source slice")
            .contains("data-src=\"tables/b2.jpg\"")
    );

    let p41 = chapter.logical_text("p3431").expect("missing paragraph 41");
    assert!(p41.text.contains("写作 弦。"));
    assert!(!p41.text.contains("&#x5F26;"));
    let p41_span = chapter.node("p3431").unwrap().span();
    assert!(
        p41_span
            .slice(CHAPTER_HTML)
            .expect("source slice")
            .contains("&#x5F26;")
    );
    assert_eq!(p41.parts.len(), 1);
    let p105 = chapter.logical_text("p313035").expect("paragraph 105");
    assert!(p105.text.contains("\"测点 & 读数\""));
    assert!(!p105.text.contains("&amp;"));
    assert!(
        chapter
            .node("p313035")
            .unwrap()
            .span()
            .slice(CHAPTER_HTML)
            .expect("source slice")
            .contains("&amp;")
    );

    let map = chapter_map(&chapter);
    assert_eq!(map.nodes.len(), 39);
    let map_kinds = |kind| map.nodes.iter().filter(|node| node.kind == kind).count();
    assert_eq!(map_kinds(NodeKind::Section), 7);
    assert_eq!(map_kinds(NodeKind::Paragraph), 29);
    assert_eq!(map_kinds(NodeKind::Figure), 3);
    assert_eq!(map_kinds(NodeKind::Note), 0);
    assert_eq!(map_kinds(NodeKind::Formula), 0);
    assert_eq!(map.node("t303234").unwrap().kind, NodeKind::Figure);
    assert_eq!(map.node("t303234").unwrap().text, "表 2 上下片的复核图");
    assert_eq!(
        map.node("p3037").unwrap().text,
        chapter.logical_text("p3037").unwrap().text
    );
    assert_eq!(
        map.node("p3037").unwrap().source_span,
        chapter.node("p3037").unwrap().span()
    );
    assert_eq!(map.node("s3034").unwrap().text, "1 量一块圆石板上的弦");
    assert_eq!(
        map.node("s3034").unwrap().source_span,
        chapter.section("s3034").unwrap().span()
    );

    let epub = LayoutMap::from_chapter(
        &chapter,
        EditionKind::Epub3,
        &Theme::default(),
        LayoutProfile::epub(),
    );
    assert_eq!(epub.nodes.len(), 39);
    assert_eq!(
        epub.node("s3034").unwrap().anchor,
        "EPUB/content.xhtml#s3034"
    );
    assert_eq!(
        epub.node("t303234").unwrap().anchor,
        "EPUB/content.xhtml#t303234"
    );
}

#[test]
fn continuation_part_does_not_add_toc_or_caption_nodes() {
    let replaced = CHAPTER_HTML.replacen(
        "    <div data-image=\"true\"><img src=\"\" data-src=\"tables/b2.jpg\" type=\"table\" placement=\"\"/></div>\n  </div>",
        "    <div data-image=\"true\"><img src=\"\" data-src=\"tables/b2.jpg\" type=\"table\" placement=\"\"/></div>\n    <div data-image=\"true\"><img src=\"\" data-src=\"tables/b3.png\" type=\"table\"/></div>\n  </div>",
        1,
    );
    assert_ne!(replaced, CHAPTER_HTML);
    let base = parse_fixture(CHAPTER_HTML);
    let continued = parse_fixture(&replaced);

    assert_eq!(continued.walk().count(), base.walk().count());
    assert_eq!(continued.walk().count(), 39);
    assert_eq!(continued.sections().len(), 7);
    assert_eq!(continued.image_references().count(), 5);
    assert_eq!(base.image_references().count(), 4);
    assert_eq!(
        continued
            .sections()
            .iter()
            .map(|section| (section.id().clone(), section.title().to_string()))
            .collect::<Vec<_>>(),
        base.sections()
            .iter()
            .map(|section| (section.id().clone(), section.title().to_string()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        continued
            .walk()
            .filter_map(|node| node.as_image_table())
            .map(|table| (table.id().clone(), table.caption().to_string()))
            .collect::<Vec<_>>(),
        base.walk()
            .filter_map(|node| node.as_image_table())
            .map(|table| (table.id().clone(), table.caption().to_string()))
            .collect::<Vec<_>>()
    );
    let table = continued.node("t303234").unwrap().as_image_table().unwrap();
    assert_eq!(table.parts().len(), 3);
    assert_eq!(table.parts()[2].path().as_str(), "tables/b3.png");
    let map = chapter_map(&continued);
    assert_eq!(map.nodes.len(), 39);
    assert_eq!(
        map.nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Figure)
            .count(),
        3
    );
    assert_eq!(map.node("t303234").unwrap().text, "表 2 上下片的复核图");
}

#[test]
fn validates_hierarchy_parents_and_backtracking() {
    let source = span(0, 100);
    assert_eq!(
        ChapterDocument::new(source, Vec::new()).unwrap_err().kind,
        ChapterErrorKind::EmptyDocument
    );
    assert_eq!(
        ChapterDocument::new(source, vec![empty_section("a", 2, None, 0)])
            .unwrap_err()
            .kind,
        ChapterErrorKind::FirstSectionNotLevelOne { found: 2 }
    );
    assert_eq!(
        ChapterSection::new("a", 0, None, "t", span(0, 1), Vec::new())
            .unwrap_err()
            .kind,
        ChapterErrorKind::InvalidLevel { level: 0 }
    );
    assert_eq!(
        ChapterSection::new("a", 4, None, "t", span(0, 1), Vec::new())
            .unwrap_err()
            .kind,
        ChapterErrorKind::InvalidLevel { level: 4 }
    );
    assert_eq!(
        ChapterDocument::new(
            source,
            vec![
                empty_section("a", 1, None, 0),
                empty_section("b", 3, Some(0), 1)
            ]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::SkippedLevel { from: 1, to: 3 }
    );
    assert_eq!(
        ChapterDocument::new(
            source,
            vec![
                empty_section("a", 1, None, 0),
                empty_section("b", 1, None, 1)
            ]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::MultipleRootSections { section: 1 }
    );
    assert_eq!(
        ChapterDocument::new(
            source,
            vec![
                empty_section("a", 1, None, 0),
                empty_section("b", 2, None, 1)
            ]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::WrongParent {
            section: 1,
            expected: Some(0),
            found: None
        }
    );
    assert_eq!(
        ChapterDocument::new(source, vec![empty_section("a", 1, Some(0), 0)])
            .unwrap_err()
            .kind,
        ChapterErrorKind::WrongParent {
            section: 0,
            expected: None,
            found: Some(0)
        }
    );
    assert_eq!(
        ChapterDocument::new(
            source,
            vec![
                empty_section("a", 1, None, 0),
                empty_section("b", 2, Some(0), 1),
                empty_section("c", 3, Some(1), 2),
                empty_section("d", 2, Some(2), 3),
            ]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::WrongParent {
            section: 3,
            expected: Some(0),
            found: Some(2)
        }
    );
    assert_eq!(
        ChapterDocument::new(
            source,
            vec![
                empty_section("a", 1, None, 0),
                empty_section("b", 2, Some(0), 1),
                empty_section("c", 3, Some(1), 2),
                empty_section("d", 2, Some(0), 3),
                empty_section("e", 3, Some(1), 4),
            ]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::WrongParent {
            section: 4,
            expected: Some(3),
            found: Some(1)
        }
    );

    let valid = ChapterDocument::new(
        source,
        vec![
            empty_section("a", 1, None, 0),
            empty_section("b", 2, Some(0), 1),
            empty_section("c", 3, Some(1), 2),
            empty_section("d", 2, Some(0), 3),
            empty_section("e", 3, Some(3), 4),
        ],
    )
    .expect("backtracking siblings are valid");
    assert_eq!(
        valid
            .sections()
            .iter()
            .map(ChapterSection::parent)
            .collect::<Vec<_>>(),
        [None, Some(0), Some(1), Some(0), Some(3)]
    );
}

#[test]
fn rejects_duplicate_keys_empty_fields_bad_spans_and_limits() {
    let source = span(0, 100);
    assert_eq!(
        ChapterDocument::new(
            source,
            vec![
                empty_section("dup", 1, None, 0),
                empty_section("dup", 2, Some(0), 1),
            ]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::DuplicateSectionKey { key: "dup".into() }
    );
    assert_eq!(
        ChapterSection::new("x", 1, None, "   ", span(0, 1), Vec::new())
            .unwrap_err()
            .kind,
        ChapterErrorKind::EmptyTitle
    );
    assert_eq!(
        ChapterParagraph::new(
            "x",
            span(0, 5),
            vec![Inline::Text {
                text: " ".into(),
                span: span(1, 2)
            }]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::EmptyParagraph
    );

    let part = |path: &str, start: usize| {
        ChapterImagePart::new(
            ImagePath::new(path).expect("image path"),
            span(start, start + 3),
        )
    };
    assert_eq!(
        ChapterImageTable::new(
            "t",
            span(0, 20),
            " ",
            span(1, 5),
            vec![part("tables/a.png", 10)]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::EmptyCaption
    );
    assert_eq!(
        ChapterImageTable::new("t", span(0, 20), "表", span(1, 5), Vec::new())
            .unwrap_err()
            .kind,
        ChapterErrorKind::EmptyImageTable
    );
    assert_eq!(
        ChapterImageTable::new(
            "t",
            span(0, 20),
            "表",
            span(1, 5),
            vec![part("tables/a.png", 4)]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::SpanOutOfOrder {
            previous_end: 5,
            start: 4
        }
    );
    assert_eq!(
        ChapterImageTable::new(
            "t",
            span(0, 20),
            "表",
            span(1, 5),
            vec![part("tables/a.png", 21)]
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::SpanOutOfBounds { span: span(21, 24) }
    );

    let p1 = paragraph_with_span("07", 5, 10, "甲");
    let p2 = paragraph_with_span("07", 35, 40, "乙");
    let s1 = ChapterSection::new("a", 1, None, "A", span(0, 20), vec![p1.into()]).unwrap();
    let s2 = ChapterSection::new("b", 2, Some(0), "B", span(30, 50), vec![p2.into()]).unwrap();
    assert_eq!(
        ChapterDocument::new(source, vec![s1, s2]).unwrap_err().kind,
        ChapterErrorKind::DuplicateBlockKey { key: "07".into() }
    );

    let table = ChapterImageTable::new(
        "shared",
        span(30, 50),
        "表",
        span(31, 34),
        vec![part("tables/a.png", 40)],
    )
    .unwrap();
    let p3 = paragraph_with_span("shared", 5, 10, "甲");
    let s3 = ChapterSection::new("a", 1, None, "A", span(0, 20), vec![p3.into()]).unwrap();
    let s4 = ChapterSection::new("b", 2, Some(0), "B", span(30, 50), vec![table.into()]).unwrap();
    assert_eq!(
        ChapterDocument::new(source, vec![s3, s4]).unwrap_err().kind,
        ChapterErrorKind::DuplicateBlockKey {
            key: "shared".into()
        }
    );

    let overlapping_sections = vec![
        ChapterSection::new("a", 1, None, "A", span(0, 10), Vec::new()).unwrap(),
        ChapterSection::new("b", 2, Some(0), "B", span(5, 15), Vec::new()).unwrap(),
    ];
    assert_eq!(
        ChapterDocument::new(source, overlapping_sections)
            .unwrap_err()
            .kind,
        ChapterErrorKind::SpanOutOfOrder {
            previous_end: 10,
            start: 5
        }
    );
    let out_of_bounds = vec![
        ChapterSection::new("a", 1, None, "A", span(0, 10), Vec::new()).unwrap(),
        ChapterSection::new("b", 2, Some(0), "B", span(90, 101), Vec::new()).unwrap(),
    ];
    assert_eq!(
        ChapterDocument::new(source, out_of_bounds)
            .unwrap_err()
            .kind,
        ChapterErrorKind::SpanOutOfBounds {
            span: span(90, 101)
        }
    );
    assert_eq!(
        ChapterSection::new("a", 1, None, "A", span(0, 10), Vec::new())
            .unwrap()
            .blocks()
            .len(),
        0
    );
    let block_outside = ChapterSection::new(
        "a",
        1,
        None,
        "A",
        span(10, 20),
        vec![paragraph_with_span("p", 0, 5, "甲").into()],
    )
    .unwrap_err();
    assert_eq!(
        block_outside.kind,
        ChapterErrorKind::SpanOutOfBounds { span: span(0, 5) }
    );
    let bad_inline = ChapterParagraph::new(
        "p",
        span(12, 30),
        vec![Inline::Text {
            text: "甲".into(),
            span: SourceSpan { start: 14, end: 13 },
        }],
    )
    .expect("paragraph constructor defers inline span validation");
    let bad_inline_section =
        ChapterSection::new("a", 1, None, "A", span(10, 40), vec![bad_inline.into()]).unwrap();
    assert_eq!(
        ChapterDocument::new(span(0, 100), vec![bad_inline_section])
            .unwrap_err()
            .kind,
        ChapterErrorKind::InvalidSpan {
            span: SourceSpan { start: 14, end: 13 }
        }
    );
    let invalid_source = SourceSpan { start: 10, end: 5 };
    assert_eq!(
        ChapterDocument::new(invalid_source, vec![empty_section("a", 1, None, 0)])
            .unwrap_err()
            .kind,
        ChapterErrorKind::InvalidSpan {
            span: invalid_source
        }
    );
    let bad_reference = ChapterParagraph::new(
        "ref",
        span(5, 15),
        vec![Inline::Reference {
            label: "缺失节".into(),
            target: ContentId::new("s404").expect("target syntax"),
            span: span(6, 12),
        }],
    )
    .unwrap_or_else(|error| panic!("paragraph constructor defers reference checks: {error}"));
    let bad_reference_section =
        ChapterSection::new("a", 1, None, "A", span(0, 20), vec![bad_reference.into()]).unwrap();
    assert_eq!(
        ChapterDocument::new(span(0, 100), vec![bad_reference_section])
            .unwrap_err()
            .kind,
        ChapterErrorKind::InvalidInline(inkfacet_content::ErrorKind::DanglingReference {
            target: ContentId::new("s404").unwrap(),
        })
    );

    let two_sections = |count| {
        (0..count)
            .map(|i| {
                if i == 0 {
                    empty_section("root", 1, None, i)
                } else {
                    empty_section(&format!("s{i}"), 2, Some(0), i)
                }
            })
            .collect::<Vec<_>>()
    };
    let limits = ChapterLimits {
        max_sections: 2,
        max_blocks: 0,
    };
    assert_eq!(
        ChapterDocument::new_with_limits(span(0, 3), two_sections(3), limits)
            .unwrap_err()
            .kind,
        ChapterErrorKind::TooManySections { count: 3, limit: 2 }
    );
    let too_many_blocks = ChapterSection::new(
        "root",
        1,
        None,
        "A",
        span(0, 20),
        vec![paragraph_with_span("p1", 5, 10, "甲").into()],
    )
    .unwrap();
    assert_eq!(
        ChapterDocument::new_with_limits(
            span(0, 20),
            vec![too_many_blocks],
            ChapterLimits {
                max_sections: 1,
                max_blocks: 0,
            }
        )
        .unwrap_err()
        .kind,
        ChapterErrorKind::TooManyBlocks { count: 1, limit: 0 }
    );
    assert_eq!(
        ChapterLimits::default(),
        ChapterLimits {
            max_sections: 4_096,
            max_blocks: 50_000,
        }
    );
    assert_eq!(inkfacet_content::MAX_CHAPTER_KEY_BYTES, 128);
    assert_eq!(inkfacet_content::MAX_CHAPTER_LEVEL, 3);
}

#[test]
fn source_bytes_logical_text_and_page_location_stay_distinct() {
    let source = "<p id=\"7\">&#x5F26;&amp;</p>";
    let inner_start = source.find('>').unwrap() + 1;
    let inner_end = source.find("</p>").unwrap();
    let paragraph = ChapterParagraph::new(
        "7",
        span(0, source.len()),
        vec![Inline::Text {
            text: "弦&".into(),
            span: span(inner_start, inner_end),
        }],
    )
    .expect("paragraph with entities");
    let section = ChapterSection::new(
        "1",
        1,
        None,
        "标题",
        span(0, source.len()),
        vec![paragraph.into()],
    )
    .expect("section");
    let chapter = ChapterDocument::new(span(0, source.len()), vec![section]).expect("chapter");
    let node = chapter.node("p37").unwrap();
    assert_eq!(node.span().slice(source), Some(source));
    assert_eq!(node.span().len(), source.len());
    let content_span = match &node.as_paragraph().unwrap().content()[0] {
        Inline::Text { span, .. } | Inline::Reference { span, .. } | Inline::Math { span, .. } => {
            *span
        }
    };
    assert_eq!(content_span.slice(source), Some("&#x5F26;&amp;"));
    assert_eq!(content_span.len(), 13);

    let logical = chapter.logical_text("p37").unwrap();
    assert_eq!(logical.text, "弦&");
    assert_eq!(logical.text.len(), 4);
    assert_eq!(logical.parts.len(), 1);
    assert_eq!(logical.parts[0].range, TextRange::new(0, 4));

    let map = chapter_map(&chapter);
    let layout_node = map.node("p37").unwrap();
    assert_eq!(layout_node.source_span, node.span());
    assert_eq!(layout_node.text, "弦&");
    assert_eq!(layout_node.page_location, None);

    let bookmark = Bookmark::from_chapter_document(&chapter, "p37", "弦&").unwrap();
    assert_eq!(bookmark.range, TextRange::new(0, 4));
    assert!(matches!(
        Bookmark::from_chapter_range(&chapter, "p37", TextRange::new(0, 1)),
        Err(RangeError::InvalidRange)
    ));
    let located = bookmark.resolve_strict(&map, (7, 1), (7, 1)).unwrap();
    assert_eq!(located.node_id.as_str(), "p37");
    assert_eq!(located.anchor, "p37");
    assert_eq!(located.range, TextRange::new(0, 4));
    assert_eq!(located.source_span, node.span());
    assert_eq!(located.page_location, None);

    let location = PageLocation {
        page: 4,
        point_pt: (12.5, 34.0),
    };
    let map = map.with_page_locations([("p37", location)]);
    assert_eq!(map.node("p37").unwrap().page_location, Some(location));
    assert_eq!(map.node("p37").unwrap().source_span, node.span());
    assert_eq!(map.node("p37").unwrap().text, "弦&");
    let located = bookmark.resolve_strict(&map, (7, 1), (7, 1)).unwrap();
    assert_eq!(located.page_location, Some(location));
    assert_eq!(located.source_span, node.span());
}

#[test]
fn chapter_bookmarks_cover_second_occurrence_insertion_resources_ties_and_missing() {
    let quote = "先求半弦长";
    let repeated = "圆心先求半弦长，半径先求半弦长，再求弦长。";
    let chapter = single_paragraph_chapter(repeated);
    let node_id = chapter.sections()[0].blocks()[0].id().as_str().to_string();
    let logical = chapter.logical_text(&node_id).unwrap();
    let first = logical.text.find(quote).unwrap();
    let second = logical.text[first + quote.len()..].find(quote).unwrap() + first + quote.len();
    let second_range = TextRange::new(second, second + quote.len());
    assert!(second > first);

    let second_bookmark = Bookmark::from_chapter_range(&chapter, &node_id, second_range).unwrap();
    assert_eq!(second_bookmark.quote, quote);
    let map = chapter_map(&chapter);
    let located = second_bookmark
        .resolve_strict(&map, (1, 1), (1, 1))
        .unwrap();
    assert_eq!(located.range, second_range);
    assert_eq!(located.node_id.as_str(), node_id);

    let edited_text = format!("弦长先求半弦长，圆心{repeated}");
    let edited = single_paragraph_chapter(&edited_text);
    let edited_logical = edited.logical_text(&node_id).unwrap();
    let edited_expected = edited_logical.text.rfind(quote).unwrap();
    let edited_expected = TextRange::new(edited_expected, edited_expected + quote.len());
    let edited_map = chapter_map(&edited);
    let located = second_bookmark
        .resolve_strict(&edited_map, (1, 1), (1, 2))
        .unwrap();
    assert_eq!(located.range, edited_expected);
    assert_eq!(located.node_id.as_str(), node_id);

    let plain_bookmark = Bookmark::from_chapter_document(&chapter, &node_id, "圆心").unwrap();
    assert_eq!(
        Bookmark::from_chapter_document(&chapter, "missing", quote),
        Err(LocateError::UnknownNode {
            id: "missing".into()
        })
    );
    assert!(matches!(
        Bookmark::from_chapter_document(&chapter, &node_id, "不存在"),
        Err(LocateError::QuoteNotFound { .. })
    ));
    assert_eq!(
        plain_bookmark.resolve_strict(&map, (1, 1), (2, 1)),
        Err(RangeError::Stale)
    );

    let phrase = format!("{}{}{}", "弦".repeat(25), quote, "长".repeat(25));
    let tied = single_paragraph_chapter(&format!("{phrase}{phrase}"));
    let tied_node = tied.sections()[0].blocks()[0].id().as_str().to_string();
    let tied_bookmark = Bookmark::from_chapter_document(&tied, &tied_node, quote).unwrap();
    let tied_map = chapter_map(&tied);
    assert_eq!(
        tied_bookmark.resolve_strict(&tied_map, (1, 1), (1, 2)),
        Err(RangeError::Ambiguous)
    );

    let missing_chapter =
        ChapterDocument::new(span(0, 2), vec![empty_section("s1", 1, None, 0)]).unwrap();
    let missing_map = chapter_map(&missing_chapter);
    assert_eq!(
        plain_bookmark.resolve_strict(&missing_map, (1, 1), (1, 2)),
        Err(RangeError::Missing)
    );
    let no_quote = single_paragraph_chapter("只有别的句子。");
    let no_quote_map = chapter_map(&no_quote);
    assert_eq!(
        plain_bookmark.resolve_strict(&no_quote_map, (1, 1), (1, 2)),
        Err(RangeError::Missing)
    );

    let fixture = parse_fixture(CHAPTER_HTML);
    let fixture_map = chapter_map(&fixture);
    let second_selection = Bookmark::from_chapter_document(&fixture, "p3135", REPEATED_SENTENCE)
        .expect("fixture paragraph 15");
    let located = second_selection
        .resolve_strict(&fixture_map, (1, 1), (1, 1))
        .unwrap();
    assert_eq!(located.node_id.as_str(), "p3135");
    assert_eq!(
        Bookmark::from_chapter_document(&fixture, "p303236", REPEATED_SENTENCE)
            .unwrap()
            .node_id
            .as_str(),
        "p303236"
    );
    let target_end = repeated.len() + 32;
    let root = ChapterSection::new("root", 1, None, "总章", span(0, 10), Vec::new()).unwrap();
    let old_target_paragraph = paragraph_with_span("p1", 30, target_end, repeated);
    let old_target_section = ChapterSection::new(
        "s1",
        2,
        Some(0),
        "标题",
        span(30, target_end),
        vec![old_target_paragraph.into()],
    )
    .unwrap();
    let old_document =
        ChapterDocument::new(span(0, target_end), vec![root, old_target_section]).unwrap();
    let old_map = chapter_map(&old_document);
    let old_bookmark = Bookmark::from_chapter_range(&old_document, &node_id, second_range).unwrap();
    let root2 = ChapterSection::new("root", 1, None, "总章", span(0, 10), Vec::new()).unwrap();
    let inserted_paragraph = paragraph_with_span("new", 14, 22, "前插");
    let inserted_section = ChapterSection::new(
        "new",
        2,
        Some(0),
        "新节",
        span(12, 24),
        vec![inserted_paragraph.into()],
    )
    .unwrap();
    let target_paragraph = paragraph_with_span("p1", 30, target_end, repeated);
    let target_section = ChapterSection::new(
        "s1",
        2,
        Some(0),
        "标题",
        span(30, target_end),
        vec![target_paragraph.into()],
    )
    .unwrap();
    let inserted_document = ChapterDocument::new(
        span(0, target_end),
        vec![root2, inserted_section, target_section],
    )
    .unwrap();
    let inserted_map = chapter_map(&inserted_document);
    assert_eq!(inserted_map.nodes.len(), 5);
    let old_located = old_bookmark
        .resolve_strict(&old_map, (1, 1), (1, 1))
        .unwrap();
    let inserted_located = old_bookmark
        .resolve_strict(&inserted_map, (1, 1), (1, 2))
        .unwrap();
    assert_eq!(old_located.range, second_range);
    assert_eq!(inserted_located.range, second_range);
    assert_eq!(inserted_located.node_id.as_str(), node_id);
}

#[test]
fn legacy_markdown_construction_and_edition_behavior_are_unchanged() {
    let document = inkfacet_content::parse("## 旧章节 {#old}\n\n旧段落。 {#old-p}").unwrap();
    let section = document.section("old").unwrap();
    assert_eq!(section.title, "旧章节");
    match &section.blocks[0] {
        inkfacet_content::Block::Paragraph(paragraph) => {
            assert_eq!(paragraph.id.as_str(), "old-p");
            assert_eq!(document.logical_text("old-p").unwrap().text, "旧段落。");
        }
        other => panic!("unexpected legacy block: {other:?}"),
    }
    let bookmark = Bookmark::from_document(&document, "old-p", "旧段落").unwrap();
    assert_eq!(bookmark.range, TextRange::new(0, 9));
    let html = inkfacet_content::emit_html(&document, &Theme::default(), &LayoutProfile::web(390))
        .unwrap();
    assert!(html.source.contains("id=\"old\""));
    assert!(html.source.contains("id=\"old-p\""));
    let typst = inkfacet_content::emit_typst(
        &document,
        &Theme::default(),
        &LayoutProfile::print_one_column(),
    )
    .unwrap();
    assert!(typst.source.contains("旧段落"));
    assert_eq!(document.sections.len(), 1);
}

fn matching_div_end(html: &str, start: usize) -> usize {
    let mut depth = 0usize;
    let mut cursor = start;
    while cursor < html.len() {
        if html[cursor..].starts_with("<div") {
            depth += 1;
            cursor += 4;
        } else if html[cursor..].starts_with("</div>") {
            depth -= 1;
            cursor += 6;
            if depth == 0 {
                return cursor;
            }
        } else {
            let ch = html[cursor..].chars().next().expect("character");
            cursor += ch.len_utf8();
        }
    }
    panic!("unclosed div at byte {start}");
}

fn attr_str<'a>(tag: &'a str, name: &str) -> &'a str {
    let marker = format!("{name}=\"");
    let start = tag
        .find(&marker)
        .unwrap_or_else(|| panic!("missing attribute {name} in {tag}"))
        + marker.len();
    let end = start + tag[start..].find('"').expect("attribute quote");
    &tag[start..end]
}

fn decode_fixture_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';') else {
            out.push_str(&rest[amp..]);
            return out;
        };
        let entity = &after[..semi];
        let decoded = if let Some(hex) = entity.strip_prefix("#x") {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(decimal) = entity.strip_prefix('#') {
            decimal.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => None,
            }
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn parse_fixture(html: &str) -> ChapterDocument {
    let wrapper_marker = "<div class=\"ChapterWrap Content\" data-id=\"";
    let mut sections = Vec::new();
    let mut last_at_level: [Option<usize>; 4] = [None; 4];
    let mut cursor = 0;
    while let Some(relative) = html[cursor..].find(wrapper_marker) {
        let start = cursor + relative;
        let key_start = start + wrapper_marker.len();
        let key_end = key_start + html[key_start..].find('"').expect("wrapper data-id");
        let key = &html[key_start..key_end];
        let wrapper_end = matching_div_end(html, start);
        let content_end = wrapper_end - "</div>".len();
        let after_open = start + html[start..content_end].find('>').expect("wrapper open") + 1;
        let heading_start = after_open
            + html[after_open..content_end]
                .find("<h")
                .expect("section heading");
        let level = html.as_bytes()[heading_start + 2] - b'0';
        let heading_open_end = heading_start
            + html[heading_start..content_end]
                .find('>')
                .expect("heading open")
            + 1;
        let heading_close_start = heading_open_end
            + html[heading_open_end..content_end]
                .find("</h")
                .expect("heading close");
        let heading_close_end = heading_close_start
            + html[heading_close_start..content_end]
                .find('>')
                .expect("heading close end")
            + 1;
        let title = &html[heading_open_end..heading_close_start];
        let mut blocks = Vec::new();
        let mut position = heading_close_end;
        while position < content_end {
            while position < content_end && html.as_bytes()[position].is_ascii_whitespace() {
                position += 1;
            }
            if position >= content_end {
                break;
            }
            if html[position..].starts_with("<p ") {
                let open_end =
                    position + html[position..content_end].find('>').expect("p open") + 1;
                let close_start =
                    open_end + html[open_end..content_end].find("</p>").expect("p close");
                let close_end = close_start + 4;
                let paragraph_key = attr_str(&html[position..open_end], "id");
                let raw_text = &html[open_end..close_start];
                let content = vec![Inline::Text {
                    text: decode_fixture_entities(raw_text),
                    span: span(open_end, close_start),
                }];
                let paragraph =
                    ChapterParagraph::new(paragraph_key, span(position, close_end), content)
                        .expect("fixture paragraph");
                blocks.push(ChapterBlock::Paragraph(paragraph));
                position = close_end;
            } else if html[position..].starts_with("<div role=\"section\"") {
                let group_end = matching_div_end(html, position);
                let open_end =
                    position + html[position..group_end].find('>').expect("group open") + 1;
                let table_key = attr_str(&html[position..open_end], "id");
                let caption_start = open_end
                    + html[open_end..group_end]
                        .find("<h4")
                        .expect("table caption");
                let caption_open_end = caption_start
                    + html[caption_start..group_end]
                        .find('>')
                        .expect("caption open")
                    + 1;
                let caption_close_start = caption_open_end
                    + html[caption_open_end..group_end]
                        .find("</h4>")
                        .expect("caption close");
                let caption_end = caption_close_start + 5;
                let caption = decode_fixture_entities(&html[caption_open_end..caption_close_start]);
                let mut parts = Vec::new();
                let mut part_scan = caption_end;
                while let Some(relative) =
                    html[part_scan..group_end].find("<div data-image=\"true\">")
                {
                    let part_start = part_scan + relative;
                    let part_end = matching_div_end(html, part_start);
                    let part_html = &html[part_start..part_end];
                    let path = ImagePath::new(attr_str(part_html, "data-src"))
                        .expect("fixture image path");
                    parts.push(ChapterImagePart::new(path, span(part_start, part_end)));
                    part_scan = part_end;
                }
                let table = ChapterImageTable::new(
                    table_key,
                    span(position, group_end),
                    caption,
                    span(caption_start, caption_end),
                    parts,
                )
                .expect("fixture image table");
                blocks.push(ChapterBlock::ImageTable(table));
                position = group_end;
            } else {
                panic!("unexpected fixture block at byte {position}");
            }
        }
        let index = sections.len();
        let level_index = usize::from(level);
        let parent = if level == 1 {
            None
        } else {
            last_at_level[level_index - 1]
        };
        last_at_level[level_index] = Some(index);
        sections.push(
            ChapterSection::new(key, level, parent, title, span(start, wrapper_end), blocks)
                .expect("fixture section"),
        );
        cursor = wrapper_end;
    }
    ChapterDocument::new(span(0, html.len()), sections).expect("fixture chapter")
}
