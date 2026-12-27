use inkfacet_content::{
    BinaryOp, Block, Bookmark, Document, EditionKind, FormulaExpr, Inline, LayoutProfile,
    TextRange, Theme, emit_html, emit_typst, parse,
};
use inkfacet_import_typst::{ImportLimits, Imported, Options, compile};
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::{Item, Request};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const BRIDGE: &str = include_str!("../../../examples/edition/bridge.md");

const SECTION_TITLES: [(&str, &str); 6] = [
    ("sec-mark", "一 · 留下可以复查的记号"),
    ("sec-center", "二 · 把看不见的圆心放回图中"),
    ("sec-board", "三 · 在木板上交叉检验"),
    ("sec-short", "四 · 弦取得太短会怎样"),
    ("sec-readings", "五 · 让每个读数都有位置"),
    ("sec-handoff", "六 · 把结论交给下一组"),
];

const BLOCK_COUNTS: [usize; 6] = [4, 6, 5, 5, 5, 4];

const INLINE_EXPECTATIONS: [(&str, &str); 18] = [
    ("L", "L"),
    ("h", "h"),
    ("A", "A"),
    ("B", "B"),
    ("M", "M"),
    ("P", "P"),
    ("M", "M"),
    ("O", "O"),
    ("r", "r"),
    ("r-h", "r 减 h"),
    ("points(O, M, B)", "点 O、点 M、点 B"),
    ("x", "x"),
    ("y", "y"),
    ("e", "e"),
    ("0 < e < h", "0 小于 e 小于 h"),
    ("i", "i"),
    ("x_i", "x_i"),
    ("y_i", "y_i"),
];

const DISPLAY_SOURCES: [(&str, &str); 5] = [
    ("eq-pythagoras", "(r-h)^2 + (L/2)^2 = r^2"),
    (
        "eq-radius-forms",
        "r = frac((L/2)^2 + h^2, 2 * h) = frac(L^2, 8 * h) + frac(h, 2)",
    ),
    (
        "eq-height",
        "apply(y, x) = sqrt(r^2 - x^2) - sqrt(r^2 - (L/2)^2)",
    ),
    (
        "eq-error",
        "apply(r, h + e) - apply(r, h) = frac(e, 2) - frac(L^2 * e, 8 * h * (h + e))",
    ),
    (
        "eq-rmse",
        "E = sqrt(frac(1, n) * sum(i, 1, n, (y_i - apply(y, x_i))^2))",
    ),
];

const ONE_COLUMN_PAGES: [&[&str]; 5] = [
    &[
        "sec-mark",
        "p-question",
        "p-chord-arc",
        "p-measure",
        "p-taut",
        "sec-center",
        "p-construction",
        "p-triangle",
    ],
    &[
        "eq-pythagoras",
        "p-simplify",
        "eq-radius-forms",
        "p-forms",
        "sec-board",
        "p-measurement",
        "p-height",
        "eq-height",
    ],
    &[
        "p-heights",
        "p-left",
        "sec-short",
        "p-error",
        "p-recompute",
        "eq-error",
        "p-monotone",
        "p-range",
    ],
    &[
        "sec-readings",
        "p-samples",
        "p-rmse",
        "eq-rmse",
        "p-rmse-limit",
        "p-plot",
        "sec-handoff",
        "p-next-day",
    ],
    &["p-limit", "p-record", "p-exercise"],
];

const TWO_COLUMN_PAGES: [&[&str]; 4] = [
    &[
        "sec-mark",
        "p-question",
        "p-chord-arc",
        "p-measure",
        "p-taut",
        "sec-center",
        "p-construction",
        "p-triangle",
        "eq-pythagoras",
    ],
    &[
        "p-simplify",
        "eq-radius-forms",
        "p-forms",
        "sec-board",
        "p-measurement",
        "p-height",
        "eq-height",
        "p-heights",
        "p-left",
    ],
    &[
        "sec-short",
        "p-error",
        "p-recompute",
        "eq-error",
        "p-monotone",
        "p-range",
        "sec-readings",
        "p-samples",
        "p-rmse",
    ],
    &[
        "eq-rmse",
        "p-rmse-limit",
        "p-plot",
        "sec-handoff",
        "p-next-day",
        "p-limit",
        "p-record",
        "p-exercise",
    ],
];

const PAGE_WIDTH: f32 = 420.0;
const PAGE_HEIGHT: f32 = 595.0;
const PAGE_MARGIN: f32 = 36.0;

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
            "inkfacet-content-bridge-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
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

type CompiledPages = (usize, Vec<(String, usize, (f32, f32))>, Vec<Imported>);

fn compile_pages(label: &str, source: &str) -> CompiledPages {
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
    let pages = document.pages();
    let labels = document
        .label_positions()
        .into_iter()
        .map(|position| (position.label, position.page, position.point))
        .collect::<Vec<_>>();
    let mut imported = Vec::with_capacity(pages);
    for physical in 1..=pages {
        imported.push(
            document
                .import(physical, ImportLimits::default())
                .unwrap_or_else(|error| panic!("{label} page {physical}: {error}")),
        );
    }
    (pages, labels, imported)
}

fn pages_to_labels(labels: &[(String, usize, (f32, f32))], pages: usize) -> Vec<Vec<String>> {
    let mut grouped: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (label, page, _) in labels {
        grouped.entry(*page).or_default().push(label.clone());
    }
    (1..=pages)
        .map(|page| grouped.remove(&page).unwrap_or_default())
        .collect()
}

