//! Semantic HTML edition emitter for the restricted content model.
//!
//! Every author-controlled string is HTML-escaped for its target context.
//! Theme strings used inside the generated stylesheet are CSS-string escaped,
//! and all semantic elements keep their explicit content ID as their anchor.

use crate::formula::Position;
use crate::{
    BinaryOp, Block, Document, EditionError, EditionKind, FormulaExpr, GroupDelimiter, ImagePath,
    Inline, LayoutMap, LayoutProfile, Theme,
};
use std::{
    collections::HashMap,
    fmt::{self, Write as _},
};

/// A generated semantic HTML document and its content-to-anchor layout map.
#[derive(Clone, Debug, PartialEq)]
pub struct HtmlEdition {
    pub source: String,
    pub layout: LayoutMap,
}

/// A standard Base64 payload for a PNG already validated by the caller.
pub struct EmbeddedPng(String);

impl EmbeddedPng {
    /// Check the encoded PNG signature and attribute-safe alphabet. The caller
    /// must decode and validate the image before encoding it for delivery.
    pub fn from_base64(payload: String) -> Result<Self, EditionError> {
        let data = payload.trim_end_matches('=');
        // The PNG signature and the start of the mandatory IHDR chunk.
        if !payload.starts_with("iVBORw0KGgoAAAANSUhE")
            || !payload.len().is_multiple_of(4)
            || payload.len() - data.len() > 2
            || !data
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        {
            return Err(EditionError::InvalidConfig {
                field: "embedded PNG",
                message: "expected a Base64 PNG payload",
            });
        }
        Ok(Self(payload))
    }
}

/// Portable image with a fixed, non-user-controlled data URL prefix. As with
/// EmbeddedPng, the host validates the compressed stream before Base64 encoding.
pub enum EmbeddedImage {
    Png(EmbeddedPng),
    Jpeg(EmbeddedJpeg),
}
pub struct EmbeddedJpeg(String);

impl EmbeddedImage {
    pub fn jpeg_from_base64(payload: String) -> Result<Self, EditionError> {
        let data = payload.trim_end_matches('=');
        if !payload.starts_with("/9j/")
            || !payload.len().is_multiple_of(4)
            || payload.len() - data.len() > 2
            || !data
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        {
            return Err(EditionError::InvalidConfig {
                field: "embedded JPEG",
                message: "expected a Base64 JPEG payload",
            });
        }
        Ok(Self::Jpeg(EmbeddedJpeg(payload)))
    }
}

enum Images<'a> {
    Png(&'a HashMap<ImagePath, EmbeddedPng>),
    Mixed(&'a HashMap<ImagePath, EmbeddedImage>),
}
impl<'a> Images<'a> {
    fn get(&self, path: &ImagePath) -> Result<(&'static str, &'a str), EditionError> {
        match self {
            Self::Png(m) => m
                .get(path)
                .map(|p| ("data:image/png;base64,", p.0.as_str()))
                .ok_or_else(|| EditionError::MissingPng(path.clone())),
            Self::Mixed(m) => {
                let image = m
                    .get(path)
                    .ok_or_else(|| EditionError::MissingResource(path.clone()))?;
                let suffix = path.as_str().rsplit('.').next().unwrap_or_default();
                match image {
                    EmbeddedImage::Png(p) if suffix.eq_ignore_ascii_case("png") => {
                        Ok(("data:image/png;base64,", &p.0))
                    }
                    EmbeddedImage::Jpeg(p)
                        if suffix.eq_ignore_ascii_case("jpg")
                            || suffix.eq_ignore_ascii_case("jpeg") =>
                    {
                        Ok(("data:image/jpeg;base64,", &p.0))
                    }
                    _ => Err(EditionError::InvalidResource {
                        path: path.clone(),
                        message: "asset extension and validated media disagree",
                    }),
                }
            }
        }
    }
}

struct HtmlBuffer {
    text: String,
    limit: usize,
}

impl fmt::Write for HtmlBuffer {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > self.limit - self.text.len() {
            return Err(fmt::Error);
        }
        self.text.push_str(s);
        Ok(())
    }
}

impl HtmlBuffer {
    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> Result<(), EditionError> {
        fmt::write(self, args).map_err(|_| EditionError::HtmlTooLarge { limit: self.limit })
    }
}

/// Emit a semantic HTML edition with relative image references.
pub fn emit_html(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
) -> Result<HtmlEdition, EditionError> {
    emit(document, theme, profile, None, usize::MAX)
}

/// Embed every figure from the validated asset map. The byte limit includes
/// markup, escaped UTF-8 text and every occurrence of a repeated image.
pub fn emit_html_with_pngs(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    images: &HashMap<ImagePath, EmbeddedPng>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    emit(
        document,
        theme,
        profile,
        Some(Images::Png(images)),
        max_bytes,
    )
}

