use inkfacet_content::{ChapterNodeKind, EditionKind, LayoutProfile, Theme};
use inkfacet_edition_input::{
    AssetLimits, ChapterFormat, CompiledChapterPrint, DEFAULT_MAX_INPUT_BYTES, InputFormat,
    compile_chapter_print, load_chapter_file, parse_chapter,
};
use inkfacet_import_typst::ImportLimits;
use inkfacet_scene::{Affine, Item, PageScene};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

const PAGE_WIDTH_PT: f32 = 420.0;
const PAGE_HEIGHT_PT: f32 = 595.0;
const MARGIN_PT: f32 = 36.0;
const ONE_COLUMN_WIDTH_PT: f32 = 348.0;
const TWO_COLUMN_WIDTH_PT: f32 = 167.04;
const TWO_COLUMN_MIDLINE_PT: f32 = 210.0;

const CAPTIONS: [&str; 3] = ["表 1 测点与弦线", "表 2 上下片的复核图", "表 3 小图记录"];
const TABLE_PARTS: [(usize, &str, (u32, u32)); 4] = [
    (0, "tables/a.png", (96, 64)),
    (1, "tables/b1.jpg", (128, 80)),
    (1, "tables/b2.jpg", (128, 96)),
    (2, "tables/c.png", (80, 64)),
];

static COMPILE_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    COMPILE_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/edition/chapter-html")
}

fn font_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chapter")
}

fn print_theme() -> Theme {
    Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Chapter".to_string(),
        ..Theme::default()
    }
}

fn load_fixture(format: ChapterFormat) -> inkfacet_edition_input::LoadedChapter {
    let file = match format {
        ChapterFormat::ChapterHtml => fixture_root().join("chapter.html"),
        ChapterFormat::ChapterJson => fixture_root().join("chapter.json"),
    };
    load_chapter_file(&file, format, false, DEFAULT_MAX_INPUT_BYTES).unwrap()
}

fn compile_fixture(
    loaded: &inkfacet_edition_input::LoadedChapter,
    profile: &LayoutProfile,
) -> CompiledChapterPrint {
    compile_chapter_print(
        &loaded.document,
        &fixture_root(),
        &font_dir(),
        &print_theme(),
        profile,
        AssetLimits::default(),
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

fn staging_entries() -> Vec<PathBuf> {
    let prefix = format!("inkfacet-chapter-print-{}-", std::process::id());
    let mut entries: Vec<PathBuf> = fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&prefix))
        })
        .collect();
    entries.sort();
    entries
}

#[derive(Clone, Copy, Debug)]
struct ImageBox {
    page: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    intrinsic: (u32, u32),
}

fn multiply(parent: Affine, child: Affine) -> Affine {
    let [pa, pb, pc, pd, pe, pf] = parent.0;
    let [ca, cb, cc, cd, ce, cf] = child.0;
    Affine([
        pa * ca + pc * cb,
        pb * ca + pd * cb,
        pa * cc + pc * cd,
        pb * cc + pd * cd,
        pa * ce + pc * cf + pe,
        pb * ce + pd * cf + pf,
    ])
}

fn apply(transform: Affine, point: (f32, f32)) -> (f32, f32) {
    let [a, b, c, d, e, f] = transform.0;
    (a * point.0 + c * point.1 + e, b * point.0 + d * point.1 + f)
}

fn collect_items(
    items: &[Item],
    transform: Affine,
    page: usize,
    scene: &PageScene,
    out: &mut Vec<ImageBox>,
) {
    for item in items {
        match item {
            Item::Group {
                transform: local,
                items,
            } => collect_items(items, multiply(transform, *local), page, scene, out),
            Item::Clip(_, items) => collect_items(items, transform, page, scene, out),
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
                let first = apply(transform, *origin);
                let second = apply(transform, (origin.0 + size.0, origin.1 + size.1));
                let source = &scene.images[*image];
                out.push(ImageBox {
                    page,
                    x: first.0.min(second.0),
                    y: first.1.min(second.1),
                    width: (second.0 - first.0).abs(),
                    height: (second.1 - first.1).abs(),
                    intrinsic: (source.width, source.height),
                });
            }
            _ => {}
        }
    }
}