fn form_postscript_name(bytes: &[u8]) -> Option<String> {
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

fn font_names(imported: &Imported) -> BTreeSet<String> {
    imported
        .scene
        .fonts
        .iter()
        .map(|font| {
            form_postscript_name(&font.bytes).expect("embedded font must have a PostScript name")
        })
        .collect()
}

fn font_index(imported: &Imported, name: &str) -> Option<usize> {
    imported
        .scene
        .fonts
        .iter()
        .position(|font| form_postscript_name(&font.bytes).as_deref() == Some(name))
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

fn collect_glyphs(items: &[Item], transform: [f32; 6], points: &mut Vec<(usize, (f32, f32))>) {
    for item in items {
        match item {
            Item::Group {
                transform: local,
                items,
            } => collect_glyphs(items, compose_affine(transform, local.0), points),
            Item::Clip(_, items) => collect_glyphs(items, transform, points),
            Item::Glyphs { font, glyphs, .. } => {
                points.extend(
                    glyphs
                        .iter()
                        .map(|glyph| (*font, map_point(transform, glyph.baseline))),
                );
            }
            _ => {}
        }
    }
}

fn glyph_points(imported: &Imported) -> Vec<(usize, (f32, f32))> {
    let mut points = Vec::new();
    collect_glyphs(
        &imported.scene.items,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        &mut points,
    );
    points
}

fn baselines_for(points: &[(usize, (f32, f32))], font: usize) -> Vec<(f32, f32)> {
    points
        .iter()
        .filter(|(index, _)| *index == font)
        .map(|(_, point)| *point)
        .collect()
}

fn is_white(pixel: &[u8; 4]) -> bool {
    *pixel == [255, 255, 255, 255]
}

#[test]
fn bridge_fixture_preserves_the_complete_lesson_and_unique_ids() {
    let document = parse(BRIDGE).expect("bridge fixture parses");
    assert_eq!(document.sections.len(), SECTION_TITLES.len());
    let mut ids = HashSet::new();
    for (section, (expected_id, expected_title)) in document.sections.iter().zip(SECTION_TITLES) {
        assert_eq!(section.id.as_str(), expected_id);
        assert_eq!(section.title, expected_title);
        assert!(ids.insert(section.id.as_str().to_string()));
        for block in &section.blocks {
            assert!(
                ids.insert(block.id().as_str().to_string()),
                "duplicate ID {}",
                block.id()
            );
        }
    }
    assert_eq!(ids.len(), 35);
    assert_eq!(
        document
            .sections
            .iter()
            .map(|section| section.blocks.len())
            .collect::<Vec<_>>(),
        BLOCK_COUNTS
    );

    let mut inline = Vec::new();
    let mut paragraph_count = 0usize;
    let mut display = Vec::new();
    for section in &document.sections {
        for block in &section.blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    paragraph_count += 1;
                    for item in &paragraph.content {
                        if let Inline::Math {
                            source,
                            alt,
                            expr,
                            span,
                        } = item
                        {
                            assert_eq!(
                                span.slice(BRIDGE),
                                Some(format!("${source}$").as_str()),
                                "exact inline math UTF-8 span"
                            );
                            inline.push((source.clone(), alt.clone(), expr.clone()));
                        }
                    }
                }
                Block::Formula(formula) => {
                    let declared = format!(
                        "$$ {} $$ {{#{} alt=\"{}\"}}",
                        formula.source, formula.id, formula.alt
                    );
                    assert_eq!(
                        formula.span.slice(BRIDGE),
                        Some(declared.as_str()),
                        "exact display formula declaration span for {}",
                        formula.id
                    );
                    assert!(!formula.alt.trim().is_empty());
                    display.push((
                        formula.id.as_str().to_string(),
                        formula.source.clone(),
                        formula.alt.clone(),
                        formula.expr.clone(),
                    ));
                }
                Block::Note(_) | Block::Figure(_) => {
                    panic!("the original bridge lesson has no notes or figures")
                }
            }
        }
    }
    assert_eq!(paragraph_count, 24);
    assert_eq!(inline.len(), 18);
    assert_eq!(display.len(), 5);
    for ((expected_source, expected_alt), (source, alt, expr)) in
        INLINE_EXPECTATIONS.into_iter().zip(&inline)
    {
        assert_eq!(source.as_str(), expected_source);
        assert_eq!(alt.as_str(), expected_alt);
        if expected_source == "r-h" {
            assert!(matches!(
                expr,
                FormulaExpr::Binary {
                    op: BinaryOp::Subtract,
                    ..
                }
            ));
        }
        if expected_source == "points(O, M, B)" {
            assert_eq!(
                expr,
                &FormulaExpr::Points(vec!["O".into(), "M".into(), "B".into()])
            );
        }
        if expected_source == "0 < e < h" {
            assert!(matches!(
                expr,
                FormulaExpr::RelationChain { terms, relations }
                    if terms.len() == 3 && relations == &[BinaryOp::Less, BinaryOp::Less]
            ));
        }
    }
    assert_eq!(
        display
            .iter()
            .map(|(id, source, _, _)| (id.as_str(), source.as_str()))
            .collect::<Vec<_>>(),
        DISPLAY_SOURCES.to_vec()
    );
    for (id, _, _, expr) in &display {
        assert_eq!(expr, &formula_by_id(&document, id));
    }
}

fn formula_by_id(document: &Document, id: &str) -> FormulaExpr {
    for section in &document.sections {
        for block in &section.blocks {
            if let Block::Formula(formula) = block
                && formula.id.as_str() == id
            {
                return formula.expr.clone();
            }
        }
    }
    panic!("missing formula {id}");
}

fn row_has_ink(
    pixels: &[[u8; 4]],
    width: usize,
    baseline: f32,
    scale: f32,
    left: usize,
    right: usize,
) -> bool {
    let row = (baseline * scale) as usize;
    let start = row.saturating_sub((5.0 * scale) as usize);
    let end = (row + (2.0 * scale) as usize).min(pixels.len() / width - 1);
    ((start * width)..=((end + 1) * width - 1))
        .step_by(width)
        .any(|row_start| {
            pixels[row_start + left..row_start + right]
                .iter()
                .any(|pixel| !is_white(pixel))
        })
}

