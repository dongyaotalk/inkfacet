//! Print edition emitter for the restricted content model.
//!
//! Author text is always placed inside Typst string literals passed to standard
//! content functions. It is never emitted as markup, so headings, body text,
//! link labels, alt text and formula fallbacks cannot inject Typst code.
//! Formula bodies are lowered only from the typed [`FormulaExpr`] AST.

use crate::formula::Position;
use crate::{
    BinaryOp, Block, CHAPTER_PRINT_COLUMN_GUTTER_RATIO, ChapterBlock, ChapterDocument,
    ChapterImageGeometry, ChapterImageTable, Document, EditionError, EditionKind, FormulaExpr,
    GroupDelimiter, ImagePath, Inline, LayoutMap, LayoutProfile, MIN_CHAPTER_TABLE_PART_HEIGHT_PT,
    MIN_CHAPTER_TABLE_PART_WIDTH_PT, Theme,
};
use std::collections::HashMap;
use std::fmt::Write as _;

/// A generated Typst source file and its content-to-anchor layout map.
#[derive(Clone, Debug, PartialEq)]
pub struct TypstEdition {
    pub source: String,
    pub layout: LayoutMap,
}

/// Emit a print Typst document using a one- or two-column [`LayoutProfile::Print`].
pub fn emit_typst(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
) -> Result<TypstEdition, EditionError> {
    emit(document, theme, profile, false)
}

