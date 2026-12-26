//! Print edition emitter for the restricted content model.
//!
//! Author text is always placed inside Typst string literals passed to standard
//! content functions. It is never emitted as markup, so headings, body text,
//! link labels, alt text and formula fallbacks cannot inject Typst code.
//! Formula bodies are lowered only from the typed [`FormulaExpr`] AST.

use crate::formula::Position;
use crate::{
    BinaryOp, Block, Document, EditionError, EditionKind, FormulaExpr, GroupDelimiter, Inline,
    LayoutMap, LayoutProfile, Theme,
};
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
                    let content = inline_content(&paragraph.content);
                    writeln!(source, "#block[{content}] <{}>\n", paragraph.id)
                        .expect("writing to a String cannot fail");
                }
                Block::Note(note) => {
                    let content = inline_content(&note.content);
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
                    let math = typst_math(&formula.expr);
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

fn inline_content(inlines: &[Inline]) -> String {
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
    }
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