#[test]
fn bridge_math_ast_has_the_required_structures() {
    let document = parse(BRIDGE).unwrap();
    let pythagoras = formula_by_id(&document, "eq-pythagoras");
    let FormulaExpr::Binary {
        op: BinaryOp::Equal,
        left,
        right,
    } = &pythagoras
    else {
        panic!("Pythagoras relation");
    };
    assert!(matches!(
        left.as_ref(),
        FormulaExpr::Binary {
            op: BinaryOp::Add,
            ..
        }
    ));
    assert!(matches!(
        right.as_ref(),
        FormulaExpr::Script { base, sup: Some(sup), .. }
            if matches!(base.as_ref(), FormulaExpr::Identifier(name) if name == "r")
                && matches!(sup.as_ref(), FormulaExpr::Number(value) if value == "2")
    ));

    let radius = formula_by_id(&document, "eq-radius-forms");
    let FormulaExpr::RelationChain { terms, relations } = &radius else {
        panic!("radius chain");
    };
    assert_eq!(terms.len(), 3);
    assert_eq!(relations, &[BinaryOp::Equal, BinaryOp::Equal]);
    assert!(matches!(
        &terms[1],
        FormulaExpr::Fraction { denominator, .. }
            if matches!(denominator.as_ref(), FormulaExpr::Binary { op: BinaryOp::Multiply, .. })
    ));
    assert!(matches!(
        &terms[2],
        FormulaExpr::Binary {
            op: BinaryOp::Add,
            ..
        }
    ));

    let height = formula_by_id(&document, "eq-height");
    let FormulaExpr::Binary {
        op: BinaryOp::Equal,
        left,
        right,
    } = &height
    else {
        panic!("height relation");
    };
    assert_eq!(
        left.as_ref(),
        &FormulaExpr::Apply {
            function: "y".into(),
            argument: Box::new(FormulaExpr::Identifier("x".into())),
        }
    );
    let FormulaExpr::Binary {
        op: BinaryOp::Subtract,
        left: first_root,
        right: second_root,
    } = right.as_ref()
    else {
        panic!("two radicals subtracted");
    };
    assert!(matches!(first_root.as_ref(), FormulaExpr::Sqrt(_)));
    assert!(matches!(second_root.as_ref(), FormulaExpr::Sqrt(_)));

    let error = formula_by_id(&document, "eq-error");
    let FormulaExpr::Binary {
        op: BinaryOp::Equal,
        left,
        right,
    } = &error
    else {
        panic!("error relation");
    };
    assert!(matches!(
        left.as_ref(),
        FormulaExpr::Binary {
            op: BinaryOp::Subtract,
            left,
            right,
        } if matches!(left.as_ref(), FormulaExpr::Apply { function, .. } if function == "r")
            && matches!(right.as_ref(), FormulaExpr::Apply { function, .. } if function == "r")
    ));
    let FormulaExpr::Binary {
        op: BinaryOp::Subtract,
        left: first_fraction,
        right: second_fraction,
    } = right.as_ref()
    else {
        panic!("error difference");
    };
    assert!(matches!(
        first_fraction.as_ref(),
        FormulaExpr::Fraction { .. }
    ));
    assert!(matches!(
        second_fraction.as_ref(),
        FormulaExpr::Fraction { denominator, .. }
            if matches!(denominator.as_ref(), FormulaExpr::Binary { op: BinaryOp::Multiply, .. })
    ));

    let rmse = formula_by_id(&document, "eq-rmse");
    let FormulaExpr::Binary {
        op: BinaryOp::Equal,
        left,
        right,
    } = &rmse
    else {
        panic!("RMSE relation");
    };
    assert_eq!(left.as_ref(), &FormulaExpr::Identifier("E".into()));
    let FormulaExpr::Sqrt(radical) = right.as_ref() else {
        panic!("RMSE square root");
    };
    let FormulaExpr::Binary {
        op: BinaryOp::Multiply,
        left: factor,
        right: sum,
    } = radical.as_ref()
    else {
        panic!("mean times sum");
    };
    assert!(matches!(factor.as_ref(), FormulaExpr::Fraction { .. }));
    let FormulaExpr::Sum {
        index,
        lower,
        upper,
        body,
    } = sum.as_ref()
    else {
        panic!("bounded sum");
    };
    assert_eq!(index, "i");
    assert!(matches!(lower.as_ref(), FormulaExpr::Number(value) if value == "1"));
    assert!(matches!(upper.as_ref(), FormulaExpr::Identifier(value) if value == "n"));
    assert!(matches!(
        body.as_ref(),
        FormulaExpr::Script { base, sup: Some(sup), .. }
            if matches!(base.as_ref(), FormulaExpr::Group { .. })
                && matches!(sup.as_ref(), FormulaExpr::Number(value) if value == "2")
    ));
}

