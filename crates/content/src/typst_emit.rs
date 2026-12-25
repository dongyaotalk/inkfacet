//! Print edition emitter for the restricted content model.
//!
//! Author text is always placed inside Typst string literals passed to standard
//! content functions. It is never emitted as markup, so headings, body text,
//! link labels, alt text and formula fallbacks cannot inject Typst code.
//! Formula bodies are lowered only from the typed [`FormulaExpr`] AST.

use crate::{
    BinaryOp, Block, Document, EditionError, EditionKind, FormulaExpr, GroupDelimiter, Inline,
    LayoutMap, LayoutProfile, Theme,
};
use std::fmt::Write as _;

const PREC_RELATION: u8 = 1;
const PREC_ADDITIVE: u8 = 2;
const PREC_MULTIPLICATIVE: u8 = 3;
const PREC_UNARY: u8 = 4;
const PREC_SCRIPT: u8 = 5;
const PREC_ATOM: u8 = 6;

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
        }
    }
    content
}

fn typst_math(expr: &FormulaExpr) -> String {
    typst_math_expr(expr, 0)
}

fn typst_math_expr(expr: &FormulaExpr, parent_precedence: u8) -> String {
    let (precedence, body) = match expr {
        FormulaExpr::Number(value) => (PREC_ATOM, value.clone()),
        FormulaExpr::Identifier(name) => (PREC_ATOM, name.clone()),
        FormulaExpr::Unary { op, operand } => {
            let operand = typst_math_expr(operand, PREC_UNARY + 1);
            (PREC_UNARY, format!("{}{operand}", op.as_str()))
        }
        FormulaExpr::Binary { op, left, right } => {
            let precedence = binary_precedence(*op);
            let left = typst_math_expr(left, precedence);
            let right = typst_math_expr(right, precedence + 1);
            (precedence, format!("{left} {} {right}", op.as_str()))
        }
        FormulaExpr::Script { base, sub, sup } => {
            let mut body = typst_math_expr(base, PREC_SCRIPT + 1);
            if let Some(sub) = sub {
                body.push('_');
                body.push_str(&typst_script_operand(sub));
            }
            if let Some(sup) = sup {
                body.push('^');
                body.push_str(&typst_script_operand(sup));
            }
            (PREC_SCRIPT, body)
        }
        FormulaExpr::Group { delimiter, expr } => {
            let inner = typst_math_expr(expr, 0);
            let body = match delimiter {
                GroupDelimiter::Parentheses => format!("({inner})"),
                GroupDelimiter::Braces => format!("{{{inner}}}"),
            };
            (PREC_ATOM, body)
        }
        FormulaExpr::Sqrt(expr) => (PREC_ATOM, format!("sqrt({})", typst_math_expr(expr, 0))),
        FormulaExpr::Fraction {
            numerator,
            denominator,
        } => (
            PREC_ATOM,
            format!(
                "frac({}, {})",
                typst_math_expr(numerator, 0),
                typst_math_expr(denominator, 0)
            ),
        ),
        FormulaExpr::Function { name, argument } => (
            PREC_ATOM,
            format!("{}({})", name.as_str(), typst_math_expr(argument, 0)),
        ),
    };
    if precedence < parent_precedence {
        format!("{{{body}}}")
    } else {
        body
    }
}

fn typst_script_operand(expr: &FormulaExpr) -> String {
    match expr {
        FormulaExpr::Number(value) => value.clone(),
        FormulaExpr::Identifier(name) => name.clone(),
        _ => format!("{{{}}}", typst_math_expr(expr, 0)),
    }
}

fn binary_precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Equal
        | BinaryOp::Less
        | BinaryOp::Greater
        | BinaryOp::LessEqual
        | BinaryOp::GreaterEqual => PREC_RELATION,
        BinaryOp::Add | BinaryOp::Subtract => PREC_ADDITIVE,
        BinaryOp::Multiply | BinaryOp::Divide => PREC_MULTIPLICATIVE,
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