fn page_images(scene: &PageScene, page: usize, out: &mut Vec<ImageBox>) {
    collect_items(
        &scene.items,
        Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        page,
        scene,
        out,
    );
}

fn column_index(x: f32, two_columns: bool) -> usize {
    if !two_columns || x < TWO_COLUMN_MIDLINE_PT {
        0
    } else {
        1
    }
}

fn column_width(two_columns: bool) -> f32 {
    if two_columns {
        TWO_COLUMN_WIDTH_PT
    } else {
        ONE_COLUMN_WIDTH_PT
    }
}

#[test]
fn fixture_compiles_in_both_column_profiles_with_located_labels() {
    let _guard = lock();
    let loaded = load_fixture(ChapterFormat::ChapterHtml);
    assert_eq!(loaded.document.walk().count(), 39);
    let before = staging_entries();

    for profile in [
        LayoutProfile::print_one_column(),
        LayoutProfile::print_two_columns(),
    ] {
        let two_columns = matches!(profile, LayoutProfile::Print { columns: 2, .. });
        let compiled = compile_fixture(&loaded, &profile);
        assert!(compiled.document.warnings.is_empty());
        assert!(compiled.document.pages() >= 2);
        assert_eq!(staging_entries(), before);

        let layout = compiled.located_layout();
        assert_eq!(layout.edition, EditionKind::PrintTypst);
        assert_eq!(layout.profile, profile);
        assert_eq!(layout.nodes.len(), loaded.document.walk().count());
        assert_eq!(layout.nodes.len(), 39);

        let positions = compiled.document.label_positions();
        assert_eq!(positions.len(), 39);
        let mut labels = HashSet::new();
        for position in &positions {
            assert!(labels.insert(position.label.as_str()), "duplicate label");
        }
        let mut layout_ids = HashSet::new();
        for node in &layout.nodes {
            assert!(layout_ids.insert(node.id.as_str()), "duplicate layout node");
            assert_eq!(node.anchor, node.id.as_str());
            let location = node
                .page_location
                .unwrap_or_else(|| panic!("missing location for {}", node.anchor));
            assert!(location.page >= 1 && location.page <= compiled.document.pages());
            assert!(location.point_pt.0.is_finite() && location.point_pt.1.is_finite());
            assert!(location.point_pt.0 >= 0.0 && location.point_pt.0 <= PAGE_WIDTH_PT);
            assert!(location.point_pt.1 >= 0.0 && location.point_pt.1 <= PAGE_HEIGHT_PT);
            let position = positions
                .iter()
                .find(|position| position.label == node.anchor)
                .unwrap_or_else(|| panic!("missing label for {}", node.anchor));
            assert_eq!(position.page, location.page);
            assert!((position.point.0 - location.point_pt.0).abs() < 1e-3);
            assert!((position.point.1 - location.point_pt.1).abs() < 1e-3);
        }
        for position in &positions {
            assert!(
                layout
                    .nodes
                    .iter()
                    .any(|node| node.anchor == position.label),
                "unexpected label {}",
                position.label
            );
        }

        let mut images = Vec::new();
        let mut page_texts: Vec<String> = Vec::new();
        for page in 1..=compiled.document.pages() {
            let imported = compiled
                .document
                .import(page, ImportLimits::default())
                .unwrap();
            assert_eq!(
                compiled.document.page_size_pt(page).unwrap(),
                (PAGE_WIDTH_PT, PAGE_HEIGHT_PT)
            );
            assert_eq!(imported.scene.size, (PAGE_WIDTH_PT, PAGE_HEIGHT_PT));
            page_images(&imported.scene, page, &mut images);
            let text = compiled.document.page_text(page).unwrap();
            page_texts.push(
                text.text()
                    .chars()
                    .filter(|character| !character.is_whitespace())
                    .collect(),
            );
        }
        assert_eq!(images.len(), TABLE_PARTS.len());
        for image in &images {
            let known = TABLE_PARTS
                .iter()
                .find(|part| part.2 == image.intrinsic)
                .expect("known fixture image");
            let ratio = image.width / image.height;
            let intrinsic_ratio = known.2.0 as f32 / known.2.1 as f32;
            assert!((ratio - intrinsic_ratio).abs() < 1e-3);
            assert!(image.width > 0.0 && image.height > 0.0);
            assert!(
                image.x >= MARGIN_PT - 0.05
                    && image.x + image.width <= PAGE_WIDTH_PT - MARGIN_PT + 0.05
            );
            assert!(
                image.y >= MARGIN_PT - 0.05
                    && image.y + image.height <= PAGE_HEIGHT_PT - MARGIN_PT + 0.05
            );
            assert!((image.width - column_width(two_columns)).abs() < 0.05);
        }
        images.sort_by(|left, right| {
            (left.page, column_index(left.x, two_columns), left.y, left.x)
                .partial_cmp(&(
                    right.page,
                    column_index(right.x, two_columns),
                    right.y,
                    right.x,
                ))
                .unwrap()
        });
        let observed: Vec<(u32, u32)> = images.iter().map(|image| image.intrinsic).collect();
        let expected: Vec<(u32, u32)> = TABLE_PARTS.iter().map(|part| part.2).collect();
        assert_eq!(observed, expected, "parts must stay in input order");

        let titles: Vec<String> = loaded
            .document
            .walk()
            .filter(|node| node.kind() == ChapterNodeKind::Section)
            .map(|node| node.as_section().unwrap().title().to_string())
            .collect();
        assert_eq!(titles.len(), 7);
        for text in titles
            .iter()
            .map(String::as_str)
            .chain(CAPTIONS.iter().copied())
        {
            let needle: String = text
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect();
            let occurrences: usize = page_texts
                .iter()
                .map(|page| page.matches(&needle).count())
                .sum();
            assert_eq!(
                occurrences, 1,
                "title/caption must appear once: {text}; {page_texts:?}"
            );
        }

        let tables: Vec<_> = loaded
            .document
            .walk()
            .filter(|node| node.kind() == ChapterNodeKind::ImageTable)
            .map(|node| node.as_image_table().unwrap().clone())
            .collect();
        let mut first_part_offsets = Vec::new();
        let mut offset = 0;
        for (index, table) in tables.iter().enumerate() {
            assert_eq!(table.parts().len(), if index == 1 { 2 } else { 1 });
            let location = layout
                .node(table.id().as_str())
                .unwrap()
                .page_location
                .unwrap();
            let first = &images[offset];
            assert_eq!(first.page, location.page);
            assert_eq!(
                column_index(first.x, two_columns),
                column_index(location.point_pt.0, two_columns),
                "caption and first part must share a column"
            );
            assert!(
                (first.x - location.point_pt.0).abs() < 0.05,
                "caption and first part must share the column left edge"
            );
            assert!(
                first.y > location.point_pt.1 + 5.0,
                "caption must sit above the first part"
            );
            assert_eq!(first.intrinsic, TABLE_PARTS[offset].2);
            assert_eq!(table.parts()[0].path().as_str(), TABLE_PARTS[offset].1);
            first_part_offsets.push(offset);
            offset += table.parts().len();
        }
        assert_eq!(first_part_offsets, vec![0, 1, 3]);
        assert_eq!(offset, TABLE_PARTS.len());
    }
}