/// Emit offline print Typst for a validated hierarchical chapter.
///
/// The caller supplies intrinsic pixel geometry for every image reference;
/// assets themselves are staged by the host layer as bounded files. Headings
/// keep their original numbering and map to levels 1–3. Each image-table
/// caption stays above and inseparable from its first part; later parts are
/// separate non-breakable blocks so breaks happen only between parts. Every
/// table part is scaled from its real aspect ratio to the usable column width
/// and printable height, then rejected with its table ID and one-based part
/// ordinal when it would fall below the readable lower bound.
pub fn emit_chapter_typst(
    chapter: &ChapterDocument,
    theme: &Theme,
    profile: &LayoutProfile,
    geometry: &HashMap<ImagePath, ChapterImageGeometry>,
) -> Result<TypstEdition, EditionError> {
    theme.validate()?;
    let (paper_width_pt, paper_height_pt, margin_pt, columns) = profile.validate_print()?;
    let printable_width_pt = paper_width_pt - margin_pt * 2.0;
    let printable_height_pt = paper_height_pt - margin_pt * 2.0;
    let gutter_pt = if columns == 2 {
        printable_width_pt * CHAPTER_PRINT_COLUMN_GUTTER_RATIO
    } else {
        0.0
    };
    let column_width_pt = (printable_width_pt - gutter_pt * f32::from(columns.saturating_sub(1)))
        / f32::from(columns);

    let mut source = String::new();
    writeln!(
        source,
        "#set page(width: {}pt, height: {}pt, margin: {}pt, columns: {}, fill: {})",
        number(paper_width_pt),
        number(paper_height_pt),
        number(margin_pt),
        columns,
        theme.background.typst_rgb()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        "#set text(font: {}, size: {}pt, fill: {}, lang: \"zh\", fallback: false, overhang: false)",
        typst_string(&theme.body_family),
        number(theme.body_size_pt),
        theme.text_color.typst_rgb()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        "#show math.equation: set text(font: {}, size: {}pt)",
        typst_string(&theme.formula_family),
        number(theme.body_size_pt)
    )
    .expect("writing to a String cannot fail");
    let body_size = theme.body_size_pt;
    let line_leading = body_size * 0.75;
    let par_spacing = body_size * 0.85;
    writeln!(
        source,
        "#set par(justify: true, leading: {}pt, spacing: {}pt, first-line-indent: (amount: 2em, all: true))",
        number(line_leading),
        number(par_spacing)
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "#set block(spacing: {}pt)", number(par_spacing))
        .expect("writing to a String cannot fail");
    writeln!(source, "#set heading(numbering: none, outlined: false)")
        .expect("writing to a String cannot fail");
    writeln!(source, "#show heading: set block(sticky: true)")
        .expect("writing to a String cannot fail");
    for (level, factor, above_factor, below_factor) in [
        (1u8, 1.0f32, 0.0f32, 1.0f32),
        (2, 0.82, 1.3, 0.75),
        (3, 0.68, 1.0, 0.6),
    ] {
        writeln!(
            source,
            "#show heading.where(level: {level}): set text(font: {}, size: {}pt, fill: {})",
            typst_string(&theme.heading_family),
            number(theme.heading_size_pt * factor),
            theme.accent_color.typst_rgb()
        )
        .expect("writing to a String cannot fail");
        writeln!(
            source,
            "#show heading.where(level: {level}): set block(above: {}pt, below: {}pt)",
            number(body_size * above_factor),
            number(body_size * below_factor)
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(
        source,
        "#show figure.where(kind: \"inkfacet-image-table\"): set figure.caption(position: top)"
    )
    .expect("writing to a String cannot fail");

    let caption_gap_pt = (theme.note_size_pt * 0.45).max(2.0);
    for section in chapter.sections() {
        let level = section.level();
        writeln!(
            source,
            "#heading(level: {})[#text({})] <{}>",
            level,
            typst_string(section.title()),
            section.id()
        )
        .expect("writing to a String cannot fail");
        for block in section.blocks() {
            match block {
                ChapterBlock::Paragraph(paragraph) => {
                    let content = inline_content(paragraph.content(), false);
                    writeln!(source, "#block[#par[{content}]] <{}>", paragraph.id())
                        .expect("writing to a String cannot fail");
                }
                ChapterBlock::ImageTable(table) => {
                    write_chapter_table(
                        &mut source,
                        table,
                        theme,
                        geometry,
                        column_width_pt,
                        printable_height_pt,
                        caption_gap_pt,
                    )?;
                }
            }
        }
    }

    Ok(TypstEdition {
        source,
        layout: LayoutMap::from_chapter(chapter, EditionKind::PrintTypst, theme, *profile),
    })
}

/// Include native equation alternatives for range projection. No extra labels.
pub fn emit_typst_indexed(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
) -> Result<TypstEdition, EditionError> {
    emit(document, theme, profile, true)
}

fn emit(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    indexed: bool,
) -> Result<TypstEdition, EditionError> {
    theme.validate()?;
    let (paper_width_pt, paper_height_pt, margin_pt, columns) = profile.validate_print()?;
    document.validate().map_err(EditionError::InvalidDocument)?;

    let mut source = String::new();
    writeln!(
        source,
        "#set page(width: {}pt, height: {}pt, margin: {}pt, columns: {}, fill: {})",
        number(paper_width_pt),
        number(paper_height_pt),
        number(margin_pt),
        columns,
        theme.background.typst_rgb()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        "#set text(font: {}, size: {}pt, fill: {}, lang: \"zh\")",
        typst_string(&theme.body_family),
        number(theme.body_size_pt),
        theme.text_color.typst_rgb()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        "#show math.equation: set text(font: {}, size: {}pt)",
        typst_string(&theme.formula_family),
        number(theme.body_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "#set block(spacing: 1em)").expect("writing to a String cannot fail");
    writeln!(source, "#set heading(numbering: none, outlined: false)")
        .expect("writing to a String cannot fail");

    for section in &document.sections {
        writeln!(
            source,
            "#heading(level: 2)[#text({}, font: {}, size: {}pt, fill: {})] <{}>\n",
            typst_string(&section.title),
            typst_string(&theme.heading_family),
            number(theme.heading_size_pt),
            theme.accent_color.typst_rgb(),
            section.id
        )
        .expect("writing to a String cannot fail");

        for block in &section.blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    let content = inline_content(&paragraph.content, indexed);
                    writeln!(source, "#block[{content}] <{}>\n", paragraph.id)
                        .expect("writing to a String cannot fail");
                }
                Block::Note(note) => {
                    let content = inline_content(&note.content, indexed);
                    writeln!(source, "#footnote[{content}] <{}>\n", note.id)
                        .expect("writing to a String cannot fail");
                }
                Block::Figure(figure) => {
                    let alt = typst_string(&figure.alt);
                    writeln!(
                        source,
                        "#figure(image({}, width: 70%, alt: {}), caption: text({}, font: {}, size: {}pt, fill: {})) <{}>\n",
                        typst_string(figure.path.as_str()),
                        alt,
                        alt,
                        typst_string(&theme.body_family),
                        number(theme.note_size_pt),
                        theme.muted_color.typst_rgb(),
                        figure.id
                    )
                    .expect("writing to a String cannot fail");
                }
                Block::Formula(formula) => {
                    let math = typst_block_math(&formula.expr, columns);
                    writeln!(
                        source,
                        "#block[$ {math} $#linebreak()#text({}, font: {}, size: {}pt, fill: {})] <{}>\n",
                        typst_string(&formula.alt),
                        typst_string(&theme.body_family),
                        number(theme.note_size_pt),
                        theme.muted_color.typst_rgb(),
                        formula.id
                    )
                    .expect("writing to a String cannot fail");
                }
            }
        }
    }

    Ok(TypstEdition {
        source,
        layout: LayoutMap::from_document(document, EditionKind::PrintTypst, theme, *profile),
    })
}

