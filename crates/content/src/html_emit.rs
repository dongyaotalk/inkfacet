//! Semantic HTML edition emitter for the restricted content model.
//!
//! Every author-controlled string is HTML-escaped for its target context.
//! Theme strings used inside the generated stylesheet are CSS-string escaped,
//! and all semantic elements keep their explicit content ID as their anchor.

use crate::formula::Position;
use crate::{
    BinaryOp, Block, Document, EditionError, EditionKind, FormulaExpr, GroupDelimiter, Inline,
    LayoutMap, LayoutProfile, Theme,
};
use std::fmt::Write as _;

/// A generated semantic HTML document and its content-to-anchor layout map.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlEdition {
    pub source: String,
    pub layout: LayoutMap,
}

/// Emit a semantic HTML edition for a [`LayoutProfile::Web`] viewport.
pub fn emit_html(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
) -> Result<HtmlEdition, EditionError> {
    theme.validate()?;
    let viewport_width_px = profile.validate_web()?;
    document.validate().map_err(EditionError::InvalidDocument)?;
    let title = document
        .sections
        .first()
        .map_or("InkFacet", |section| section.title.as_str());

    let mut source = String::new();
    writeln!(source, "<!doctype html>").expect("writing to a String cannot fail");
    writeln!(source, "<html lang=\"zh-CN\">").expect("writing to a String cannot fail");
    writeln!(source, "<head>").expect("writing to a String cannot fail");
    writeln!(source, "<meta charset=\"utf-8\">").expect("writing to a String cannot fail");
    writeln!(
        source,
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "<title>{}</title>", escape_html(title))
        .expect("writing to a String cannot fail");
    writeln!(source, "<style>").expect("writing to a String cannot fail");
    writeln!(
        source,
        "html {{ color: {}; background: {}; }}",
        theme.text_color.css_hex(),
        theme.background.css_hex()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        "body {{ margin: 0; background: {}; color: {}; font-family: {}; font-size: {}pt; line-height: 1.75; }}",
        theme.background.css_hex(),
        theme.text_color.css_hex(),
        css_font_family(&theme.body_family, "serif"),
        number(theme.body_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        "main {{ box-sizing: border-box; max-width: {viewport_width_px}px; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}"
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "section {{ margin-block: 2.5rem; }}")
        .expect("writing to a String cannot fail");
    writeln!(
        source,
        "h2 {{ margin: 0 0 1rem; color: {}; font-family: {}; font-size: {}pt; line-height: 1.3; }}",
        theme.accent_color.css_hex(),
        css_font_family(&theme.heading_family, "serif"),
        number(theme.heading_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "p {{ margin: 0 0 1rem; }}").expect("writing to a String cannot fail");
    writeln!(source, "a {{ color: {}; }}", theme.accent_color.css_hex())
        .expect("writing to a String cannot fail");
    writeln!(
        source,
        ".note {{ margin: 1rem 0; padding: 0.65rem 0.9rem; border: 1px solid {}; border-radius: 0.35rem; background: {}; color: {}; }}",
        theme.muted_color.css_hex(),
        theme.background.css_hex(),
        theme.text_color.css_hex()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        ".note summary {{ cursor: pointer; color: {}; font-size: {}pt; }}",
        theme.accent_color.css_hex(),
        number(theme.note_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "figure {{ margin: 1.5rem 0; }}").expect("writing to a String cannot fail");
    writeln!(source, "figure img {{ max-width: 100%; height: auto; }}")
        .expect("writing to a String cannot fail");
    writeln!(
        source,
        "figcaption {{ margin-top: 0.4rem; color: {}; font-size: {}pt; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        ".formula {{ padding: 0.75rem 0.9rem; border-left: 0.2rem solid {}; background: {}; }}",
        theme.accent_color.css_hex(),
        theme.background.css_hex()
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        ".formula math {{ display: block; color: {}; font-family: {}; font-size: {}pt; }}",
        theme.text_color.css_hex(),
        css_font_family(&theme.formula_family, "math"),
        number(theme.body_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(
        source,
        ".formula-alt {{ display: block; margin-top: 0.35rem; color: {}; font-size: {}pt; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )
    .expect("writing to a String cannot fail");
    writeln!(source, "</style>").expect("writing to a String cannot fail");
    writeln!(source, "</head>").expect("writing to a String cannot fail");
    writeln!(source, "<body>").expect("writing to a String cannot fail");
    writeln!(source, "<main>").expect("writing to a String cannot fail");

    for section in &document.sections {
        let section_id = escape_attr(section.id.as_str());
        let heading_id = format!("_if_heading_{section_id}");
        writeln!(
            source,
            "<section id=\"{section_id}\" data-content-id=\"{section_id}\" aria-labelledby=\"{heading_id}\">"
        )
        .expect("writing to a String cannot fail");
        writeln!(
            source,
            "<h2 id=\"{heading_id}\">{}</h2>",
            escape_html(&section.title)
        )
        .expect("writing to a String cannot fail");

        for block in &section.blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    let content = inline_html(&paragraph.content);
                    writeln!(
                        source,
                        "<p id=\"{}\" data-content-id=\"{}\">{content}</p>",
                        escape_attr(paragraph.id.as_str()),
                        escape_attr(paragraph.id.as_str())
                    )
                    .expect("writing to a String cannot fail");
                }
                Block::Note(note) => {
                    let content = inline_html(&note.content);
                    writeln!(
                        source,
                        "<details id=\"{}\" class=\"note\" data-content-id=\"{}\"><summary>注释</summary><p>{content}</p></details>",
                        escape_attr(note.id.as_str()),
                        escape_attr(note.id.as_str())
                    )
                    .expect("writing to a String cannot fail");
                }
                Block::Figure(figure) => {
                    let id = escape_attr(figure.id.as_str());
                    let alt = escape_attr(&figure.alt);
                    let path = escape_attr(figure.path.as_str());
                    writeln!(
                        source,
                        "<figure id=\"{id}\" data-content-id=\"{id}\"><img src=\"{path}\" alt=\"{alt}\"><figcaption>{}</figcaption></figure>",
                        escape_html(&figure.alt)
                    )
                    .expect("writing to a String cannot fail");
                }
                Block::Formula(formula) => {
                    let id = escape_attr(formula.id.as_str());
                    let alt = escape_attr(&formula.alt);
                    writeln!(
                        source,
                        "<figure id=\"{id}\" class=\"formula\" data-content-id=\"{id}\"><math display=\"block\" aria-label=\"{alt}\">{}</math><span class=\"formula-alt\">{}</span></figure>",
                        mathml(&formula.expr),
                        escape_html(&formula.alt)
                    )
                    .expect("writing to a String cannot fail");
                }
            }
        }

        writeln!(source, "</section>").expect("writing to a String cannot fail");
    }

    writeln!(source, "</main>").expect("writing to a String cannot fail");
    writeln!(source, "</body>").expect("writing to a String cannot fail");
    writeln!(source, "</html>").expect("writing to a String cannot fail");

    Ok(HtmlEdition {
        source,
        layout: LayoutMap::from_document(document, EditionKind::SemanticHtml, theme, *profile),
    })
}

fn inline_html(inlines: &[Inline]) -> String {
    let mut content = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => content.push_str(&escape_html(text)),
            Inline::Reference { label, target, .. } => {
                write!(
                    content,
                    "<a href=\"#{}\">{}</a>",
                    escape_attr(target.as_str()),
                    escape_html(label)
                )
                .expect("writing to a String cannot fail");
            }
        }
    }
    content
}

fn mathml(expr: &FormulaExpr) -> String {
    format!("<mrow>{}</mrow>", mathml_sequence(expr))
}

fn mathml_operand(expr: &FormulaExpr, position: Position) -> String {
    if expr.needs_parentheses(position) {
        mathml_parentheses(expr)
    } else {
        mathml_element(expr)
    }
}

fn mathml_parentheses(expr: &FormulaExpr) -> String {
    format!("<mrow><mo>(</mo>{}<mo>)</mo></mrow>", mathml_sequence(expr))
}

fn mathml_element(expr: &FormulaExpr) -> String {
    match expr {
        FormulaExpr::Number(value) => format!("<mn>{}</mn>", escape_html(value)),
        FormulaExpr::Identifier(name) => format!("<mi>{}</mi>", escape_html(name)),
        FormulaExpr::Binary {
            op: BinaryOp::Divide,
            left: numerator,
            right: denominator,
        }
        | FormulaExpr::Fraction {
            numerator,
            denominator,
        } => format!(
            "<mfrac>{}{}</mfrac>",
            mathml_element(numerator),
            mathml_element(denominator)
        ),
        FormulaExpr::Binary { .. } | FormulaExpr::Unary { .. } => mathml(expr),
        FormulaExpr::Script { base, sub, sup } => {
            let base = mathml_operand(base, Position::Base);
            match (sub, sup) {
                (Some(sub), Some(sup)) => format!(
                    "<msubsup>{base}{}{}</msubsup>",
                    mathml_element(sub),
                    mathml_element(sup)
                ),
                (Some(sub), None) => {
                    format!("<msub>{base}{}</msub>", mathml_element(sub))
                }
                (None, Some(sup)) => {
                    format!("<msup>{base}{}</msup>", mathml_element(sup))
                }
                (None, None) => unreachable!("scripts validated before emission"),
            }
        }
        FormulaExpr::Group { delimiter, expr } => match delimiter {
            GroupDelimiter::Parentheses => mathml_parentheses(expr),
            GroupDelimiter::Braces => mathml_element(expr),
        },
        FormulaExpr::Sqrt(expr) => {
            format!("<msqrt>{}</msqrt>", mathml_element(expr))
        }
        FormulaExpr::Function { name, argument } => format!(
            "<mrow><mi>{}</mi><mo>(</mo>{}<mo>)</mo></mrow>",
            escape_html(name.as_str()),
            mathml_sequence(argument)
        ),
    }
}

fn mathml_sequence(expr: &FormulaExpr) -> String {
    match expr.unbraced() {
        FormulaExpr::Unary { op, operand } => format!(
            "<mo>{}</mo>{}",
            escape_html(op.as_str()),
            mathml_operand(operand, Position::Sign)
        ),
        expr @ FormulaExpr::Binary {
            op: BinaryOp::Divide,
            ..
        } => mathml_element(expr),
        FormulaExpr::Binary { op, left, right } => format!(
            "{}<mo>{}</mo>{}",
            mathml_operand(left, Position::Left(*op)),
            escape_html(op.as_str()),
            mathml_operand(right, Position::Right(*op))
        ),
        expr => mathml_element(expr),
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

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            character => escaped.push(character),
        }
    }
    escaped
}

fn escape_attr(value: &str) -> String {
    escape_html(value)
}

fn css_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '<' => escaped.push_str("\\3c "),
            '>' => escaped.push_str("\\3e "),
            '&' => escaped.push_str("\\26 "),
            character if character.is_control() => {
                write!(escaped, "\\{:x} ", u32::from(character))
                    .expect("writing to a String cannot fail");
            }
            character => escaped.push(character),
        }
    }
    escaped.push('"');
    escaped
}

fn css_font_family(family: &str, generic: &str) -> String {
    format!("{}, {generic}", css_string(family))
}