#[test]
fn json_and_html_carriers_produce_the_same_located_layout() {
    let _guard = lock();
    let html = load_fixture(ChapterFormat::ChapterHtml);
    let json = load_fixture(ChapterFormat::ChapterJson);
    assert_eq!(html.document.walk().count(), json.document.walk().count());
    let profile = LayoutProfile::print_two_columns();
    let html_compiled = compile_fixture(&html, &profile);
    let json_compiled = compile_fixture(&json, &profile);
    assert_eq!(
        html_compiled.document.pages(),
        json_compiled.document.pages()
    );
    let html_layout = html_compiled.located_layout();
    let json_layout = json_compiled.located_layout();
    assert_eq!(html_layout.nodes.len(), json_layout.nodes.len());
    for (left, right) in html_layout.nodes.iter().zip(&json_layout.nodes) {
        assert_eq!(left.id, right.id);
        assert_eq!(left.kind, right.kind);
        assert_eq!(left.anchor, right.anchor);
        assert_eq!(left.text, right.text);
        let left_location = left.page_location.unwrap();
        let right_location = right.page_location.unwrap();
        assert_eq!(left_location.page, right_location.page);
        assert!((left_location.point_pt.0 - right_location.point_pt.0).abs() < 1e-3);
        assert!((left_location.point_pt.1 - right_location.point_pt.1).abs() < 1e-3);
    }
    let html_positions = html_compiled.document.label_positions();
    let json_positions = json_compiled.document.label_positions();
    assert_eq!(html_positions.len(), json_positions.len());
    for (left, right) in html_positions.iter().zip(&json_positions) {
        assert_eq!(left.label, right.label);
        assert_eq!(left.page, right.page);
        assert!((left.point.0 - right.point.0).abs() < 1e-3);
        assert!((left.point.1 - right.point.1).abs() < 1e-3);
    }
}