fn inline_content(inlines: &[Inline], indexed: bool) -> String {
    let mut content = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => {
                write!(content, "#text({})", typst_string(text))
                    .expect("writing to a String cannot fail");
            }
            Inline::Reference { label, target, .. } => {
                write!(content, "#link(<{target}>)[#text({})]", typst_string(label))
                    .expect("writing to a String cannot fail");
            }
            Inline::Math { expr, alt, .. } if indexed => {
                write!(
                    content,
                    "#math.equation(alt: {}, ${}$)",
                    typst_string(alt),
                    typst_math(expr)
                )
                .expect("writing to a String cannot fail");
            }
            Inline::Math { expr, .. } => {
                // No padding inside the dollars: Typst treats `$ x $` as a
                // block equation and `$x$` as math in the surrounding line.
                write!(content, "${}$", typst_math(expr)).expect("writing to a String cannot fail");
            }
        }
    }
    content
}

fn typst_operand(expr: &FormulaExpr, position: Position) -> String {
    let body = typst_math(expr);
    if expr.needs_parentheses(position) {
        format!("({body})")
    } else {
        body
    }
}

fn typst_math(expr: &FormulaExpr) -> String {
    match expr {
        FormulaExpr::Number(value) => value.clone(),
        // Typst resolves multi-character math names as variables or functions.
        FormulaExpr::Identifier(name) if name.len() > 1 => typst_string(name),
        FormulaExpr::Identifier(name) => name.clone(),
        FormulaExpr::Unary { op, operand } => {
            format!("{}{}", op.as_str(), typst_operand(operand, Position::Sign))
        }
        FormulaExpr::Binary {
            op: BinaryOp::Divide,
            left,
            right,
        }
        | FormulaExpr::Fraction {
            numerator: left,
            denominator: right,
        } => {
            format!("frac({}, {})", typst_math(left), typst_math(right))
        }
        FormulaExpr::Binary { op, left, right } => {
            let left = typst_operand(left, Position::Left(*op));
            let right = typst_operand(right, Position::Right(*op));
            format!("{left} {} {right}", op.as_str())
        }
        FormulaExpr::RelationChain { terms, relations } => {
            typst_relation_chain(terms, relations, false)
        }
        FormulaExpr::Script { base, sub, sup } => {
            let mut body = typst_operand(base, Position::Base);
            for (marker, slot) in [('_', sub), ('^', sup)] {
                if let Some(slot) = slot {
                    body.push(marker);
                    let operand = slot.unbraced();
                    let value = typst_math(operand);
                    if matches!(operand, FormulaExpr::Number(_) | FormulaExpr::Identifier(_)) {
                        body.push_str(&value);
                    } else {
                        // Typst consumes one pair of parentheses to delimit a script.
                        write!(body, "({value})").expect("writing to a String cannot fail");
                    }
                }
            }
            body
        }
        FormulaExpr::Group {
            delimiter: GroupDelimiter::Parentheses,
            expr,
        } => format!("({})", typst_math(expr)),
        FormulaExpr::Group {
            delimiter: GroupDelimiter::Braces,
            expr,
        } => typst_math(expr),
        FormulaExpr::Sqrt(expr) => format!("sqrt({})", typst_math(expr)),
        FormulaExpr::Function { name, argument } => format!("{name}({})", typst_math(argument)),
        FormulaExpr::Apply { function, argument } => {
            format!("{function}({})", typst_math(argument))
        }
        FormulaExpr::Sum {
            index,
            lower,
            upper,
            body,
        } => {
            let lower = typst_math(lower);
            let upper_value = typst_math(upper);
            let mut output = format!("sum_({index}={lower})^");
            if matches!(
                upper.unbraced(),
                FormulaExpr::Number(_) | FormulaExpr::Identifier(_)
            ) {
                output.push_str(&upper_value);
            } else {
                write!(output, "({upper_value})").expect("writing to a String cannot fail");
            }
            let body_value = typst_math(body);
            if sum_body_needs_parentheses(body) {
                write!(output, " ({body_value})").expect("writing to a String cannot fail");
            } else {
                output.push(' ');
                output.push_str(&body_value);
            }
            output
        }
        FormulaExpr::Points(labels) => labels.join(" "),
    }
}