fn eval(expr: &FormulaExpr, vars: &HashMap<String, f64>, xs: &[f64], ys: &[f64]) -> f64 {
    match expr {
        FormulaExpr::Number(value) => value.parse().unwrap(),
        FormulaExpr::Identifier(name) => *vars
            .get(name)
            .unwrap_or_else(|| panic!("unbound variable {name}")),
        FormulaExpr::Unary { op, operand } => {
            let value = eval(operand, vars, xs, ys);
            match op {
                inkfacet_content::UnaryOp::Plus => value,
                inkfacet_content::UnaryOp::Minus => -value,
            }
        }
        FormulaExpr::Binary { op, left, right } => {
            let left = eval(left, vars, xs, ys);
            let right = eval(right, vars, xs, ys);
            match op {
                BinaryOp::Add => left + right,
                BinaryOp::Subtract => left - right,
                BinaryOp::Multiply => left * right,
                BinaryOp::Divide => left / right,
                BinaryOp::Equal => f64::from((left - right).abs() < 1e-9),
                BinaryOp::Less => f64::from(left < right),
                BinaryOp::Greater => f64::from(left > right),
                BinaryOp::LessEqual => f64::from(left <= right),
                BinaryOp::GreaterEqual => f64::from(left >= right),
            }
        }
        FormulaExpr::RelationChain { terms, relations } => {
            let values = terms
                .iter()
                .map(|term| eval(term, vars, xs, ys))
                .collect::<Vec<_>>();
            let holds = relations.iter().enumerate().all(|(index, relation)| {
                let left = values[index];
                let right = values[index + 1];
                match relation {
                    BinaryOp::Equal => (left - right).abs() < 1e-9,
                    BinaryOp::Less => left < right,
                    BinaryOp::Greater => left > right,
                    BinaryOp::LessEqual => left <= right,
                    BinaryOp::GreaterEqual => left >= right,
                    _ => panic!("non-relation inside chain"),
                }
            });
            f64::from(holds)
        }
        FormulaExpr::Group { expr, .. } => eval(expr, vars, xs, ys),
        FormulaExpr::Sqrt(expr) => eval(expr, vars, xs, ys).sqrt(),
        FormulaExpr::Script { base, sub, sup } => {
            if let Some(sub) = sub {
                let (FormulaExpr::Identifier(base_name), FormulaExpr::Identifier(index_name)) =
                    (base.as_ref(), sub.as_ref())
                else {
                    panic!("unsupported script");
                };
                if index_name != "i" {
                    panic!("unsupported script");
                }
                let index = vars["i"] as usize;
                let slot = index - 1;
                return match base_name.as_str() {
                    "x" => xs[slot],
                    "y" => ys[slot],
                    _ => panic!("unsupported subscript {base_name}"),
                };
            }
            let base = eval(base, vars, xs, ys);
            let exponent = eval(sup.as_ref().expect("superscript"), vars, xs, ys);
            base.powf(exponent)
        }
        FormulaExpr::Fraction {
            numerator,
            denominator,
        } => eval(numerator, vars, xs, ys) / eval(denominator, vars, xs, ys),
        FormulaExpr::Apply { function, argument } => {
            let argument = eval(argument, vars, xs, ys);
            let l = vars["L"];
            let radius_at = |h: f64| ((l / 2.0).powi(2) + h * h) / (2.0 * h);
            match function.as_str() {
                "r" => radius_at(argument),
                "y" => {
                    let r = vars["r"];
                    (r * r - argument * argument).sqrt() - (r * r - (l / 2.0).powi(2)).sqrt()
                }
                _ => panic!("unsupported application {function}"),
            }
        }
        FormulaExpr::Sum {
            index,
            lower,
            upper,
            body,
        } => {
            let lower = eval(lower, vars, xs, ys) as i64;
            let upper = eval(upper, vars, xs, ys) as i64;
            let mut total = 0.0;
            for value in lower..=upper {
                let mut inner = vars.clone();
                inner.insert(index.clone(), value as f64);
                total += eval(body, &inner, xs, ys);
            }
            total
        }
        FormulaExpr::Function { .. } | FormulaExpr::Points(_) => {
            panic!("non-scalar formula in numeric evaluation")
        }
    }
}

fn holds(expr: &FormulaExpr, vars: &HashMap<String, f64>, xs: &[f64], ys: &[f64]) -> bool {
    (eval(expr, vars, xs, ys) - 1.0).abs() < 1e-9
}

#[test]
fn bridge_math_semantics_match_the_measured_values() {
    let document = parse(BRIDGE).unwrap();
    let l: f64 = 96.0;
    let h: f64 = 16.0;
    let radius_first = ((l / 2.0).powi(2) + h * h) / (2.0 * h);
    let radius_second = (l * l) / (8.0 * h) + h / 2.0;
    assert!((radius_first - 80.0).abs() < 1e-9);
    assert!((radius_second - 80.0).abs() < 1e-9);
    let height_at =
        |x: f64| (80.0f64 * 80.0 - x * x).sqrt() - (80.0f64 * 80.0 - (l / 2.0).powi(2)).sqrt();
    let y_at_30 = height_at(30.0);
    assert!((y_at_30 - 10.162).abs() < 0.0005);
    assert!((y_at_30 - 10.161984870956634).abs() < 1e-9);

    let mut base = HashMap::new();
    base.insert("L".to_string(), l);
    base.insert("h".to_string(), h);
    base.insert("r".to_string(), 80.0);

    assert!(holds(
        &formula_by_id(&document, "eq-pythagoras"),
        &base,
        &[],
        &[]
    ));
    assert!(holds(
        &formula_by_id(&document, "eq-radius-forms"),
        &base,
        &[],
        &[]
    ));
    let mut height_vars = base.clone();
    height_vars.insert("x".to_string(), 30.0);
    assert!(holds(
        &formula_by_id(&document, "eq-height"),
        &height_vars,
        &[],
        &[]
    ));

    let mut error_vars = base.clone();
    error_vars.insert("e".to_string(), 2.0);
    assert!(holds(
        &formula_by_id(&document, "eq-error"),
        &error_vars,
        &[],
        &[]
    ));
    let changed = ((l / 2.0).powi(2) + 18.0f64.powi(2)) / (2.0 * 18.0);
    assert!((changed - 73.0).abs() < 1e-9);
    assert!((changed - 80.0 - (-7.0)).abs() < 1e-9);

    let mut rmse_vars = base.clone();
    rmse_vars.insert("E".to_string(), 1.0);
    rmse_vars.insert("n".to_string(), 2.0);
    let xs = [30.0, 40.0];
    let ys = [height_at(30.0) + 1.0, height_at(40.0) - 1.0];
    assert!(holds(
        &formula_by_id(&document, "eq-rmse"),
        &rmse_vars,
        &xs,
        &ys
    ));
}