#[test]
fn missing_glyph_names_the_font_codepoint_and_owner() {
    let _guard = lock();
    let html = fs::read_to_string(fixture_root().join("chapter.html")).unwrap();
    let mutated = html.replacen("河岸上有一块", "河岸上有一块\u{E000}", 1);
    assert_ne!(html, mutated);
    let document = parse_chapter(mutated.as_bytes(), InputFormat::HtmlFragment).unwrap();
    let target = document
        .walk()
        .find(|node| {
            node.kind() == ChapterNodeKind::Paragraph
                && node
                    .as_paragraph()
                    .unwrap()
                    .logical_text()
                    .text
                    .contains('\u{E000}')
        })
        .unwrap()
        .id()
        .clone();
    let before = staging_entries();
    let error = compile_chapter_print(
        &document,
        &fixture_root(),
        &font_dir(),
        &print_theme(),
        &LayoutProfile::print_one_column(),
        AssetLimits::default(),
    )
    .err()
    .expect("missing glyph must be rejected");
    assert!(error.contains("InkFacet Chapter"), "{error}");
    assert!(error.contains("U+E000"), "{error}");
    assert!(error.contains("paragraph"), "{error}");
    assert!(error.contains("07"), "{error}");
    assert!(error.contains(target.as_str()), "{error}");
    assert_eq!(staging_entries(), before);
}

#[test]
fn unreadable_part_geometry_names_the_group_part_and_path() {
    let _guard = lock();
    let loaded = load_fixture(ChapterFormat::ChapterHtml);
    let (table, path) = loaded
        .document
        .walk()
        .filter(|node| node.kind() == ChapterNodeKind::ImageTable)
        .map(|node| {
            let table = node.as_image_table().unwrap();
            (table.id().clone(), table.parts()[0].path().clone())
        })
        .next()
        .unwrap();
    let profile = LayoutProfile::Print {
        paper_width_pt: 150.0,
        paper_height_pt: PAGE_HEIGHT_PT,
        margin_pt: MARGIN_PT,
        columns: 2,
    };
    let before = staging_entries();
    let error = compile_chapter_print(
        &loaded.document,
        &fixture_root(),
        &font_dir(),
        &print_theme(),
        &profile,
        AssetLimits::default(),
    )
    .err()
    .expect("unreadable geometry must be rejected");
    assert!(error.contains(table.as_str()), "{error}");
    assert!(error.contains("part 1"), "{error}");
    assert!(error.contains("tables/a.png"), "{error}");
    assert!(error.contains(path.as_str()), "{error}");
    assert!(error.contains("48pt x 32pt"), "{error}");
    assert_eq!(staging_entries(), before);
}

#[test]
fn input_budget_is_shared_with_font_files_and_staging_is_cleaned() {
    let _guard = lock();
    let loaded = load_fixture(ChapterFormat::ChapterHtml);
    let before = staging_entries();
    let limits = AssetLimits {
        max_input_bytes: 5_000,
        ..AssetLimits::default()
    };
    let error = compile_chapter_print(
        &loaded.document,
        &fixture_root(),
        &font_dir(),
        &print_theme(),
        &LayoutProfile::print_one_column(),
        limits,
    )
    .err()
    .expect("font files must exceed the remaining input budget");
    assert!(error.contains("bytes"), "{error}");
    assert!(error.contains("remaining"), "{error}");
    assert_eq!(staging_entries(), before);
}