/// Embed already-validated PNG and JPEG resources, preserving the original bytes.
pub fn emit_html_with_images(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    images: &HashMap<ImagePath, EmbeddedImage>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    emit(
        document,
        theme,
        profile,
        Some(Images::Mixed(images)),
        max_bytes,
    )
}

fn emit(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    images: Option<Images<'_>>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    theme.validate()?;
    let viewport_width_px = profile.validate_web()?;
    document.validate().map_err(EditionError::InvalidDocument)?;
    let title = document
        .sections
        .first()
        .map_or("InkFacet", |section| section.title.as_str());

    let mut source = HtmlBuffer {
        text: String::new(),
        limit: max_bytes,
    };
    writeln!(source, "<!doctype html>")?;
    writeln!(source, "<html lang=\"zh-CN\">")?;
    writeln!(source, "<head>")?;
    writeln!(source, "<meta charset=\"utf-8\">")?;
    writeln!(
        source,
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
    )?;
    writeln!(source, "<title>{}</title>", escape_html(title))?;
    writeln!(source, "<style>")?;
    writeln!(
        source,
        "html {{ color: {}; background: {}; }}",
        theme.text_color.css_hex(),
        theme.background.css_hex()
    )?;
    writeln!(
        source,
        "body {{ margin: 0; background: {}; color: {}; font-family: {}; font-size: {}pt; line-height: 1.75; }}",
        theme.background.css_hex(),
        theme.text_color.css_hex(),
        css_font_family(&theme.body_family, "serif"),
        number(theme.body_size_pt)
    )?;
    writeln!(
        source,
        "main {{ box-sizing: border-box; max-width: {viewport_width_px}px; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}"
    )?;
    writeln!(source, "section {{ margin-block: 2.5rem; }}")?;
    writeln!(
        source,
        "h2 {{ margin: 0 0 1rem; color: {}; font-family: {}; font-size: {}pt; line-height: 1.3; }}",
        theme.accent_color.css_hex(),
        css_font_family(&theme.heading_family, "serif"),
        number(theme.heading_size_pt)
    )?;
    writeln!(source, "p {{ margin: 0 0 1rem; }}")?;
    writeln!(source, "a {{ color: {}; }}", theme.accent_color.css_hex())?;
    writeln!(
        source,
        ".note {{ margin: 1rem 0; padding: 0.65rem 0.9rem; border: 1px solid {}; border-radius: 0.35rem; background: {}; color: {}; }}",
        theme.muted_color.css_hex(),
        theme.background.css_hex(),
        theme.text_color.css_hex()
    )?;
    writeln!(
        source,
        ".note summary {{ cursor: pointer; color: {}; font-size: {}pt; }}",
        theme.accent_color.css_hex(),
        number(theme.note_size_pt)
    )?;
    writeln!(source, "figure {{ margin: 1.5rem 0; }}")?;
    writeln!(source, "figure img {{ max-width: 100%; height: auto; }}")?;
    writeln!(
        source,
        "figcaption {{ margin-top: 0.4rem; color: {}; font-size: {}pt; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )?;
    writeln!(
        source,
        ".formula {{ box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain; padding: 0.75rem 0.9rem; border-left: 0.2rem solid {}; background: {}; }}",
        theme.accent_color.css_hex(),
        theme.background.css_hex()
    )?;
    writeln!(
        source,
        ".formula math {{ display: block; width: max-content; min-width: 100%; max-width: none; color: {}; font-family: {}; font-size: {}pt; }}",
        theme.text_color.css_hex(),
        css_font_family(&theme.formula_family, "math"),
        number(theme.body_size_pt)
    )?;
    writeln!(
        source,
        ".formula-alt {{ display: block; margin-top: 0.35rem; color: {}; font-size: {}pt; }}",
        theme.muted_color.css_hex(),
        number(theme.note_size_pt)
    )?;
    writeln!(
        source,
        "math[display=\"inline\"] {{ font-family: {}; font-size: 1em; color: {}; }}",
        css_font_family(&theme.formula_family, "math"),
        theme.text_color.css_hex()
    )?;
    writeln!(source, "</style>")?;
    writeln!(source, "</head>")?;
    writeln!(source, "<body>")?;
    writeln!(source, "<main>")?;

    for section in &document.sections {
        let section_id = escape_attr(section.id.as_str());
        let heading_id = format_args!("_if_heading_{section_id}");
        writeln!(
            source,
            "<section id=\"{section_id}\" data-content-id=\"{section_id}\" aria-labelledby=\"{heading_id}\">"
        )?;
        writeln!(
            source,
            "<h2 id=\"{heading_id}\">{}</h2>",
            escape_html(&section.title)
        )?;

        for block in &section.blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    let content = inline_html(&paragraph.content);
                    writeln!(
                        source,
                        "<p id=\"{}\" data-content-id=\"{}\">{content}</p>",
                        escape_attr(paragraph.id.as_str()),
                        escape_attr(paragraph.id.as_str())
                    )?;
                }
                Block::Note(note) => {
                    let content = inline_html(&note.content);
                    writeln!(
                        source,
                        "<details id=\"{}\" class=\"note\" data-content-id=\"{}\"><summary>注释</summary><p>{content}</p></details>",
                        escape_attr(note.id.as_str()),
                        escape_attr(note.id.as_str())
                    )?;
                }
                Block::Figure(figure) => {
                    let id = escape_attr(figure.id.as_str());
                    let alt = escape_attr(&figure.alt);
                    let relative = escape_attr(figure.path.as_str());
                    let embedded = images.as_ref().map(|m| m.get(&figure.path)).transpose()?;
                    let url = fmt::from_fn(|f| match embedded {
                        Some((prefix, path)) => write!(f, "{prefix}{path}"),
                        None => write!(f, "{relative}"),
                    });
                    writeln!(
                        source,
                        "<figure id=\"{id}\" data-content-id=\"{id}\"><img src=\"{url}\" alt=\"{alt}\"><figcaption>{}</figcaption></figure>",
                        escape_html(&figure.alt)
                    )?;
                }
                Block::Formula(formula) => {
                    let id = escape_attr(formula.id.as_str());
                    let alt = escape_attr(&formula.alt);
                    writeln!(
                        source,
                        "<figure id=\"{id}\" class=\"formula\" tabindex=\"0\" data-content-id=\"{id}\"><math display=\"block\" aria-label=\"{alt}\">{}</math><span class=\"formula-alt\">{}</span></figure>",
                        mathml(&formula.expr),
                        escape_html(&formula.alt)
                    )?;
                }
            }
        }

        writeln!(source, "</section>")?;
    }

    writeln!(source, "</main>")?;
    writeln!(source, "</body>")?;
    writeln!(source, "</html>")?;

    Ok(HtmlEdition {
        source: source.text,
        layout: LayoutMap::from_document(document, EditionKind::SemanticHtml, theme, *profile),
    })
}