fn typst_relation_chain(
    terms: &[FormulaExpr],
    relations: &[BinaryOp],
    break_lines: bool,
) -> String {
    let mut body = String::new();
    for (index, term) in terms.iter().enumerate() {
        if index > 0 {
            if break_lines {
                if index > 1 {
                    body.push_str(" \\ &");
                } else {
                    body.push_str(" &");
                }
            } else {
                body.push(' ');
            }
            body.push_str(relations[index - 1].as_str());
            body.push(' ');
        }
        let position = if index == 0 {
            Position::Left(relations[0])
        } else if index + 1 == terms.len() {
            Position::Right(relations[index - 1])
        } else {
            Position::Left(relations[index - 1])
        };
        body.push_str(&typst_operand(term, position));
    }
    body
}

fn typst_block_math(expr: &FormulaExpr, columns: u8) -> String {
    if columns != 2 {
        return typst_math(expr);
    }
    match expr.unbraced() {
        FormulaExpr::RelationChain { terms, relations } => {
            typst_relation_chain(terms, relations, true)
        }
        FormulaExpr::Binary { op, left, right }
            if matches!(
                op,
                BinaryOp::Equal
                    | BinaryOp::Less
                    | BinaryOp::Greater
                    | BinaryOp::LessEqual
                    | BinaryOp::GreaterEqual
            ) && formula_width_em(expr) > TWO_COLUMN_WIDTH_BUDGET_EM =>
        {
            format!(
                "{} {} \\ {}",
                typst_operand(left, Position::Left(*op)),
                op.as_str(),
                typst_operand(right, Position::Right(*op))
            )
        }
        _ => typst_math(expr),
    }
}

/// Rough typographic width in em, used only to decide whether a top-level
/// relation in a narrow two-column display should break after its operator.
/// The two-column measure is about 13.9 em at 12 pt; the budget keeps room for
/// glyph bearings and math operator spacing that this dependency-free estimate
/// cannot measure.
const TWO_COLUMN_WIDTH_BUDGET_EM: f32 = 12.0;

fn formula_width_em(expr: &FormulaExpr) -> f32 {
    match expr {
        FormulaExpr::Number(value) => 0.55 * value.len() as f32,
        FormulaExpr::Identifier(name) => 0.62 * name.len() as f32,
        FormulaExpr::Unary { operand, .. } => 0.75 + formula_width_em(operand),
        FormulaExpr::Binary {
            op: BinaryOp::Divide,
            left,
            right,
        }
        | FormulaExpr::Fraction {
            numerator: left,
            denominator: right,
        } => formula_width_em(left).max(formula_width_em(right)) + 0.45,
        FormulaExpr::Binary { op, left, right } => {
            let operator = if *op == BinaryOp::Multiply { 1.1 } else { 1.15 };
            formula_width_em(left) + operator + formula_width_em(right)
        }
        FormulaExpr::RelationChain { terms, relations } => {
            let terms = terms.iter().map(formula_width_em).sum::<f32>();
            terms + 1.15 * relations.len() as f32
        }
        FormulaExpr::Script { base, sub, sup } => {
            let script = sub
                .as_deref()
                .map(formula_width_em)
                .unwrap_or(0.0)
                .max(sup.as_deref().map(formula_width_em).unwrap_or(0.0));
            formula_width_em(base) + 0.65 * script
        }
        FormulaExpr::Group {
            delimiter: GroupDelimiter::Parentheses,
            expr,
        } => formula_width_em(expr) + 0.65,
        FormulaExpr::Group {
            delimiter: GroupDelimiter::Braces,
            expr,
        } => formula_width_em(expr),
        FormulaExpr::Sqrt(expr) => formula_width_em(expr) + 0.8,
        FormulaExpr::Function { argument, .. } => 1.85 + formula_width_em(argument),
        FormulaExpr::Apply { argument, .. } => 0.62 + 0.65 + formula_width_em(argument),
        FormulaExpr::Sum { body, .. } => formula_width_em(body).max(1.6) + 0.6,
        FormulaExpr::Points(labels) => {
            0.62 * labels.iter().map(String::len).sum::<usize>() as f32
                + 0.35 * labels.len().saturating_sub(1) as f32
        }
    }
}

fn sum_body_needs_parentheses(expr: &FormulaExpr) -> bool {
    matches!(
        expr.unbraced(),
        FormulaExpr::Unary { .. }
            | FormulaExpr::Binary { .. }
            | FormulaExpr::RelationChain { .. }
            | FormulaExpr::Sum { .. }
            | FormulaExpr::Points(_)
    )
}