#[test]
fn both_public_recipe_entry_points_compile_real_inputs_and_charge_actual_bytes() {
    use inkfacet_content::{BuiltinVersion, parse, resolve_builtin};
    use inkfacet_edition_input::{compile_chapter_recipe_print, compile_document_recipe_print};
    let _guard = lock();
    let chapter = load_fixture(ChapterFormat::ChapterHtml);
    let expected_fonts = fs::metadata(font_dir().join("InkFacetChapter.otf"))
        .unwrap()
        .len();
    let assets_bytes: u64 = TABLE_PARTS
        .iter()
        .map(|(_, path, _)| fs::metadata(fixture_root().join(path)).unwrap().len())
        .sum();
    let decoded_rgba: usize = TABLE_PARTS
        .iter()
        .map(|(_, _, (w, h))| *w as usize * *h as usize * 4)
        .sum();
    for preset in [BuiltinVersion::ReadingV1, BuiltinVersion::CompactV1] {
        let recipe = resolve_builtin(preset).unwrap();
        let chapter_result = compile_chapter_recipe_print(
            &chapter.document,
            &fixture_root(),
            &font_dir(),
            &print_theme(),
            &recipe,
            AssetLimits::default(),
        )
        .unwrap();
        assert_eq!(
            chapter_result.budgets.input_bytes,
            expected_fonts + assets_bytes
        );
        assert_eq!(
            chapter_result.budgets.copied_resource_bytes,
            expected_fonts as usize + decoded_rgba
        );
        assert_eq!(
            chapter_result.budgets.temp_storage_bytes,
            chapter_result.edition.source.len() as u64 + expected_fonts + assets_bytes
        );
        assert!(
            chapter_result
                .located_layout()
                .nodes
                .iter()
                .all(|node| node.page_location.is_some())
        );
        let mut images = Vec::new();
        for page in 1..=chapter_result.document.pages() {
            let imported = chapter_result
                .document
                .import(page, ImportLimits::default())
                .unwrap();
            page_images(&imported.scene, page, &mut images);
        }
        assert_eq!(images.len(), TABLE_PARTS.len());
        for (image, (_, _, intrinsic)) in images.iter().zip(TABLE_PARTS) {
            assert_eq!(image.intrinsic, intrinsic);
            assert!(image.width >= 47.99 && image.height >= 31.99);
        }
        for source in [
            include_str!("../../../examples/edition/bridge.md"),
            include_str!("../../../examples/edition/chord-note.md"),
        ] {
            let doc = parse(source).unwrap();
            let result = compile_document_recipe_print(
                &doc,
                fixture_root().parent().unwrap(),
                &font_dir(),
                &print_theme(),
                &recipe,
                AssetLimits::default(),
            )
            .unwrap();
            let map = result.located_layout();
            assert_eq!(
                map.nodes.len(),
                doc.sections.len()
                    + doc
                        .sections
                        .iter()
                        .map(|section| section.blocks.len())
                        .sum::<usize>()
            );
            assert!(map.nodes.iter().all(|node| node.page_location.is_some()));
        }
    }
}

#[test]
fn repeated_caption_text_in_a_paragraph_is_not_an_extra_figure() {
    use inkfacet_content::{BuiltinVersion, resolve_builtin};
    use inkfacet_edition_input::compile_chapter_recipe_print;
    let _guard = lock();
    let html = include_str!("../../../examples/edition/chapter-html/chapter.html");
    let p = html.find("</p>").unwrap();
    let mut html = html.to_owned();
    html.insert_str(p, CAPTIONS[0]);
    let doc = parse_chapter(html.as_bytes(), InputFormat::HtmlFragment).unwrap();
    let compiled = compile_chapter_recipe_print(
        &doc,
        &fixture_root(),
        &font_dir(),
        &print_theme(),
        &resolve_builtin(BuiltinVersion::ReadingV1).unwrap(),
        AssetLimits::default(),
    )
    .unwrap();
    assert_eq!(compiled.located_layout().nodes.len(), 39);
}