fn inline_html(inlines: &[Inline]) -> impl fmt::Display {
    fmt::from_fn(move |f| {
        for inline in inlines {
            match inline {
                Inline::Text { text, .. } => write!(f, "{}", escape_html(text))?,
                Inline::Reference { label, target, .. } => write!(
                    f,
                    "<a href=\"#{}\" tabindex=\"0\">{}</a>",
                    escape_attr(target.as_str()),
                    escape_html(label)
                )?,
                Inline::Math { alt, expr, .. } => write!(
                    f,
                    "<math display=\"inline\" aria-label=\"{}\">{}</math>",
                    escape_attr(alt),
                    mathml(expr)
                )?,
            }
        }
        Ok(())
    })
}

pub(crate) fn mathml(expr: &FormulaExpr) -> String {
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
        FormulaExpr::RelationChain { .. } => mathml(expr),
        FormulaExpr::Apply { function, argument } => format!(
            "<mrow><mi>{}</mi><mo>(</mo>{}<mo>)</mo></mrow>",
            escape_html(function.as_str()),
            mathml_sequence(argument)
        ),
        FormulaExpr::Sum {
            index,
            lower,
            upper,
            body,
        } => format!(
            "<munderover><mo>∑</mo><mrow><mi>{}</mi><mo>=</mo>{}</mrow>{}</munderover>{}",
            escape_html(index.as_str()),
            mathml_element(lower),
            mathml_element(upper),
            mathml_element(body)
        ),
        FormulaExpr::Points(labels) => format!(
            "<mrow>{}</mrow>",
            labels
                .iter()
                .map(|label| format!("<mi>{}</mi>", escape_html(label)))
                .collect::<String>()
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
        FormulaExpr::RelationChain { terms, relations } => {
            let mut output = String::new();
            for (index, term) in terms.iter().enumerate() {
                if index > 0 {
                    output.push_str("<mo>");
                    output.push_str(&escape_html(relations[index - 1].as_str()).to_string());
                    output.push_str("</mo>");
                }
                let position = if index == 0 {
                    Position::Left(relations[0])
                } else if index + 1 == terms.len() {
                    Position::Right(relations[index - 1])
                } else {
                    Position::Left(relations[index - 1])
                };
                output.push_str(&mathml_operand(term, position));
            }
            output
        }
        expr => mathml_element(expr),
    }
}

pub(crate) fn number(value: f32) -> String {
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

fn escape_html(value: &str) -> impl fmt::Display {
    fmt::from_fn(move |f| {
        for character in value.chars() {
            match character {
                '&' => f.write_str("&amp;")?,
                '<' => f.write_str("&lt;")?,
                '>' => f.write_str("&gt;")?,
                '"' => f.write_str("&quot;")?,
                '\'' => f.write_str("&#39;")?,
                character => f.write_char(character)?,
            }
        }
        Ok(())
    })
}

fn escape_attr(value: &str) -> impl fmt::Display {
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

pub(crate) fn css_font_family(family: &str, generic: &str) -> String {
    format!("{}, {generic}", css_string(family))
}