fn write_chapter_table(
    source: &mut String,
    table: &ChapterImageTable,
    theme: &Theme,
    geometry: &HashMap<ImagePath, ChapterImageGeometry>,
    column_width_pt: f32,
    printable_height_pt: f32,
    caption_gap_pt: f32,
) -> Result<(), EditionError> {
    let caption = table.caption();
    let caption_reserve_pt =
        chapter_caption_reserve_pt(caption, theme, column_width_pt, caption_gap_pt);
    let first_max_height_pt = printable_height_pt - caption_reserve_pt;
    let parts = table.parts();
    let total = parts.len();
    let mut sizes = Vec::with_capacity(total);
    for (index, part) in parts.iter().enumerate() {
        let path = part.path();
        let Some(size) = geometry.get(path) else {
            return Err(EditionError::MissingImageGeometry(path.clone()));
        };
        if size.width_px == 0 || size.height_px == 0 {
            return Err(EditionError::InvalidImageGeometry {
                path: path.clone(),
                message: "width and height must be positive",
            });
        }
        let max_height_pt = if index == 0 {
            first_max_height_pt
        } else {
            printable_height_pt
        };
        let width_px = size.width_px as f32;
        let height_px = size.height_px as f32;
        let scale = (column_width_pt / width_px).min(max_height_pt / height_px);
        let width_pt = width_px * scale;
        let height_pt = height_px * scale;
        if !width_pt.is_finite()
            || !height_pt.is_finite()
            || width_pt < MIN_CHAPTER_TABLE_PART_WIDTH_PT
            || height_pt < MIN_CHAPTER_TABLE_PART_HEIGHT_PT
        {
            return Err(EditionError::ChapterPartTooSmall {
                table: table.id().clone(),
                part: index + 1,
                path: path.clone(),
            });
        }
        sizes.push((path, width_pt, height_pt));
    }

    let alt_for = |ordinal: usize| {
        if total == 1 {
            caption.to_string()
        } else {
            format!("{caption} 第 {ordinal} 片")
        }
    };
    let (first_path, first_width, first_height) = sizes[0];
    writeln!(
        source,
        "#figure(image({}, width: {}pt, height: {}pt, fit: \"contain\", alt: {}), caption: text({}, font: {}, size: {}pt, fill: {}), kind: \"inkfacet-image-table\", numbering: none, outlined: false, placement: none, gap: {}pt) <{}>",
        typst_string(first_path.as_str()),
        number(first_width),
        number(first_height),
        typst_string(&alt_for(1)),
        typst_string(caption),
        typst_string(&theme.body_family),
        number(theme.note_size_pt),
        theme.muted_color.typst_rgb(),
        number(caption_gap_pt),
        table.id()
    )
    .expect("writing to a String cannot fail");
    for (index, (path, width_pt, height_pt)) in sizes.iter().enumerate().skip(1) {
        writeln!(
            source,
            "#block(above: {}pt, below: {}pt, breakable: false)[#image({}, width: {}pt, height: {}pt, fit: \"contain\", alt: {})]",
            number(caption_gap_pt),
            number(caption_gap_pt),
            typst_string(path.as_str()),
            number(*width_pt),
            number(*height_pt),
            typst_string(&alt_for(index + 1))
        )
        .expect("writing to a String cannot fail");
    }
    Ok(())
}

/// Conservative vertical band reserved above the first part for one caption.
///
/// Typst measures the actual caption, so this finite-width estimate only keeps
/// the preflight image height from making the inseparable figure taller than
/// the printable page height.
fn chapter_caption_reserve_pt(
    caption: &str,
    theme: &Theme,
    column_width_pt: f32,
    caption_gap_pt: f32,
) -> f32 {
    let note = theme.note_size_pt.max(1.0);
    let chars_per_line = (column_width_pt / note).floor().max(1.0);
    let characters = caption.chars().count().max(1) as f32;
    let lines = (characters / chars_per_line).ceil().max(1.0);
    // Captions inherit the body paragraph leading; keep one full baseline
    // plus leading per wrapped caption line, then the figure gap and a
    // small metric safety margin.
    let line_height = note * 1.25 + theme.body_size_pt * 0.75;
    lines * line_height + caption_gap_pt + note * 0.3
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
    if text == "-0" {
        text.clear();
        text.push('0');
    }
    text
}

fn typst_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character if character.is_control() => {
                write!(escaped, "\\u{{{:x}}}", u32::from(character))
                    .expect("writing to a String cannot fail");
            }
            character => escaped.push(character),
        }
    }
    escaped.push('"');
    escaped
}
