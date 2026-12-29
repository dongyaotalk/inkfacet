use inkfacet_content::{Bookmark, LayoutProfile, TextRange, Theme, emit_typst, parse};
use inkfacet_import_typst::{Document, Options, PageText, compile};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const BRIDGE: &str = include_str!("../../../examples/edition/bridge.md");
const CHORD: &str = include_str!("../../../examples/edition/chord-note.md");
const QUOTE: &str = "先求半弦长";
const REPEATED: &str =
    "## 第一节 弦长 {#sec}\n\n圆心先求半弦长，半径先求半弦长，再求弦长。 {#p-close}";
fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}
fn layout(doc: &inkfacet_content::Document, two: bool) -> inkfacet_content::TypstEdition {
    edition(doc, two, true)
}
fn edition(
    doc: &inkfacet_content::Document,
    two: bool,
    indexed: bool,
) -> inkfacet_content::TypstEdition {
    let theme = Theme {
        body_family: "InkFacet Chapter".into(),
        heading_family: "InkFacet Chapter".into(),
        ..Theme::default()
    };
    let emit = if indexed {
        inkfacet_content::emit_typst_indexed
    } else {
        emit_typst
    };
    emit(
        doc,
        &theme,
        &if two {
            LayoutProfile::print_two_columns()
        } else {
            LayoutProfile::print_one_column()
        },
    )
    .unwrap()
}
fn print(source: &str) -> Document {
    static N: AtomicUsize = AtomicUsize::new(0);
    let temp = std::env::temp_dir().join(format!(
        "inkfacet-locations-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&temp).unwrap();
    let path = temp.join("main.typ");
    fs::write(&path, source).unwrap();
    fs::copy(examples().join("edition/mark.png"), temp.join("mark.png")).unwrap();
    let result = compile(
        &path,
        &Options {
            font_dir: Some(examples().join("chapter")),
            ..Default::default()
        },
    );
    fs::remove_file(path).unwrap();
    fs::remove_file(temp.join("mark.png")).unwrap();
    fs::remove_dir(temp).unwrap();
    result.unwrap().with_revision(REV)
}
fn pages(doc: &Document) -> Vec<PageText> {
    (1..=doc.pages())
        .map(|i| doc.page_text(i).unwrap())
        .collect()
}
use inkfacet_content::{LogicalText, PartKind, RangeError};
use inkfacet_import_typst::text_query::{
    Part, Passage, Precision, Projection, QueryError, QueryLimits,
};
use std::ops::Range;
const REV: (u64, u64) = (1, 2);

fn parts(logical: &LogicalText) -> Vec<Part> {
    logical
        .parts
        .iter()
        .map(|p| {
            let range = p.range.start..p.range.end;
            if p.kind == PartKind::Math {
                Part::Atomic(range)
            } else {
                Part::Plain(range)
            }
        })
        .collect()
}
fn project(
    pages: &[PageText],
    label: &str,
    logical: &LogicalText,
    r: Range<usize>,
) -> Result<Projection, QueryError> {
    Passage {
        revision: REV,
        label,
        text: &logical.text,
        parts: &parts(logical),
    }
    .project(pages, r, QueryLimits::default())
}
fn spelling(pages: &[PageText], out: &Projection) -> String {
    out.fragments
        .iter()
        .map(|f| {
            let page = &pages[f.physical - 1];
            assert!(f.belongs_to(page));
            &page.text()[f.page_bytes.clone()]
        })
        .collect()
}
fn last(text: &str, quote: &str) -> Range<usize> {
    let at = text.rfind(quote).unwrap();
    at..at + quote.len()
}

#[test]
fn same_node_second_occurrence_survives_an_identical_old_offset() {
    let d = parse(REPEATED).unwrap();
    let text = d.logical_text("p-close").unwrap().text;
    assert_eq!(
        Bookmark::from_document(&d, "p-close", QUOTE).unwrap().range,
        TextRange::new(6, 21)
    );
    let mark = Bookmark::from_range(&d, "p-close", TextRange::new(30, 45)).unwrap();
    assert_eq!(mark.quote, QUOTE);
    for (a, b) in [(1, 3), (5, 4), (6, 6), (0, usize::MAX), (0, 5)] {
        assert_eq!(
            Bookmark::from_range(&d, "p-close", TextRange::new(a, b)),
            Err(RangeError::InvalidRange)
        )
    }
    let edited = REPEATED.replace("圆心", "弦长先求半弦长，圆心");
    for (source, saved) in [(REPEATED, REV), (&edited, (1, 1))] {
        for two in [false, true] {
            let doc = parse(source).unwrap();
            let logical = doc.logical_text("p-close").unwrap();
            assert_eq!(&logical.text[30..45], QUOTE);
            let expected = last(&logical.text, QUOTE);
            if saved != REV {
                assert_eq!(expected.start, 54);
                assert_ne!(text, logical.text)
            }
            let e = layout(&doc, two);
            let located = mark.resolve_strict(&e.layout, saved, REV).unwrap();
            assert_eq!(located.range, TextRange::new(expected.start, expected.end));
            let p = pages(&print(&e.source));
            let out = project(&p, "p-close", &logical, expected).unwrap();
            assert_eq!(spelling(&p, &out), QUOTE);
            assert_eq!(out.precision, Precision::Exact);
            let matches = p[0].search(QUOTE, Default::default()).unwrap();
            assert_eq!(matches.hits.len(), if saved == REV { 2 } else { 3 });
            assert_eq!(
                out.fragments[0].clusters.start,
                matches.hits.last().unwrap().selection.fragments[0]
                    .clusters
                    .start
            );
            assert_ne!(
                out.fragments[0].quad,
                matches.hits[0].selection.fragments[0].quad
            );
            assert_eq!(
                mark.resolve_strict(&e.layout, (2, 1), REV),
                Err(RangeError::Stale)
            );
            if saved != REV {
                assert_eq!(
                    mark.resolve_strict(&e.layout, REV, REV),
                    Err(RangeError::Stale)
                );
            }
        }
    }
}

#[test]
fn tied_context_and_missing_quotes_are_explicit() {
    let phrase = format!("{}{}{}", "弦".repeat(25), QUOTE, "长".repeat(25));
    let d = parse(&format!("## 弦 {{#sec}}\n\n{phrase}{phrase} {{#p}}")).unwrap();
    let b = Bookmark::from_document(&d, "p", QUOTE).unwrap();
    assert_eq!(
        (b.prefix.chars().count(), b.suffix.chars().count()),
        (24, 24)
    );
    let mut map = layout(&d, false).layout;
    assert_eq!(
        b.resolve_strict(&map, (1, 1), REV),
        Err(RangeError::Ambiguous)
    );
    map.nodes[1].text.clear();
    assert_eq!(
        b.resolve_strict(&map, (1, 1), REV),
        Err(RangeError::Missing)
    );
}

#[test]
fn stable_label_wins_after_insertion_and_columns() {
    let old = parse(CHORD).unwrap();
    let mark = Bookmark::from_range(&old, "p-close", TextRange::new(0, QUOTE.len())).unwrap();
    for two in [false, true] {
        let d =
            parse(&CHORD.replacen("圆形木板", "先求半弦长。 {#inserted}\n\n圆形木板", 1)).unwrap();
        let e = layout(&d, two);
        let loc = mark.resolve_strict(&e.layout, (1, 1), REV).unwrap();
        let p = pages(&print(&e.source));
        for id in ["p-open", "p-close"] {
            let logical = d.logical_text(id).unwrap();
            let projection = project(&p, id, &logical, 0..QUOTE.len()).unwrap();
            assert_eq!(spelling(&p, &projection), QUOTE);
            let frag = &projection.fragments[0];
            let scope = p[frag.physical - 1]
                .scopes()
                .iter()
                .find(|s| s.label == id)
                .unwrap();
            assert_eq!(
                frag.page_bytes.start,
                p[frag.physical - 1].runs()[scope.start_run.unwrap()]
                    .page_bytes
                    .start
            );
            assert_eq!(loc.anchor == id, id == "p-close");
        }
        let link = d.logical_text("p-distance").unwrap();
        assert!(link.parts.iter().any(|p| p.kind == PartKind::Link));
        if !two {
            let projection = project(&p, "p-distance", &link, last(&link.text, "第二节")).unwrap();
            assert_eq!(spelling(&p, &projection), "第二节");
        }
    }
}

#[test]
fn cross_page_requires_matching_locations_layout_and_complete_text() {
    let d = parse(&format!(
        "## 弦 {{#sec}}\n\n{} {{#long}}",
        "圆心先求半弦长，再求弦长。".repeat(165)
    ))
    .unwrap();
    let e = layout(&d, false);
    let mut p = pages(&print(&e.source));
    assert!(p.len() >= 3);
    let logical = d.logical_text("long").unwrap();
    let all = 0..logical.text.len();
    let out = project(&p, "long", &logical, all.clone()).unwrap();
    println!(
        "cross-page {} bytes {} pages {} bands",
        logical.text.len(),
        p.len(),
        out.fragments.len()
    );
    assert_eq!(spelling(&p, &out), logical.text);
    assert_eq!(out.fragments.last().unwrap().physical, p.len());
    assert!(out.fragments.len() > p.len());
    assert!(matches!(
        project(&p[..1], "long", &logical, all.clone()),
        Err(QueryError::Unavailable)
    ));
    assert!(matches!(
        project(&p, "fake", &logical, all.clone()),
        Err(QueryError::Missing)
    ));
    let parts = parts(&logical);
    let mut passage = Passage {
        revision: (1, 3),
        text: &logical.text,
        label: "long",
        parts: &parts,
    };
    assert!(matches!(
        passage.project(&p, all.clone(), Default::default()),
        Err(QueryError::Stale)
    ));
    passage.revision = REV;
    let mut limits = QueryLimits {
        fragments: out.fragments.len(),
        ..Default::default()
    };
    passage.project(&p, all.clone(), limits).unwrap();
    limits.fragments -= 1;
    assert!(matches!(
        passage.project(&p, all.clone(), limits),
        Err(QueryError::Limit)
    ));
    let invalid = [Part::Plain(1..all.end)];
    passage.parts = &invalid;
    assert!(matches!(
        passage.project(&p, all.clone(), Default::default()),
        Err(QueryError::InvalidRange)
    ));
    let mut bad = logical.clone();
    bad.text.replace_range(0..3, "长");
    assert!(matches!(
        project(&p, "long", &bad, 3..6),
        Err(QueryError::Unavailable)
    ));
    p[1] = print(&e.source).page_text(2).unwrap();
    assert!(matches!(
        project(&p, "long", &logical, all),
        Err(QueryError::Stale)
    ));
}

#[test]
fn inline_math_alternatives_are_atomic() {
    let d = parse(BRIDGE).unwrap();
    let p = pages(&print(&layout(&d, false).source));
    let m = d.logical_text("p-measure").unwrap();
    for (logical, visible) in [
        ("把它记成", "把它记成"),
        ("L", "𝐿"),
        ("在细线上", "在细线上"),
        ("记成 L。在", "记成 𝐿。在"),
    ] {
        let result = project(&p, "p-measure", &m, last(&m.text, logical)).unwrap();
        assert_eq!(spelling(&p, &result), visible);
    }
    let t = d.logical_text("p-triangle").unwrap();
    let atom = last(&t.text, "r 减 h");
    let whole = project(&p, "p-triangle", &t, atom.clone()).unwrap();
    assert_eq!(spelling(&p, &whole), "𝑟−ℎ");
    assert!(matches!(
        project(&p, "p-triangle", &t, atom.start..atom.start + 1),
        Err(QueryError::Unavailable)
    ));
    let ordinary = pages(&print(&edition(&d, false, false).source));
    assert!(matches!(
        project(&ordinary, "p-measure", &m, last(&m.text, "L")),
        Err(QueryError::Unavailable)
    ));
}

use inkfacet_import_typst::text_index::TextRect;
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::{Region, Request};

fn grid_rect(b: TextRect, scale: f32, full: Region) -> Region {
    let x = (b.min.0 * scale).floor() as u32;
    let y = (b.min.1 * scale).floor() as u32;
    let end_x = full.width.min((b.max.0 * scale).ceil() as u32);
    let end_y = full.height.min((b.max.1 * scale).ceil() as u32);
    assert!(end_x > x && end_y > y);
    Region {
        x,
        y,
        width: end_x - x,
        height: end_y - y,
    }
}

fn prepared(d: &Document, n: usize) -> PreparedPage {
    PreparedPage::new(&d.import(n, Default::default()).unwrap().scene).unwrap()
}

// Change one full-width character at a known source occurrence. Its raster
// difference must be nonempty and entirely inside the projected glyph band.
fn verify_change(input: &str, edited: &str, label: &str, phrase: &str, two: bool) {
    let d = parse(input).unwrap();
    let doc = print(&layout(&d, two).source);
    let other = print(&layout(&parse(edited).unwrap(), two).source);
    let pages = pages(&doc);
    let text = d.logical_text(label).unwrap();
    let at = last(&text.text, phrase).start;
    let proof = project(&pages, label, &text, at..at + 3).unwrap();
    let f = &proof.fragments[0];
    let p = &pages[f.physical - 1];
    let found = p.search(phrase, Default::default()).unwrap();
    assert_eq!(found.hits.last().unwrap().matched.start, f.page_bytes.start);
    let next = p.clusters()[f.clusters.end].selection.unwrap().bounds();
    let original = prepared(&doc, f.physical);
    let replacement = prepared(&other, f.physical);
    for scale in [1.25, 2.] {
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = req.target(p.size_pt()).unwrap();
        let r = grid_rect(f.quad.bounds(), scale, full);
        let pixels = original.render(req).unwrap();
        let changed = replacement.render(req).unwrap();
        let count = |a: &[u8], b: &[u8]| {
            a.as_chunks::<4>()
                .0
                .iter()
                .zip(b.as_chunks::<4>().0.iter())
                .filter(|(x, y)| x != y)
                .count()
        };
        let diff = count(pixels.pixels(), changed.pixels());
        assert!(diff > 0);
        for area in [
            r,
            grid_rect(next, scale, full),
            Region {
                x: 0,
                y: 0,
                width: 8,
                height: 8,
            },
        ] {
            let req = Request {
                region: Some(area),
                ..req
            };
            let tile = original.render(req).unwrap();
            let alt = replacement.render(req).unwrap();
            assert_eq!(
                count(tile.pixels(), alt.pixels()),
                if area == r { diff } else { 0 }
            );
            for (i, row) in tile
                .pixels()
                .chunks_exact(area.width as usize * 4)
                .enumerate()
            {
                let pos = 4 * ((area.y as usize + i) * full.width as usize + area.x as usize);
                assert_eq!(row, &pixels.pixels()[pos..pos + row.len()]);
            }
        }
        println!("{label} two={two} {scale}x {r:?} all {diff} changed pixels inside");
    }
}

#[test]
fn projected_bands_locate_the_changed_character_in_both_editions() {
    for two in [false, true] {
        verify_change(
            REPEATED,
            &REPEATED.replace("半径先", "半径再"),
            "p-close",
            QUOTE,
            two,
        );
        verify_change(
            BRIDGE,
            &BRIDGE.replacen("用钢尺", "把钢尺", 1),
            "p-measure",
            "用钢尺",
            two,
        );
    }
}

#[test]
fn indexed_bridge_preserves_labels_pagination_and_pixels() {
    let d = parse(BRIDGE).unwrap();
    for (two, n) in [(false, 5), (true, 4)] {
        let old = edition(&d, two, false);
        let new = layout(&d, two);
        assert_eq!(old.layout, new.layout);
        assert_eq!(new.source.matches("#math.equation(alt:").count(), 18);
        let a = print(&old.source);
        let b = print(&new.source);
        assert_eq!(a.label_positions(), b.label_positions());
        assert_eq!((a.pages(), b.pages()), (n, n));
        for page in 1..=n {
            let x = prepared(&a, page);
            let y = prepared(&b, page);
            for scale in [1.25, 2.] {
                let req = Request {
                    scale,
                    ..Default::default()
                };
                let before = x.render(req).unwrap();
                let after = y.render(req).unwrap();
                assert_eq!(before.size(), after.size());
                assert!(
                    before.pixels() == after.pixels(),
                    "two={two} page {page} {scale}x"
                );
            }
        }
    }
}

#[test]
fn accessible_names_are_escaped_data_without_new_ids() {
    use inkfacet_content::{Block, Inline};
    let mut doc = parse("## 弦 {#sec}\n\n测量 $L$。 {#equation-1}").unwrap();
    let Block::Paragraph(p) = &mut doc.sections[0].blocks[0] else {
        unreachable!()
    };
    let Inline::Math { alt, .. } = &mut p.content[1] else {
        unreachable!()
    };
    *alt = "\"\\\")#pagebreak() <fake>".into();
    let edition = layout(&doc, false);
    let compiled = print(&edition.source);
    assert_eq!(compiled.pages(), 1);
    assert_eq!(compiled.label_positions().len(), 2);
    assert!(compiled.label_position("fake").is_none());
    assert!(compiled.label_position("equation-1").is_some());
    let logical = doc.logical_text("equation-1").unwrap();
    let r = logical.parts[1].range;
    let pages = pages(&compiled);
    let proof = project(&pages, "equation-1", &logical, r.start..r.end).unwrap();
    assert_eq!(spelling(&pages, &proof), "𝐿");
}

fn chapter_span(cursor: &mut usize, text: &str) -> inkfacet_content::SourceSpan {
    let start = *cursor;
    *cursor += text.len().max(1);
    inkfacet_content::SourceSpan::new(start, *cursor).unwrap()
}

#[test]
fn chapter_print_labels_resolve_bookmarks_with_the_same_anchors() {
    use inkfacet_content::{
        ChapterBlock, ChapterDocument, ChapterImageGeometry, ChapterParagraph, ChapterSection,
        EditionKind, ImagePath, Inline, PageLocation, emit_chapter_typst,
    };
    use std::collections::HashMap;

    let title = "1 读数与记号";
    let first = "先求半弦长，再求弦长。";
    let second = "圆心先求半弦长，半径先求半弦长，再求弦长。";
    let mut cursor = 0;
    let section_start = cursor;
    let _ = chapter_span(&mut cursor, title);
    let first_span = chapter_span(&mut cursor, first);
    let first_block: ChapterBlock = ChapterParagraph::new(
        "p-open",
        first_span,
        vec![Inline::Text {
            text: first.to_string(),
            span: first_span,
        }],
    )
    .unwrap()
    .into();
    let second_span = chapter_span(&mut cursor, second);
    let second_block: ChapterBlock = ChapterParagraph::new(
        "p-close",
        second_span,
        vec![Inline::Text {
            text: second.to_string(),
            span: second_span,
        }],
    )
    .unwrap()
    .into();
    let section = ChapterSection::new(
        "sec",
        1,
        None,
        title,
        inkfacet_content::SourceSpan::new(section_start, cursor).unwrap(),
        vec![first_block, second_block],
    )
    .unwrap();
    let chapter = ChapterDocument::new(
        inkfacet_content::SourceSpan::new(0, cursor).unwrap(),
        vec![section],
    )
    .unwrap();
    let target = chapter
        .walk()
        .find(|node| node.key() == "p-close")
        .unwrap()
        .id()
        .clone();
    let quote = "再求弦长";
    let bookmark = Bookmark::from_chapter_document(&chapter, target.as_str(), quote).unwrap();
    let logical = chapter.logical_text(target.as_str()).unwrap();
    assert_eq!(
        &logical.text[bookmark.range.start..bookmark.range.end],
        quote
    );
    let theme = Theme {
        body_family: "InkFacet Chapter".into(),
        heading_family: "InkFacet Chapter".into(),
        ..Theme::default()
    };
    let geometry: HashMap<ImagePath, ChapterImageGeometry> = HashMap::new();
    for two in [false, true] {
        let profile = if two {
            LayoutProfile::print_two_columns()
        } else {
            LayoutProfile::print_one_column()
        };
        let edition = emit_chapter_typst(&chapter, &theme, &profile, &geometry).unwrap();
        assert_eq!(edition.layout.edition, EditionKind::PrintTypst);
        assert_eq!(edition.layout.profile, profile);
        assert_eq!(edition.layout.nodes.len(), 3);
        let compiled = print(&edition.source);
        let positions = compiled.label_positions();
        assert_eq!(positions.len(), edition.layout.nodes.len());
        let mut anchors: Vec<&str> = edition
            .layout
            .nodes
            .iter()
            .map(|node| node.anchor.as_str())
            .collect();
        anchors.sort_unstable();
        let mut labels: Vec<&str> = positions
            .iter()
            .map(|position| position.label.as_str())
            .collect();
        labels.sort_unstable();
        assert_eq!(labels, anchors);
        for node in &edition.layout.nodes {
            assert_eq!(node.anchor, node.id.as_str());
            let position = positions
                .iter()
                .find(|position| position.label == node.anchor)
                .unwrap();
            assert!(position.page >= 1 && position.page <= compiled.pages());
            assert!(position.point.0.is_finite() && position.point.1.is_finite());
        }
        let before = bookmark.resolve(&edition.layout).unwrap();
        assert_eq!(before.node_id, target);
        assert_eq!(before.anchor, target.as_str());
        assert_eq!(before.edition, EditionKind::PrintTypst);
        assert_eq!(before.range, bookmark.range);
        assert_eq!(before.page_location, None);
        let locations = compiled.label_positions().into_iter().map(|position| {
            (
                position.label,
                PageLocation {
                    page: position.page,
                    point_pt: position.point,
                },
            )
        });
        let located = edition.layout.clone().with_page_locations(locations);
        let after = bookmark.resolve(&located).unwrap();
        assert_eq!(after.node_id, before.node_id);
        assert_eq!(after.anchor, before.anchor);
        assert_eq!(after.source_span, before.source_span);
        assert_eq!(after.range, before.range);
        assert_eq!(after.edition, before.edition);
        assert_eq!(after.anchor, target.as_str());
        assert_eq!(after.range, bookmark.range);
        let location = after.page_location.unwrap();
        assert!(location.page >= 1 && location.page <= compiled.pages());
        assert_eq!(
            located.node(target.as_str()).unwrap().page_location,
            Some(location)
        );
    }
}

#[test]
fn layout_map_keeps_logical_parts_and_captures_layout_ranges() {
    let bridge = parse(BRIDGE).unwrap();
    let edition = layout(&bridge, false);
    for id in ["p-measure", "p-triangle", "p-question"] {
        let logical = bridge.logical_text(id).unwrap();
        let node = edition.layout.node(id).unwrap();
        assert_eq!(node.parts, logical.parts);
        assert_eq!(edition.layout.logical_text(id).unwrap(), logical);
    }
    assert!(
        edition
            .layout
            .node("p-triangle")
            .unwrap()
            .parts
            .iter()
            .any(|part| part.kind == PartKind::Math)
    );
    let doc = parse(REPEATED).unwrap();
    let edition = layout(&doc, false);
    let logical = edition.layout.logical_text("p-close").unwrap();
    let range = last(&logical.text, QUOTE);
    let from_layout = Bookmark::from_layout_range(
        &edition.layout,
        "p-close",
        TextRange::new(range.start, range.end),
    )
    .unwrap();
    let from_document =
        Bookmark::from_range(&doc, "p-close", TextRange::new(range.start, range.end)).unwrap();
    assert_eq!(from_layout, from_document);
    assert_eq!(
        Bookmark::from_layout_range(&edition.layout, "missing", TextRange::new(0, 1)),
        Err(RangeError::Missing)
    );
    assert_eq!(
        Bookmark::from_layout_range(
            &edition.layout,
            "p-close",
            TextRange::new(range.start, range.start)
        ),
        Err(RangeError::InvalidRange)
    );
    for two in [false, true] {
        let current = layout(&doc, two);
        let located = from_layout
            .resolve_strict(&current.layout, (7, 1), (7, 1))
            .unwrap();
        assert_eq!(located.range, TextRange::new(range.start, range.end));
        assert_eq!(located.node_id.as_str(), "p-close");
    }
}

#[test]
fn chapter_layout_image_table_is_one_whole_group_anchor() {
    use inkfacet_content::{
        ChapterBlock, ChapterDocument, ChapterImageGeometry, ChapterImagePart, ChapterImageTable,
        ChapterSection, LayoutProfile, NodeKind, Theme, emit_chapter_typst,
    };
    use std::collections::HashMap;

    let title = "1 表";
    let mut cursor = 0usize;
    let section_start = cursor;
    let _ = chapter_span(&mut cursor, title);
    let caption = "表 1 两张图";
    let caption_span = chapter_span(&mut cursor, caption);
    let first_path = inkfacet_content::ImagePath::new("tables/a.png").unwrap();
    let first_span = chapter_span(&mut cursor, "a");
    let second_path = inkfacet_content::ImagePath::new("tables/b.png").unwrap();
    let second_span = chapter_span(&mut cursor, "b");
    let table = ChapterImageTable::new(
        "table",
        inkfacet_content::SourceSpan::new(caption_span.start, cursor).unwrap(),
        caption,
        caption_span,
        vec![
            ChapterImagePart::new(first_path, first_span),
            ChapterImagePart::new(second_path, second_span),
        ],
    )
    .unwrap();
    let section = ChapterSection::new(
        "sec",
        1,
        None,
        title,
        inkfacet_content::SourceSpan::new(section_start, cursor).unwrap(),
        vec![ChapterBlock::ImageTable(table)],
    )
    .unwrap();
    let chapter = ChapterDocument::new(
        inkfacet_content::SourceSpan::new(0, cursor).unwrap(),
        vec![section],
    )
    .unwrap();
    let theme = Theme {
        body_family: "InkFacet Chapter".into(),
        heading_family: "InkFacet Chapter".into(),
        ..Theme::default()
    };
    let mut geometry: HashMap<inkfacet_content::ImagePath, ChapterImageGeometry> = HashMap::new();
    for path in ["tables/a.png", "tables/b.png"] {
        geometry.insert(
            inkfacet_content::ImagePath::new(path).unwrap(),
            ChapterImageGeometry {
                width_px: 800,
                height_px: 600,
            },
        );
    }
    let edition = emit_chapter_typst(
        &chapter,
        &theme,
        &LayoutProfile::print_one_column(),
        &geometry,
    )
    .unwrap();
    assert_eq!(edition.layout.nodes.len(), 2);
    let table_node = edition
        .layout
        .nodes
        .iter()
        .find(|node| node.kind == NodeKind::Figure)
        .unwrap();
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Figure)
            .count(),
        1
    );
    assert_eq!(table_node.text, caption);
    assert_eq!(table_node.anchor, table_node.id.as_str());
    assert_eq!(table_node.parts.len(), 1);
    assert_eq!(table_node.parts[0].kind, PartKind::Text);
    assert_eq!(
        &table_node.text[table_node.parts[0].range.start..table_node.parts[0].range.end],
        caption
    );
    assert_eq!(
        edition
            .layout
            .logical_text(table_node.id.as_str())
            .unwrap()
            .text,
        caption
    );
    assert!(
        !edition
            .layout
            .nodes
            .iter()
            .any(|node| node.text == "a" || node.text == "b")
    );
    let bookmark = Bookmark::from_layout_range(
        &edition.layout,
        table_node.id.as_str(),
        TextRange::new(0, caption.len()),
    )
    .unwrap();
    assert_eq!(bookmark.quote, caption);
}
