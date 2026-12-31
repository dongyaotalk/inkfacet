use inkfacet_content::{
    Block, BuiltinVersion, EditionKind, Inline, LayoutRecipe, RecipeField, RecipeId,
    ResolvedRecipe, StyleRole, Theme, TypstEdition, emit_recipe_typst, parse, resolve_builtin,
    resolve_recipe_with_defaults,
};
use inkfacet_import_typst::{Document, ImportLimits, Options, PageText, compile as compile_typst};
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::{Item, Region, Request};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const BRIDGE: &str = include_str!("../../../examples/edition/bridge.md");
const CHORD: &str = include_str!("../../../examples/edition/chord-note.md");
const MARK: &[u8] = include_bytes!("../../../examples/edition/mark.png");

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn print_theme() -> Theme {
    Theme {
        body_family: "InkFacet Chapter".to_string(),
        heading_family: "InkFacet Chapter".to_string(),
        ..Theme::default()
    }
}

fn try_compile_with(
    source: &str,
    assets: &[(&str, &[u8])],
) -> Result<Document, inkfacet_import_typst::Error> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let temp = std::env::temp_dir().join(format!(
        "inkfacet-recipe-print-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&temp).unwrap();
    fs::write(temp.join("main.typ"), source).unwrap();
    for (name, bytes) in assets {
        let target = temp.join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(target, bytes).unwrap();
    }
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

fn compile_with(source: &str, assets: &[(&str, &[u8])]) -> Document {
    let document = try_compile_with(source, assets).expect("recipe print compiles");
    assert!(
        document.warnings.is_empty(),
        "warnings: {:?}",
        document.warnings
    );
    document
}

fn compile_markdown(
    source: &str,
    recipe: &ResolvedRecipe,
    assets: &[(&str, &[u8])],
) -> (TypstEdition, Document) {
    let edition = emit_recipe_typst(&parse(source).unwrap(), &print_theme(), recipe).unwrap();
    let doc = compile_with(&edition.source, assets);
    (edition, doc)
}

fn reading() -> ResolvedRecipe {
    resolve_builtin(BuiltinVersion::ReadingV1).unwrap()
}

fn compact() -> ResolvedRecipe {
    resolve_builtin(BuiltinVersion::CompactV1).unwrap()
}

fn custom() -> ResolvedRecipe {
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

fn baseline_recipe(space_after_cem: i32) -> ResolvedRecipe {
    let recipe = LayoutRecipe::new(
        RecipeId::new("baseline").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::BodySizeCpt, 1200)
    .with(RecipeField::BodyFirstLineCem, 0)
    .with(RecipeField::BodySpaceAfterCem, space_after_cem)
    .with(RecipeField::PrintColumns, 1);
    resolve_recipe_with_defaults(&recipe).unwrap()
}

fn page_texts(doc: &Document) -> Vec<PageText> {
    (1..=doc.pages())
        .map(|page| doc.page_text(page).unwrap())
        .collect()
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

fn glyph_sizes(doc: &Document) -> BTreeSet<u32> {
    let mut sizes = BTreeSet::new();
    for page in 1..=doc.pages() {
        let imported = doc.import(page, ImportLimits::default()).unwrap();
        collect_sizes(&imported.scene.items, &mut sizes);
    }
    sizes
}

fn collect_sizes(items: &[Item], sizes: &mut BTreeSet<u32>) {
    for item in items {
        match item {
            Item::Group { items, .. } | Item::Clip(_, items) => collect_sizes(items, sizes),
            Item::Glyphs { size, .. } => {
                sizes.insert((*size * 100.0).round() as u32);
            }
            _ => {}
        }
    }
}

fn baselines_for(doc: &Document, needle: &str) -> Vec<(usize, f32)> {
    let mut out = Vec::new();
    for page in 1..=doc.pages() {
        let text = doc.page_text(page).unwrap();
        for cluster in text.clusters() {
            let Some(slice) = text.text().get(cluster.page_bytes.clone()) else {
                continue;
            };
            if slice == needle {
                out.push((page, cluster.baseline_start.1));
            }
        }
    }
    out.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.total_cmp(&right.1)));
    let mut unique: Vec<(usize, f32)> = Vec::new();
    for (page, y) in out {
        if let Some((last_page, last_y)) = unique.last_mut()
            && *last_page == page
            && (*last_y - y).abs() <= 0.01
        {
            continue;
        }
        unique.push((page, y));
    }
    unique
}

#[test]
fn recipe_role_sizes_and_zero_spacing_baselines_match_contract() {
    // Two single-line paragraphs with 12pt body, zero indent and zero added spacing.
    let source = "## 题 {#s1}\n\n圆 {#p1}\n\n圆 {#p2}\n";
    let zero = baseline_recipe(0);
    let (_edition, doc) = compile_markdown(source, &zero, &[]);
    let ys: Vec<f32> = baselines_for(&doc, "圆")
        .into_iter()
        .map(|(_, y)| y)
        .collect();
    assert_eq!(ys.len(), 2);
    let gap_zero = ys[1] - ys[0];

    // A wrapped paragraph uses the same 0.75em line leading as adjacent paragraphs.
    let wrapped = format!("## 题 {{#s1}}\n\n{} {{#p1}}\n", "圆".repeat(160));
    let (_wrapped_edition, wrapped_doc) = compile_markdown(&wrapped, &zero, &[]);
    let wrapped_ys: Vec<f32> = baselines_for(&wrapped_doc, "圆")
        .into_iter()
        .map(|(_, y)| y)
        .collect();
    assert!(wrapped_ys.len() > 2);
    let line_gap = wrapped_ys[1] - wrapped_ys[0];
    assert!(
        (gap_zero - line_gap).abs() <= 0.02,
        "adjacent paragraph gap {gap_zero} must match 0.75em line gap {line_gap}"
    );

    let forty = baseline_recipe(40);
    let (_edition, doc_forty) = compile_markdown(source, &forty, &[]);
    let ys_forty: Vec<f32> = baselines_for(&doc_forty, "圆")
        .into_iter()
        .map(|(_, y)| y)
        .collect();
    let gap_forty = ys_forty[1] - ys_forty[0];
    assert!(
        ((gap_forty - gap_zero) - 4.8).abs() <= 0.02,
        "0.4em added spacing must add 4.8pt, got {}",
        gap_forty - gap_zero
    );

    let sixty_five = baseline_recipe(65);
    let (_edition, doc_65) = compile_markdown(source, &sixty_five, &[]);
    let ys_65: Vec<f32> = baselines_for(&doc_65, "圆")
        .into_iter()
        .map(|(_, y)| y)
        .collect();
    let gap_65 = ys_65[1] - ys_65[0];
    assert_eq!(ys_65.len(), 2);
    for (scale, expected_40, expected_65) in [(1.25_f32, 6.0, 9.75), (2.0, 9.6, 15.6)] {
        let baseline_gaps_px: Vec<f32> = [&doc, &doc_forty, &doc_65]
            .iter()
            .map(|d| observed_circle_baseline_gap(d, scale))
            .collect();
        assert!(((baseline_gaps_px[1] - baseline_gaps_px[0]) - expected_40).abs() <= 0.04);
        assert!(((baseline_gaps_px[2] - baseline_gaps_px[0]) - expected_65).abs() <= 0.04);
        println!(
            "12pt body {scale}x actual baseline gaps (0,40,65 cem) in px: {baseline_gaps_px:?}"
        );
    }
    assert!(
        ((gap_65 - gap_zero) - 7.8).abs() <= 0.02,
        "0.65em added spacing must add 7.8pt, got {}",
        gap_65 - gap_zero
    );

    // Role glyph sizes: B/H/h2/h3/C/note follow the resolved recipe roles.
    let role_source = "## 题 {#s1}\n\n圆 {#p1}\n\n:::note {#n1}\n圆\n:::\n\n![图题](mark.png) {#f1}\n\n$$ x = 1 $$ {#eq1 alt=\"圆\"}\n";
    let role_recipe = custom();
    let (_edition, role_doc) = compile_markdown(role_source, &role_recipe, &[("mark.png", MARK)]);
    let sizes = glyph_sizes(&role_doc);
    let roles = role_recipe.roles();
    for role in [
        StyleRole::Body,
        StyleRole::Heading1,
        StyleRole::Caption,
        StyleRole::NoteBody,
        StyleRole::DisplayMathDescription,
    ] {
        let expected = roles.style(role).size_cpt;
        assert!(
            sizes.contains(&(expected as u32)),
            "missing role {role:?} glyph size {expected} in {sizes:?}"
        );
    }
    assert_eq!(roles.style(StyleRole::Heading1).size_cpt, 1800);
    assert_eq!(roles.style(StyleRole::Caption).size_cpt, 950);
    assert_eq!(roles.style(StyleRole::NoteBody).size_cpt, 938);
}

#[test]
fn markdown_bridge_and_chord_recipe_models_preserve_semantics() {
    let bridge = parse(BRIDGE).unwrap();
    let inline_math = bridge
        .sections
        .iter()
        .flat_map(|section| &section.blocks)
        .map(|block| match block {
            Block::Paragraph(p) => p
                .content
                .iter()
                .filter(|inline| matches!(inline, Inline::Math { .. }))
                .count(),
            Block::Note(n) => n
                .content
                .iter()
                .filter(|inline| matches!(inline, Inline::Math { .. }))
                .count(),
            _ => 0,
        })
        .sum::<usize>();
    let display_math = bridge
        .sections
        .iter()
        .flat_map(|section| &section.blocks)
        .filter(|block| matches!(block, Block::Formula(_)))
        .count();
    assert_eq!(inline_math, 18);
    assert_eq!(display_math, 5);

    for recipe in [reading(), compact(), custom()] {
        for columns in [1, 2] {
            let base = recipe.base();
            let mut authored = LayoutRecipe::new(RecipeId::new("bridge-test").unwrap(), base);
            for field in RecipeField::ALL {
                authored.set(
                    field,
                    Some(if field == RecipeField::PrintColumns {
                        columns
                    } else {
                        recipe.field(field).value
                    }),
                );
            }
            let tuned = resolve_recipe_with_defaults(&authored).unwrap();
            let edition = emit_recipe_typst(&bridge, &print_theme(), &tuned).unwrap();
            let doc = compile_with(&edition.source, &[]);
            assert_eq!(edition.layout.edition, EditionKind::PrintTypst);
            assert_eq!(
                edition.layout.nodes.len(),
                bridge.sections.len() + bridge.sections.iter().flat_map(|s| &s.blocks).count()
            );
            let positions = doc.label_positions();
            assert_eq!(positions.len(), edition.layout.nodes.len());
            let mut anchors = BTreeSet::new();
            for node in &edition.layout.nodes {
                assert!(anchors.insert(node.anchor.clone()));
                assert!(positions.iter().any(|p| p.label == node.anchor));
            }
            assert!(doc.pages() >= 1);
            if recipe.base() == BuiltinVersion::ReadingV1
                && recipe.field(RecipeField::BodySizeCpt).value == 1200
            {
                assert_four_regions(&doc);
            }
        }
    }

    let chord = parse(CHORD).unwrap();
    let note_count = chord
        .sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter(|b| matches!(b, Block::Note(_)))
        .count();
    let figure_count = chord
        .sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter(|b| matches!(b, Block::Figure(_)))
        .count();
    let repeated = chord
        .sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter(|b| matches!(b, Block::Paragraph(p) if p.content.iter().any(|i| matches!(i, Inline::Text { text, .. } if text.contains("先求半弦长，再求弦长。")))))
        .count();
    assert_eq!(note_count, 1);
    assert_eq!(figure_count, 1);
    assert_eq!(repeated, 2);
    for columns in [1, 2] {
        let recipe = if columns == 1 { reading() } else { compact() };
        let edition = emit_recipe_typst(&chord, &print_theme(), &recipe).unwrap();
        let doc = compile_with(&edition.source, &[("mark.png", MARK)]);
        let positions = doc.label_positions();
        assert_eq!(positions.len(), edition.layout.nodes.len());
        assert!(edition.source.contains("#link(<sec-chord>)"));
        assert!(edition.source.contains("#link(<sec-formula>)"));
        assert_four_regions(&doc);
        let repeated_ids: Vec<&str> = edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.text == "先求半弦长，再求弦长。")
            .map(|node| node.anchor.as_str())
            .collect();
        assert_eq!(repeated_ids.len(), 2);
        for id in repeated_ids {
            assert!(positions.iter().any(|p| p.label == id));
        }
        let texts = page_texts(&doc);
        let normalized: String = texts
            .iter()
            .map(|page| page.text())
            .collect::<String>()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert_eq!(normalized.matches("先求半弦长，再求弦长。").count(), 2);
        let sizes = glyph_sizes(&doc);
        assert!(sizes.contains(&(recipe.roles().style(StyleRole::NoteBody).size_cpt as u32)));
        assert!(sizes.contains(&(recipe.roles().style(StyleRole::Caption).size_cpt as u32)));
    }
}

// Baselines come from pinned Typst's text index, verified against visible ink.
fn observed_circle_baseline_gap(doc: &Document, scale: f32) -> f32 {
    let text = doc.page_text(1).unwrap();
    let page = doc.import(1, ImportLimits::default()).unwrap();
    let raster = PreparedPage::new(&page.scene)
        .unwrap()
        .render(Request {
            scale,
            ..Request::default()
        })
        .unwrap();
    let (w, h) = raster.size();
    let mut ys = Vec::new();
    for cluster in text.clusters() {
        if text.text().get(cluster.page_bytes.clone()) != Some("圆") {
            continue;
        }
        let bounds = cluster_bounds(cluster).unwrap();
        let min_x = (bounds.0 * scale).floor().max(0.) as u32;
        let min_y = (bounds.1 * scale).floor().max(0.) as u32;
        let max_x = ((bounds.2 * scale).ceil() as u32).min(w);
        let max_y = ((bounds.3 * scale).ceil() as u32).min(h);
        assert!(
            (min_y..max_y).any(|y| (min_x..max_x).any(|x| {
                let i = ((y * w + x) * 4) as usize;
                raster.pixels()[i..i + 3].iter().any(|b| *b < 220)
            })),
            "glyph must be visible in its indexed bounds"
        );
        ys.push(cluster.baseline_start.1 * scale);
    }
    assert_eq!(ys.len(), 2);
    ys.sort_by(f32::total_cmp);
    ys[1] - ys[0]
}

fn assert_four_regions(doc: &Document) {
    for page_number in 1..=doc.pages() {
        let page = doc.import(page_number, ImportLimits::default()).unwrap();
        let prepared = PreparedPage::new(&page.scene).unwrap();
        for scale in [1.25_f32, 2.0] {
            let full = prepared
                .render(Request {
                    scale,
                    ..Request::default()
                })
                .unwrap();
            let (w, h) = full.size();
            let (cut_x, cut_y) = (w / 3 + 7, h * 61 / 100 + 3);
            let regions = [
                (0, 0, cut_x, cut_y),
                (cut_x, 0, w - cut_x, cut_y),
                (0, cut_y, cut_x, h - cut_y),
                (cut_x, cut_y, w - cut_x, h - cut_y),
            ];
            let mut combined = vec![0; full.pixels().len()];
            for (x, y, width, height) in regions {
                let part = prepared
                    .render(Request {
                        scale,
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..Request::default()
                    })
                    .unwrap();
                assert_eq!(part.size(), (width, height));
                for row in 0..height {
                    let start = (((y + row) * w + x) * 4) as usize;
                    let src = (row * width * 4) as usize;
                    let bytes = (width * 4) as usize;
                    combined[start..start + bytes]
                        .copy_from_slice(&part.pixels()[src..src + bytes]);
                }
            }
            assert_eq!(
                combined,
                full.pixels(),
                "page {page_number} {scale}x four regions"
            );
        }
    }
}

#[test]
fn font_family_names_are_escaped_in_generated_typst() {
    let theme = Theme {
        body_family: r#"body "name" \ #panic("no")"#.to_owned(),
        heading_family: r#"heading "name" \ "#.to_owned(),
        formula_family: r#"math "name" \ "#.to_owned(),
        ..Theme::default()
    };
    let doc = parse("## 题 {#s1}\n\n圆 {#p1}\n").unwrap();
    let source = emit_recipe_typst(&doc, &theme, &reading()).unwrap().source;
    assert!(source.contains(r#"font: "body \"name\" \\ #panic(\"no\")""#));
    assert!(source.contains(r#"font: "heading \"name\" \\ ""#));
    assert!(source.contains(r#"font: "math \"name\" \\ ""#));
}

fn narrow_recipe() -> ResolvedRecipe {
    let authored = LayoutRecipe::new(
        RecipeId::new("narrow-formula-test").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::PrintPageWidthCpt, 15_000)
    .with(RecipeField::PrintPageHeightCpt, 22_000)
    .with(RecipeField::PrintMarginCpt, 1_000)
    .with(RecipeField::PrintColumns, 2)
    .with(RecipeField::BodyFirstLineCem, 0)
    .with(RecipeField::BodySpaceAfterCem, 0);
    resolve_recipe_with_defaults(&authored).unwrap()
}

#[test]
fn real_column_measurement_selects_legal_relation_breaks_or_rejects_node() {
    let source = "## 题 {#s1}\n\n$$ 1 = 1 = 1 = 1 = 1 = 1 $$ {#eq1 alt=\"相等\"}\n";
    let (_, wide) = compile_markdown(source, &reading(), &[]);
    let (_, narrow) = compile_markdown(source, &narrow_recipe(), &[]);
    // The wide page is the same expression without breaks. In the narrow
    // recipe, the six operands must survive on multiple distinct baselines.
    assert_eq!(baselines_for(&wide, "1").len(), 1);
    assert!(
        baselines_for(&narrow, "1").len() > 1,
        "formula should wrap at relation boundaries"
    );
    let column_ranges = [(10.0_f32, 72.4_f32), (77.6, 140.)];
    let mut operand_count = 0;
    let mut relation_count = 0;
    for page in page_texts(&narrow) {
        for cluster in page.clusters() {
            let slice = page.text().get(cluster.page_bytes.clone()).unwrap_or("");
            if !matches!(slice, "1" | "=") {
                continue;
            }
            if slice == "1" {
                operand_count += 1;
            } else {
                relation_count += 1;
            }
            let (x1, _, x2, _) = cluster_bounds(cluster).unwrap();
            assert!(
                column_ranges
                    .iter()
                    .any(|(left, right)| x1 >= *left - 0.5 && x2 <= *right + 0.5),
                "formula cluster {slice:?} crosses a real column at {x1}..{x2}"
            );
        }
    }
    assert_eq!(operand_count, 6);
    assert_eq!(relation_count, 5);

    // An unbreakable number cannot be split by inserting a relation. Verify
    // compile failure rather than a clipped, scaled or omitted result.
    let long = "## 题 {#s1}\n\n$$ 12345678901234567890 $$ {#too-wide alt=\"数\"}\n";
    let emitted =
        emit_recipe_typst(&parse(long).unwrap(), &print_theme(), &narrow_recipe()).unwrap();
    let Err(error) = try_compile_with(&emitted.source, &[]) else {
        panic!("an unbreakable number wider than the real measure must fail");
    };
    let text = error.to_string();
    assert!(
        text.contains("too-wide") && text.contains("required width") && text.contains("available"),
        "{text}"
    );
}

#[test]
fn narrow_footnote_ink_does_not_collide_with_same_column_body() {
    let source = format!(
        "## 题 {{#s1}}\n\n{} {{#p1}}\n\n:::note {{#n1}}\n{}\n:::\n\n{} {{#p2}}\n",
        "圆".repeat(36),
        "弦".repeat(18),
        "圆".repeat(24)
    );
    let (_, doc) = compile_markdown(&source, &narrow_recipe(), &[]);
    let mut compared_columns = 0;
    let mut notes = 0;
    for page in page_texts(&doc) {
        let mut body_bottom: [Option<f32>; 2] = [None, None];
        let mut note_top: [Option<f32>; 2] = [None, None];
        for cluster in page.clusters() {
            let slice = page.text().get(cluster.page_bytes.clone()).unwrap_or("");
            let Some(ink) = cluster.ink else {
                continue;
            };
            let column = usize::from(ink.min.0 >= 75.0);
            if slice == "圆" {
                let max_y = ink.max.1;
                body_bottom[column] = Some(body_bottom[column].map_or(max_y, |y| y.max(max_y)));
            } else if slice == "弦" {
                notes += 1;
                let min_y = ink.min.1;
                note_top[column] = Some(note_top[column].map_or(min_y, |y| y.min(min_y)));
            }
        }
        for (body, note) in body_bottom.into_iter().zip(note_top) {
            if let (Some(bottom), Some(top)) = (body, note) {
                compared_columns += 1;
                assert!(
                    bottom <= top,
                    "body ink bottom {bottom} overlaps footnote ink top {top}"
                );
            }
        }
    }
    assert_eq!(notes, 18, "note text must not disappear");
    assert!(
        compared_columns > 0,
        "fixture must exercise a shared body/footnote column"
    );
}