#[test]
fn original_bridge_reference_stays_five_pages() {
    let path = chapter_font_dir().join("chapter.typ");
    let document = compile(
        &path,
        &Options {
            font_dir: Some(chapter_font_dir()),
            ..Default::default()
        },
    )
    .expect("original Typst bridge chapter compiles");
    assert!(document.warnings.is_empty(), "{:?}", document.warnings);
    assert_eq!(document.pages(), 5);
}

#[test]
fn bridge_compiles_and_draws_all_pages_in_one_and_two_columns() {
    let document = parse(BRIDGE).unwrap();
    let theme = print_theme();
    for (label, profile, expected_pages, columns, has_math_last_page) in [
        (
            "single column",
            LayoutProfile::print_one_column(),
            ONE_COLUMN_PAGES.as_slice(),
            1usize,
            false,
        ),
        (
            "two columns",
            LayoutProfile::print_two_columns(),
            TWO_COLUMN_PAGES.as_slice(),
            2usize,
            true,
        ),
    ] {
        let edition = emit_typst(&document, &theme, &profile).expect(label);
        assert!(edition.source.contains(&format!("columns: {columns}")));
        let (pages, labels, imported) = compile_pages(label, &edition.source);
        let actual_pages = pages_to_labels(&labels, pages);
        assert_eq!(pages, expected_pages.len(), "{label} page count");
        let expected_strings = expected_pages
            .iter()
            .map(|page| page.iter().map(|id| (*id).to_string()).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        assert_eq!(actual_pages, expected_strings, "{label} pagination");
        assert_eq!(labels.len(), 35, "{label}: every anchor is recorded");
        assert_eq!(
            labels
                .iter()
                .map(|(id, _, _)| id.clone())
                .collect::<HashSet<_>>()
                .len(),
            35,
            "{label}: unique labels"
        );

        let page_lookup: BTreeMap<&str, (usize, (f32, f32))> = labels
            .iter()
            .map(|(id, page, point)| (id.as_str(), (*page, *point)))
            .collect();
        let formula_ids = [
            "eq-pythagoras",
            "eq-radius-forms",
            "eq-height",
            "eq-error",
            "eq-rmse",
        ];
        let mut formula_bands: BTreeMap<usize, Vec<(String, f32, f32)>> = BTreeMap::new();
        for formula_id in formula_ids {
            let (page, (_, top)) = page_lookup[formula_id];
            let next_top = labels
                .iter()
                .filter(|(_, label_page, (_, y))| *label_page == page && *y > top + 0.01)
                .map(|(_, _, (_, y))| *y)
                .fold(PAGE_HEIGHT - PAGE_MARGIN, f32::min);
            formula_bands
                .entry(page)
                .or_default()
                .push((formula_id.to_string(), top, next_top));
        }

        for (physical, page) in imported.iter().enumerate() {
            let page_number = physical + 1;
            assert_eq!(page.scene.size, (PAGE_WIDTH, PAGE_HEIGHT));
            let names = font_names(page);
            assert!(
                names.contains("InkFacetChapter-Regular"),
                "{label} page {page_number}: missing body face {names:?}"
            );
            let page_has_math = has_math_last_page || page_number != pages;
            if page_has_math {
                assert!(
                    names.contains("NewCMMath-Regular"),
                    "{label} page {page_number}: missing math face {names:?}"
                );
                assert_eq!(names.len(), 2, "{label} page {page_number}: {names:?}");
            } else {
                assert_eq!(
                    names,
                    BTreeSet::from(["InkFacetChapter-Regular".to_string()]),
                    "{label} page {page_number}: math-face must not leak onto text-only page"
                );
            }

            let points = glyph_points(page);
            assert!(!points.is_empty());
            for (font, (x, y)) in &points {
                assert!(
                    *x >= PAGE_MARGIN - 0.5 && *x <= PAGE_WIDTH - PAGE_MARGIN + 0.5,
                    "{label} page {page_number} font {font} overflows horizontally at x={x}"
                );
                assert!(
                    *y >= PAGE_MARGIN - 0.5 && *y <= PAGE_HEIGHT - PAGE_MARGIN + 0.5,
                    "{label} page {page_number} font {font} overflows vertically at y={y}"
                );
                if columns == 2 {
                    assert!(
                        !(*x > 204.0 && *x < 216.0),
                        "{label} page {page_number} font {font} enters the column gutter at x={x}"
                    );
                }
            }
            let body_index = font_index(page, "InkFacetChapter-Regular").expect("body face index");
            let body_points = baselines_for(&points, body_index);
            let body_lines = body_points
                .iter()
                .map(|(_, y)| (*y * 10.0).round() as i32)
                .collect::<BTreeSet<_>>();
            assert!(
                body_lines.len() >= 8,
                "{label} page {page_number}: too few body lines: {}",
                body_lines.len()
            );
            let math_index = font_index(page, "NewCMMath-Regular");
            let math_points = math_index
                .map(|index| baselines_for(&points, index))
                .unwrap_or_default();
            if page_has_math {
                assert!(
                    !math_points.is_empty(),
                    "{label} page {page_number}: math face drew nothing"
                );
            }
            if page_has_math && page_number == 1 {
                let aligned = math_points
                    .iter()
                    .filter(|(_, math_y)| {
                        body_points
                            .iter()
                            .any(|(_, body_y)| (*math_y - *body_y).abs() < 0.25)
                    })
                    .count();
                assert!(
                    aligned >= 4,
                    "{label} page 1: inline math not aligned with body baseline ({aligned})"
                );
            }
            if page_has_math && (page_number == 2 || page_number == 4) {
                let min_y = math_points
                    .iter()
                    .map(|(_, y)| *y)
                    .fold(f32::INFINITY, f32::min);
                let max_y = math_points
                    .iter()
                    .map(|(_, y)| *y)
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!(
                    max_y - min_y > 1.0,
                    "{label} page {page_number}: superscripts/subscripts did not move off the baseline"
                );
            }

            let prepared = PreparedPage::new(&page.scene).expect("prepared page");
            for (scale, expected_size) in [(1.25f32, (525u32, 744u32)), (2.0, (840, 1190))] {
                let raster = prepared
                    .render(Request {
                        scale,
                        ..Request::default()
                    })
                    .expect("render");
                assert_eq!(
                    raster.size(),
                    expected_size,
                    "{label} page {page_number} at {scale}x"
                );
                let width = raster.size().0 as usize;
                let height = raster.size().1 as usize;
                let pixels = raster.pixels().as_chunks::<4>().0;
                let ink = pixels.iter().filter(|pixel| !is_white(pixel)).count();
                assert!(
                    ink > 2000,
                    "{label} page {page_number} at {scale}x: too little ink ({ink})"
                );
                let left = ((20.0 * scale).floor() as usize).min(width - 1);
                let right = (((PAGE_WIDTH - 20.0) * scale).ceil() as usize).min(width - 1);
                let top = ((20.0 * scale).floor() as usize).min(height - 1);
                let bottom = (((PAGE_HEIGHT - 20.0) * scale).ceil() as usize).min(height - 1);
                let mut min_x = width;
                let mut max_x = 0usize;
                let mut min_y = height;
                let mut max_y = 0usize;
                for (row_index, row) in pixels.chunks(width).enumerate() {
                    for (column_index, pixel) in row.iter().enumerate() {
                        if !is_white(pixel) {
                            min_x = min_x.min(column_index);
                            max_x = max_x.max(column_index);
                            min_y = min_y.min(row_index);
                            max_y = max_y.max(row_index);
                        }
                    }
                }
                assert!(
                    min_x >= left && max_x <= right && min_y >= top && max_y <= bottom,
                    "{label} page {page_number} at {scale}x: ink bbox ({min_x},{min_y})..({max_x},{max_y}) outside safe page box ({left},{top})..({right},{bottom})"
                );
                if columns == 2 {
                    let gutter_start = (205.0 * scale).ceil() as usize;
                    let gutter_end = ((215.0 * scale).floor() as usize).min(width - 1);
                    for (row_index, row) in pixels.chunks(width).enumerate() {
                        assert!(
                            row[gutter_start..=gutter_end].iter().all(is_white),
                            "{label} page {page_number} at {scale}x: ink crosses the column gutter in row {row_index}"
                        );
                    }
                }
                if let Some(bands) = formula_bands.get(&page_number) {
                    for (formula_id, top_y, bottom_y) in bands {
                        let baselines = math_points
                            .iter()
                            .filter(|(_, y)| *y >= *top_y - 2.0 && *y < *bottom_y - 0.5)
                            .map(|(_, y)| *y)
                            .collect::<Vec<_>>();
                        assert!(
                            !baselines.is_empty(),
                            "{label} page {page_number}: {formula_id} has no math baselines in {top_y}..{bottom_y}"
                        );
                        assert!(
                            baselines.iter().any(|baseline| row_has_ink(
                                pixels, width, *baseline, scale, left, right,
                            )),
                            "{label} page {page_number} at {scale}x: {formula_id} did not draw ink"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn bridge_web_output_is_accessible_and_scales_without_changing_ids() {
    let document = parse(BRIDGE).unwrap();
    let base_theme = Theme::default();
    let large_theme = base_theme.scaled(1.5).expect("150% theme");
    let profile = LayoutProfile::web(720);
    let base = emit_html(&document, &base_theme, &profile).expect("100% Web");
    let large = emit_html(&document, &large_theme, &profile).expect("150% Web");
    assert_eq!(base.layout.edition, EditionKind::SemanticHtml);
    assert_eq!(base.layout.nodes, large.layout.nodes);
    assert_eq!(base.layout.profile, profile);
    assert!(
        base.layout
            .nodes
            .iter()
            .all(|node| node.page_location.is_none())
    );
    assert_eq!(base.source.matches("<math display=\"inline\"").count(), 18);
    assert_eq!(base.source.matches("<math display=\"block\"").count(), 5);
    assert_eq!(base.source.matches("<math ").count(), 23);
    assert!(!base.source.contains("<img"));
    assert!(!base.source.contains("<svg"));
    assert!(!base.source.contains("data:image"));
    assert!(!base.source.contains("apply("));
    assert!(!base.source.contains("sum("));
    assert!(!base.source.contains("points("));
    assert!(!base.source.contains("frac("));

    for (html, body_size, heading_size, note_size) in [
        (&base.source, "12pt", "20pt", "10pt"),
        (&large.source, "18pt", "30pt", "15pt"),
    ] {
        assert!(html.starts_with("<!doctype html>\n<html lang=\"zh-CN\">"));
        assert!(html.contains("max-width: 720px"));
        assert!(html.contains(&format!("font-size: {body_size}")));
        assert!(html.contains(&format!("font-size: {heading_size}")));
        assert!(html.contains(&format!("font-size: {note_size}")));
        assert!(html.contains(
            "math[display=\"inline\"] { font-family: \"New Computer Modern Math\", math; font-size: 1em;"
        ));
    }
    assert_ne!(base.source, large.source);

    let collect_ids = |html: &str| {
        html.split(" id=\"")
            .skip(1)
            .map(|tail| tail.split('"').next().unwrap().to_string())
            .collect::<HashSet<_>>()
    };
    let base_ids = collect_ids(&base.source);
    let large_ids = collect_ids(&large.source);
    assert_eq!(base_ids, large_ids);
    assert_eq!(base_ids.len(), 41, "35 content IDs plus 6 heading IDs");
    for section in &document.sections {
        assert!(base_ids.contains(section.id.as_str()));
        assert!(base_ids.contains(&format!("_if_heading_{}", section.id)));
        assert!(base.source.contains(&format!(
            "<section id=\"{}\" data-content-id=\"{}\" aria-labelledby=\"_if_heading_{}\">",
            section.id, section.id, section.id
        )));
        assert!(base.source.contains(&format!(
            "<h2 id=\"_if_heading_{}\">{}</h2>",
            section.id, section.title
        )));
        for block in &section.blocks {
            assert!(base_ids.contains(block.id().as_str()));
            assert!(
                base.source
                    .contains(&format!("data-content-id=\"{}\"", block.id()))
            );
        }
    }
    for expected in [
        "aria-label=\"L\"",
        "aria-label=\"h\"",
        "aria-label=\"x_i\"",
        "aria-label=\"y_i\"",
        "aria-label=\"r 减 h\"",
        "aria-label=\"点 O、点 M、点 B\"",
        "aria-label=\"0 小于 e 小于 h\"",
        "aria-label=\"M\"",
    ] {
        assert!(base.source.contains(expected), "missing {expected}");
    }
    assert_eq!(base.source.matches("aria-label=\"M\"").count(), 2);
    for expected in [
        "<msup><mrow><mo>(</mo><mi>r</mi><mo>-</mo><mi>h</mi><mo>)</mo></mrow><mn>2</mn></msup><mo>+</mo><msup><mrow><mo>(</mo><mfrac><mi>L</mi><mn>2</mn></mfrac><mo>)</mo></mrow><mn>2</mn></msup>",
        "<mi>r</mi><mo>=</mo><mfrac><mrow><msup><mrow><mo>(</mo><mfrac><mi>L</mi><mn>2</mn></mfrac><mo>)</mo></mrow><mn>2</mn></msup><mo>+</mo><msup><mi>h</mi><mn>2</mn></msup></mrow><mrow><mn>2</mn><mo>*</mo><mi>h</mi></mrow></mfrac><mo>=</mo>",
        "<mrow><mi>y</mi><mo>(</mo><mi>x</mi><mo>)</mo></mrow><mo>=</mo><mrow><msqrt><mrow><msup><mi>r</mi><mn>2</mn></msup><mo>-</mo><msup><mi>x</mi><mn>2</mn></msup></mrow></msqrt><mo>-</mo><msqrt><mrow><msup><mi>r</mi><mn>2</mn></msup><mo>-</mo><msup><mrow><mo>(</mo><mfrac><mi>L</mi><mn>2</mn></mfrac><mo>)</mo></mrow><mn>2</mn></msup></mrow></msqrt></mrow>",
        "<mrow><mi>r</mi><mo>(</mo><mi>h</mi><mo>+</mo><mi>e</mi><mo>)</mo></mrow><mo>-</mo><mrow><mi>r</mi><mo>(</mo><mi>h</mi><mo>)</mo></mrow>",
        "<munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover>",
        "<msup><mrow><mo>(</mo><msub><mi>y</mi><mi>i</mi></msub><mo>-</mo><mrow><mi>y</mi><mo>(</mo><msub><mi>x</mi><mi>i</mi></msub><mo>)</mo></mrow><mo>)</mo></mrow><mn>2</mn></msup>",
    ] {
        assert!(
            base.source.contains(expected),
            "missing structured MathML {expected:?}"
        );
    }
    assert_eq!(
        base.source.matches("<span class=\"formula-alt\">").count(),
        5
    );
}

fn logical_projection(text: &str) -> String {
    text.to_string()
}

#[test]
fn bridge_bookmarks_survive_layouts_scaling_measurements_and_insertion() {
    let document = parse(BRIDGE).unwrap();
    let theme = Theme::default();
    let print_one = emit_typst(
        &document,
        &print_theme(),
        &LayoutProfile::print_one_column(),
    )
    .expect("single column");
    let print_two = emit_typst(
        &document,
        &print_theme(),
        &LayoutProfile::print_two_columns(),
    )
    .expect("two columns");
    let web = emit_html(&document, &theme, &LayoutProfile::web(720)).expect("Web");
    let web_large = emit_html(
        &document,
        &theme.scaled(1.5).unwrap(),
        &LayoutProfile::web(720),
    )
    .expect("150% Web");
    assert_eq!(print_one.layout.nodes, web.layout.nodes);
    assert_eq!(web.layout.nodes, web_large.layout.nodes);

    let r_quote = "把半径记成 r，第一段就长 r 减 h。";
    let points_quote = "在直角三角形 点 O、点 M、点 B 中";
    let samples_quote = "把第 i 个位置记成 x_i，实测高度记成 y_i。";
    let h_quote = "记成 h，也叫弓高";
    let expected_samples = logical_projection(
        "木工在样板上每隔十厘米画一道短线。我们给短线依次编号，把第 i 个位置记成 x_i，实测高度记成 y_i。预测高度由前面的根式给出。用实测值减去预测值，得到这个位置的残差。正数表示石边比样板高，负数表示石边比样板低。",
    );
    let expected_triangle = logical_projection(
        "这次选取的是小半圆以内的拱段。由圆心向上走到弦的中点，再走到拱顶，总共走过一条半径。把半径记成 r，第一段就长 r 减 h。在直角三角形 点 O、点 M、点 B 中，水平边是半条弦，斜边是一条半径。由勾股定理得到",
    );
    let expected_measure = logical_projection(
        "用钢尺读出弦长，把它记成 L。在细线上找到中点，从中点向拱顶作垂线，到石边为止。量下这段垂线的长度，记成 h，也叫弓高。为了让另一组同学能原样重做，我们还画下两处纸片相对于石缝的位置，写明钢尺读的是哪一条刻线。",
    );
    for layout in [
        &print_one.layout,
        &print_two.layout,
        &web.layout,
        &web_large.layout,
    ] {
        assert_eq!(layout.node("p-triangle").unwrap().text, expected_triangle);
        assert_eq!(layout.node("p-samples").unwrap().text, expected_samples);
        assert_eq!(layout.node("p-measure").unwrap().text, expected_measure);
    }

    let triangle =
        Bookmark::from_document(&document, "p-triangle", r_quote).expect("radius bookmark");
    let triangle_range = TextRange::new(
        expected_triangle.find(r_quote).unwrap(),
        expected_triangle.find(r_quote).unwrap() + r_quote.len(),
    );
    assert_eq!(triangle.range, triangle_range);
    let points =
        Bookmark::from_document(&document, "p-triangle", points_quote).expect("points bookmark");
    let samples =
        Bookmark::from_document(&document, "p-samples", samples_quote).expect("samples bookmark");
    let repeated_h =
        Bookmark::from_document(&document, "p-measure", h_quote).expect("repeated h bookmark");
    for (bookmark, node, quote) in [
        (&triangle, "p-triangle", r_quote),
        (&points, "p-triangle", points_quote),
        (&samples, "p-samples", samples_quote),
        (&repeated_h, "p-measure", h_quote),
    ] {
        for layout in [
            &print_one.layout,
            &print_two.layout,
            &web.layout,
            &web_large.layout,
        ] {
            let located = bookmark
                .resolve(layout)
                .unwrap_or_else(|error| panic!("{node} {quote}: {error}"));
            assert_eq!(located.node_id.as_str(), node);
            assert_eq!(located.text_slice(layout), Some(quote));
        }
    }

    let inserted_source = BRIDGE.replace(
        "## 一 · 留下可以复查的记号 {#sec-mark}\n\n",
        "## 一 · 留下可以复查的记号 {#sec-mark}\n\n开头新增的段落，用来改变后面的位置。 {#p-inserted}\n\n",
    );
    let inserted = parse(&inserted_source).expect("inserted bridge parses");
    let inserted_print = emit_typst(
        &inserted,
        &print_theme(),
        &LayoutProfile::print_two_columns(),
    )
    .expect("inserted two-column print");
    let inserted_web = emit_html(
        &inserted,
        &theme.scaled(1.5).unwrap(),
        &LayoutProfile::web(720),
    )
    .expect("inserted 150% Web");
    assert_ne!(
        inserted_print.layout.node("p-measure").unwrap().source_span,
        print_two.layout.node("p-measure").unwrap().source_span
    );
    for layout in [&inserted_print.layout, &inserted_web.layout] {
        let located = triangle
            .resolve(layout)
            .expect("radius bookmark after insertion");
        assert_eq!(located.node_id.as_str(), "p-triangle");
        assert_eq!(located.text_slice(layout), Some(r_quote));
        assert_eq!(
            located.source_span,
            layout.node("p-triangle").unwrap().source_span
        );
        let located = samples
            .resolve(layout)
            .expect("samples bookmark after insertion");
        assert_eq!(located.node_id.as_str(), "p-samples");
        assert_eq!(located.text_slice(layout), Some(samples_quote));
        let located = repeated_h
            .resolve(layout)
            .expect("repeated h bookmark after insertion");
        assert_eq!(located.node_id.as_str(), "p-measure");
        assert_eq!(located.text_slice(layout), Some(h_quote));
    }
}

#[test]
fn bridge_web_html_contains_local_formula_scrolling_without_clipping_or_shrinking() {
    let document = parse(BRIDGE).expect("bridge parses");
    let base_theme = Theme::default();
    for (factor, sizes) in [
        (1.0, ["12pt", "20pt", "10pt"]),
        (1.5, ["18pt", "30pt", "15pt"]),
        (2.0, ["24pt", "40pt", "20pt"]),
    ] {
        let theme = base_theme.scaled(factor).expect("valid theme scale");
        let html = emit_html(&document, &theme, &LayoutProfile::web(720)).expect("bridge HTML");
        assert_eq!(html.source.matches("<section ").count(), 6);
        assert_eq!(html.source.matches("<math display=\"inline\"").count(), 18);
        assert_eq!(html.source.matches("<math display=\"block\"").count(), 5);
        assert_eq!(html.source.matches("<math ").count(), 23);
        assert_eq!(html.source.matches("class=\"formula\"").count(), 5);
        assert_eq!(
            html.source.matches("<span class=\"formula-alt\">").count(),
            5
        );
        assert!(!html.source.contains("<img"));
        assert!(html.source.contains(
            ".formula { box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain;"
        ));
        assert!(html.source.contains(
            ".formula math { display: block; width: max-content; min-width: 100%; max-width: none;"
        ));
        assert!(html.source.contains(&format!("font-size: {};", sizes[0])));
        assert!(html.source.contains(&format!("font-size: {};", sizes[1])));
        assert!(html.source.contains(&format!("font-size: {};", sizes[2])));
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
        let ids: HashSet<_> = html
            .source
            .split(" id=\"")
            .skip(1)
            .map(|tail| tail.split('"').next().unwrap().to_string())
            .collect();
        assert_eq!(ids.len(), 41, "35 content IDs plus 6 heading IDs");
        for (section_id, title) in SECTION_TITLES {
            assert!(ids.contains(section_id));
            assert!(html.source.contains(&format!(
                "<section id=\"{section_id}\" data-content-id=\"{section_id}\" aria-labelledby=\"_if_heading_{section_id}\">"
            )));
            assert!(
                html.source
                    .contains(&format!("<h2 id=\"_if_heading_{section_id}\">{title}</h2>"))
            );
        }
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
