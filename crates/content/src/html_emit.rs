//! Semantic HTML edition emitter for the restricted content model.
//!
//! Every author-controlled string is HTML-escaped for its target context.
//! Theme strings used inside the generated stylesheet are CSS-string escaped,
//! and all semantic elements keep their explicit content ID as their anchor.

use crate::formula::Position;
use crate::{
    BinaryOp, Block, ChapterBlock, ChapterDocument, ChapterImageTable, Document, EditionError,
    EditionKind, FormulaExpr, GroupDelimiter, ImagePath, Inline, LayoutMap, LayoutProfile, Ratio,
    ResolvedRecipe, StyleRole, Theme,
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

/// Select the opt-in recipe Web projection without changing the legacy path.
#[derive(Clone, Copy)]
enum WebTarget<'a> {
    Legacy,
    Recipe {
        recipe: &'a ResolvedRecipe,
        web_scale: f32,
    },
}

/// Recipe-derived CSS values shared by both semantic Web content models.
///
/// The body size is the only value that receives `web_scale`; every other
/// role is expressed in body em so a role is never magnified twice. Values
/// are formatted as bounded decimal CSS numbers, not interpolated user text.
struct RecipeWebStyle {
    body_font_size_rem: String,
    measure_em: i32,
    line_height: String,
    first_line_indent_em: String,
    space_after_em: String,
    heading1_em: String,
    heading2_em: String,
    heading3_em: String,
    caption_em: String,
    note_em: String,
    display_math_description_em: String,
}

impl RecipeWebStyle {
    fn new(recipe: &ResolvedRecipe, web_scale: f32) -> Result<Self, EditionError> {
        if !web_scale.is_finite() || web_scale <= 0.0 {
            return Err(EditionError::InvalidConfig {
                field: "web_scale",
                message: "must be positive and finite",
            });
        }
        let roles = recipe.roles();
        let body_cpt = roles.style(StyleRole::Body).size_cpt;
        let h1_cpt = roles.style(StyleRole::Heading1).size_cpt;
        let h2_cpt = roles.style(StyleRole::Heading2).size_cpt;
        let h3_cpt = roles.style(StyleRole::Heading3).size_cpt;
        if !(h1_cpt > h2_cpt && h2_cpt > h3_cpt && h3_cpt >= body_cpt) {
            return Err(EditionError::InvalidConfig {
                field: "recipe heading order",
                message: "requires h1 > h2 > h3 >= body after rounding",
            });
        }
        let plan = recipe.web_plan();
        let body_rem = plan.body_font_size_rem().to_f64() * f64::from(web_scale);
        let body_font_size_rem =
            css_scaled_number(body_rem).ok_or(EditionError::InvalidConfig {
                field: "web_scale",
                message: "must produce a representable Web body font size",
            })?;
        if body_font_size_rem == "0" {
            return Err(EditionError::InvalidConfig {
                field: "web_scale",
                message: "must produce a nonzero Web body font size",
            });
        }
        let relative = plan.roles();
        Ok(Self {
            body_font_size_rem,
            measure_em: plan.measure_em(),
            line_height: css_ratio_number(plan.line_height()).ok_or(
                EditionError::InvalidConfig {
                    field: "recipe Web line height",
                    message: "must be a nonnegative rational number",
                },
            )?,
            first_line_indent_em: css_ratio_number(relative.style(StyleRole::Body).first_line_em)
                .ok_or(EditionError::InvalidConfig {
                field: "recipe Web first-line indent",
                message: "must be a nonnegative rational number",
            })?,
            space_after_em: css_ratio_number(relative.style(StyleRole::Body).space_after_em)
                .ok_or(EditionError::InvalidConfig {
                    field: "recipe Web paragraph spacing",
                    message: "must be a nonnegative rational number",
                })?,
            heading1_em: css_ratio_number(relative.style(StyleRole::Heading1).size_em).ok_or(
                EditionError::InvalidConfig {
                    field: "recipe Web h1 ratio",
                    message: "must be a positive rational number",
                },
            )?,
            heading2_em: css_ratio_number(relative.style(StyleRole::Heading2).size_em).ok_or(
                EditionError::InvalidConfig {
                    field: "recipe Web h2 ratio",
                    message: "must be a positive rational number",
                },
            )?,
            heading3_em: css_ratio_number(relative.style(StyleRole::Heading3).size_em).ok_or(
                EditionError::InvalidConfig {
                    field: "recipe Web h3 ratio",
                    message: "must be a positive rational number",
                },
            )?,
            caption_em: css_ratio_number(relative.style(StyleRole::Caption).size_em).ok_or(
                EditionError::InvalidConfig {
                    field: "recipe Web caption ratio",
                    message: "must be a positive rational number",
                },
            )?,
            note_em: css_ratio_number(relative.style(StyleRole::NoteBody).size_em).ok_or(
                EditionError::InvalidConfig {
                    field: "recipe Web note ratio",
                    message: "must be a positive rational number",
                },
            )?,
            display_math_description_em: css_ratio_number(
                relative.style(StyleRole::DisplayMathDescription).size_em,
            )
            .ok_or(EditionError::InvalidConfig {
                field: "recipe Web formula description ratio",
                message: "must be a positive rational number",
            })?,
        })
    }
}

fn css_ratio_number(ratio: Ratio) -> Option<String> {
    css_decimal(ratio.numerator(), ratio.denominator())
}

/// Format a validated nonnegative rational as a CSS number with six decimal
/// places at most, rounding half up and trimming insignificant zeros.
fn css_decimal(numerator: i64, denominator: i64) -> Option<String> {
    if numerator < 0 || denominator <= 0 {
        return None;
    }
    const SCALE: i128 = 1_000_000;
    let scaled = i128::from(numerator).checked_mul(SCALE)?;
    let denominator = i128::from(denominator);
    let rounded = scaled
        .checked_mul(2)?
        .checked_add(denominator)?
        .checked_div(denominator.checked_mul(2)?)?;
    let integer = rounded / SCALE;
    let fraction = rounded % SCALE;
    let mut text = integer.to_string();
    if fraction != 0 {
        text.push('.');
        let digits = format!("{fraction:06}");
        text.push_str(digits.trim_end_matches('0'));
    }
    Some(text)
}

/// Format a finite positive scaled size with six decimal places at most.
fn css_scaled_number(value: f64) -> Option<String> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let mut text = format!("{value:.6}");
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
    Some(text)
}

fn write_recipe_page_css(
    source: &mut HtmlBuffer,
    theme: &Theme,
    style: &RecipeWebStyle,
) -> Result<(), EditionError> {
    writeln!(
        source,
        "html {{ color: {}; background: {}; }}",
        theme.text_color.css_hex(),
        theme.background.css_hex()
    )?;
    writeln!(
        source,
        "body {{ margin: 0; background: {}; color: {}; font-family: {}; font-size: {}rem; line-height: {}; }}",
        theme.background.css_hex(),
        theme.text_color.css_hex(),
        css_font_family(&theme.body_family, "serif"),
        style.body_font_size_rem,
        style.line_height
    )?;
    writeln!(
        source,
        "main {{ box-sizing: border-box; width: 100%; max-width: {}em; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}",
        style.measure_em
    )?;
    Ok(())
}

fn write_recipe_body_css(
    source: &mut HtmlBuffer,
    style: &RecipeWebStyle,
) -> Result<(), EditionError> {
    writeln!(source, "p {{ margin: 0; }}")?;
    writeln!(
        source,
        "section > p {{ text-indent: {}em; overflow-wrap: anywhere; overflow-x: auto; }}",
        style.first_line_indent_em
    )?;
    writeln!(
        source,
        "section > p + p {{ margin-top: {}em; }}",
        style.space_after_em
    )?;
    Ok(())
}

/// Emit a semantic HTML edition with relative image references.
pub fn emit_html(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
) -> Result<HtmlEdition, EditionError> {
    emit(
        document,
        theme,
        profile,
        WebTarget::Legacy,
        None,
        usize::MAX,
    )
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
        WebTarget::Legacy,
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
        WebTarget::Legacy,
        Some(Images::Mixed(images)),
        max_bytes,
    )
}

/// Emit a recipe-driven semantic HTML edition with relative image references.
///
/// The resolved recipe supplies Web role sizes and the body-relative measure,
/// while `web_scale` scales only the body rem size. Paper geometry is never
/// emitted. The caller must supply a Web [`LayoutProfile`]; its viewport width
/// is validated but is not used as a fixed CSS width.
pub fn emit_recipe_html(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    recipe: &ResolvedRecipe,
    web_scale: f32,
) -> Result<HtmlEdition, EditionError> {
    emit(
        document,
        theme,
        profile,
        WebTarget::Recipe { recipe, web_scale },
        None,
        usize::MAX,
    )
}

/// Embed validated PNG resources in a recipe-driven Markdown Web edition.
pub fn emit_recipe_html_with_pngs(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    recipe: &ResolvedRecipe,
    web_scale: f32,
    images: &HashMap<ImagePath, EmbeddedPng>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    emit(
        document,
        theme,
        profile,
        WebTarget::Recipe { recipe, web_scale },
        Some(Images::Png(images)),
        max_bytes,
    )
}

/// Embed validated PNG/JPEG resources in a recipe-driven Markdown Web edition.
pub fn emit_recipe_html_with_images(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    recipe: &ResolvedRecipe,
    web_scale: f32,
    images: &HashMap<ImagePath, EmbeddedImage>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    emit(
        document,
        theme,
        profile,
        WebTarget::Recipe { recipe, web_scale },
        Some(Images::Mixed(images)),
        max_bytes,
    )
}

const CHAPTER_TOC_ID: &str = "_if_chapter_toc";
const CHAPTER_HEADING_PREFIX: &str = "_if_chapter_heading_";
const CHAPTER_TABLE_DESCRIPTION: &str = "表格图像，不能传达图内单元格。";

/// Emit a portable semantic HTML edition from a validated chapter tree.
///
/// The outline is rendered as nested `section` landmarks, matching `h1`–`h3`
/// headings and a nested navigable table of contents. Every image part comes
/// from the caller-supplied validated [`EmbeddedImage`] map and is charged in
/// full for every occurrence against `max_bytes`, including repeated paths.
/// No input roles, classes, events, styles or raw markup are copied.
pub fn emit_chapter_html(
    chapter: &ChapterDocument,
    theme: &Theme,
    profile: &LayoutProfile,
    images: &HashMap<ImagePath, EmbeddedImage>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    emit_chapter(
        chapter,
        theme,
        profile,
        WebTarget::Legacy,
        images,
        max_bytes,
    )
}

/// Emit a recipe-driven semantic HTML edition from a validated chapter tree.
///
/// Chapter headings use the resolved `H`, `round((2H + B) / 3)` and
/// `round((H + 2B) / 3)` roles; table captions use `C`. The body rem size is
/// the recipe body ratio multiplied by `web_scale`; the outer width stays in
/// body em and includes the two `1.25rem` paddings. The supplied image map is
/// consumed exactly like the legacy chapter emitter, including per-occurrence
/// Base64 accounting against `max_bytes`.
pub fn emit_chapter_recipe_html(
    chapter: &ChapterDocument,
    theme: &Theme,
    profile: &LayoutProfile,
    recipe: &ResolvedRecipe,
    web_scale: f32,
    images: &HashMap<ImagePath, EmbeddedImage>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    emit_chapter(
        chapter,
        theme,
        profile,
        WebTarget::Recipe { recipe, web_scale },
        images,
        max_bytes,
    )
}

fn emit_chapter(
    chapter: &ChapterDocument,
    theme: &Theme,
    profile: &LayoutProfile,
    web: WebTarget<'_>,
    images: &HashMap<ImagePath, EmbeddedImage>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    theme.validate()?;
    let viewport_width_px = profile.validate_web()?;
    let recipe_style = match web {
        WebTarget::Legacy => None,
        WebTarget::Recipe { recipe, web_scale } => Some(RecipeWebStyle::new(recipe, web_scale)?),
    };
    let title = chapter
        .sections()
        .first()
        .map_or("InkFacet", |section| section.title());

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
    if let Some(style) = &recipe_style {
        write_recipe_page_css(&mut source, theme, style)?;
        writeln!(
            source,
            "nav {{ margin: 0 0 2rem; padding: 0.75rem 1rem; border: 1px solid {}; border-radius: 0.35rem; background: {}; overflow-wrap: anywhere; }}",
            theme.muted_color.css_hex(),
            theme.background.css_hex()
        )?;
        writeln!(
            source,
            "nav ol {{ margin: 0.35rem 0 0; padding-left: 1.25rem; }}"
        )?;
        writeln!(
            source,
            "nav > ol {{ margin: 0; padding-left: 0; list-style: none; }}"
        )?;
        writeln!(source, "nav li {{ margin: 0.2rem 0; }}")?;
        writeln!(
            source,
            "nav a {{ color: {}; }}",
            theme.accent_color.css_hex()
        )?;
        writeln!(source, "section {{ margin-block: 2.5rem; }}")?;
        writeln!(source, "section section {{ margin-block: 1.75rem 0; }}")?;
        writeln!(
            source,
            "h1, h2, h3 {{ margin: 0 0 1rem; color: {}; font-family: {}; line-height: 1.3; overflow-wrap: anywhere; }}",
            theme.accent_color.css_hex(),
            css_font_family(&theme.heading_family, "serif")
        )?;
        writeln!(source, "h1 {{ font-size: {}em; }}", style.heading1_em)?;
        writeln!(source, "h2 {{ font-size: {}em; }}", style.heading2_em)?;
        writeln!(source, "h3 {{ font-size: {}em; }}", style.heading3_em)?;
        write_recipe_body_css(&mut source, style)?;
        writeln!(source, "a {{ color: {}; }}", theme.accent_color.css_hex())?;
        writeln!(source, "figure {{ margin: 1.5rem 0; }}")?;
        writeln!(
            source,
            "figcaption {{ margin: 0 0 0.6rem; color: {}; font-size: {}em; overflow-wrap: anywhere; }}",
            theme.muted_color.css_hex(),
            style.caption_em
        )?;
        writeln!(
            source,
            "figure img {{ display: block; max-width: 100%; height: auto; margin: 0.5rem 0 0; }}"
        )?;
    } else {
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
            "main {{ box-sizing: border-box; width: 100%; max-width: {viewport_width_px}px; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}"
        )?;
        writeln!(
            source,
            "nav {{ margin: 0 0 2rem; padding: 0.75rem 1rem; border: 1px solid {}; border-radius: 0.35rem; background: {}; overflow-wrap: anywhere; }}",
            theme.muted_color.css_hex(),
            theme.background.css_hex()
        )?;
        writeln!(
            source,
            "nav ol {{ margin: 0.35rem 0 0; padding-left: 1.25rem; }}"
        )?;
        writeln!(
            source,
            "nav > ol {{ margin: 0; padding-left: 0; list-style: none; }}"
        )?;
        writeln!(source, "nav li {{ margin: 0.2rem 0; }}")?;
        writeln!(
            source,
            "nav a {{ color: {}; }}",
            theme.accent_color.css_hex()
        )?;
        writeln!(source, "section {{ margin-block: 2.5rem; }}")?;
        writeln!(source, "section section {{ margin-block: 1.75rem 0; }}")?;
        writeln!(
            source,
            "h1, h2, h3 {{ margin: 0 0 1rem; color: {}; font-family: {}; line-height: 1.3; overflow-wrap: anywhere; }}",
            theme.accent_color.css_hex(),
            css_font_family(&theme.heading_family, "serif")
        )?;
        writeln!(
            source,
            "h1 {{ font-size: {}pt; }}",
            number(theme.heading_size_pt)
        )?;
        writeln!(
            source,
            "h2 {{ font-size: {}pt; }}",
            number(theme.heading_size_pt * 0.8)
        )?;
        writeln!(
            source,
            "h3 {{ font-size: {}pt; }}",
            number(theme.heading_size_pt * 0.68)
        )?;
        writeln!(
            source,
            "p {{ margin: 0 0 1rem; overflow-wrap: anywhere; overflow-x: auto; }}"
        )?;
        writeln!(source, "a {{ color: {}; }}", theme.accent_color.css_hex())?;
        writeln!(source, "figure {{ margin: 1.5rem 0; }}")?;
        writeln!(
            source,
            "figcaption {{ margin: 0 0 0.6rem; color: {}; font-size: {}pt; overflow-wrap: anywhere; }}",
            theme.muted_color.css_hex(),
            number(theme.note_size_pt)
        )?;
        writeln!(
            source,
            "figure img {{ display: block; max-width: 100%; height: auto; margin: 0.5rem 0 0; }}"
        )?;
    }
    writeln!(source, "</style>")?;
    writeln!(source, "</head>")?;
    writeln!(source, "<body>")?;
    writeln!(source, "<main>")?;

    write_chapter_outline(&mut source, chapter)?;

    let embedded = Images::Mixed(images);
    let mut open_sections = Vec::new();
    for (index, section) in chapter.sections().iter().enumerate() {
        let parent = section.parent();
        while open_sections.last().copied() != parent {
            let Some(_) = open_sections.pop() else {
                return Err(EditionError::InvalidConfig {
                    field: "chapter hierarchy",
                    message: "section parent is not open in outline order",
                });
            };
            writeln!(source, "</section>")?;
        }

        let id = escape_attr(section.id().as_str());
        let heading_id_value = chapter_heading_id(section);
        let heading_id = escape_attr(&heading_id_value);
        let heading = match section.level() {
            1 => "h1",
            2 => "h2",
            3 => "h3",
            _ => {
                return Err(EditionError::InvalidConfig {
                    field: "chapter heading level",
                    message: "section level must be 1, 2 or 3",
                });
            }
        };
        writeln!(
            source,
            "<section id=\"{id}\" data-content-id=\"{id}\" aria-labelledby=\"{heading_id}\">"
        )?;
        writeln!(
            source,
            "<{heading} id=\"{heading_id}\">{}</{heading}>",
            escape_html(section.title())
        )?;

        for block in section.blocks() {
            match block {
                ChapterBlock::Paragraph(paragraph) => {
                    let id = escape_attr(paragraph.id().as_str());
                    let content = inline_html(paragraph.content());
                    writeln!(
                        source,
                        "<p id=\"{id}\" data-content-id=\"{id}\">{content}</p>"
                    )?;
                }
                ChapterBlock::ImageTable(table) => {
                    write_chapter_table(&mut source, table, &embedded)?;
                }
            }
        }
        open_sections.push(index);
    }
    while open_sections.pop().is_some() {
        writeln!(source, "</section>")?;
    }

    writeln!(source, "</main>")?;
    writeln!(source, "</body>")?;
    writeln!(source, "</html>")?;

    Ok(HtmlEdition {
        source: source.text,
        layout: LayoutMap::from_chapter(chapter, EditionKind::SemanticHtml, theme, *profile),
    })
}

fn chapter_heading_id(section: &crate::ChapterSection) -> String {
    format!("{CHAPTER_HEADING_PREFIX}{}", section.id().as_str())
}

fn write_chapter_outline(
    source: &mut HtmlBuffer,
    chapter: &ChapterDocument,
) -> Result<(), EditionError> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); chapter.sections().len()];
    let mut roots = Vec::new();
    for (index, section) in chapter.sections().iter().enumerate() {
        match section.parent() {
            Some(parent) if parent < chapter.sections().len() => children[parent].push(index),
            Some(_) => {
                return Err(EditionError::InvalidConfig {
                    field: "chapter hierarchy",
                    message: "section parent index is out of range",
                });
            }
            None => roots.push(index),
        }
    }
    writeln!(source, "<nav id=\"{CHAPTER_TOC_ID}\" aria-label=\"目录\">")?;
    write_chapter_outline_level(source, chapter, &roots, &children)?;
    writeln!(source, "</nav>")?;
    Ok(())
}

fn write_chapter_outline_level(
    source: &mut HtmlBuffer,
    chapter: &ChapterDocument,
    indices: &[usize],
    children: &[Vec<usize>],
) -> Result<(), EditionError> {
    writeln!(source, "<ol>")?;
    for &index in indices {
        let section = &chapter.sections()[index];
        writeln!(
            source,
            "<li><a href=\"#{}\">{}</a>",
            escape_attr(section.id().as_str()),
            escape_html(section.title())
        )?;
        if !children[index].is_empty() {
            write_chapter_outline_level(source, chapter, &children[index], children)?;
        }
        writeln!(source, "</li>")?;
    }
    writeln!(source, "</ol>")?;
    Ok(())
}

fn write_chapter_table(
    source: &mut HtmlBuffer,
    table: &ChapterImageTable,
    images: &Images<'_>,
) -> Result<(), EditionError> {
    let id = escape_attr(table.id().as_str());
    writeln!(
        source,
        "<figure id=\"{id}\" data-content-id=\"{id}\" data-source-kind=\"table\">"
    )?;
    writeln!(
        source,
        "<figcaption>{}</figcaption>",
        escape_html(table.caption())
    )?;
    let multiple = table.parts().len() > 1;
    for (index, part) in table.parts().iter().enumerate() {
        let ordinal = index + 1;
        let (prefix, payload) = images.get(part.path())?;
        let alt = if multiple {
            format!("{} 第 {ordinal} 片", table.caption())
        } else {
            table.caption().to_string()
        };
        let path = escape_attr(part.path().as_str());
        let alt = escape_attr(&alt);
        writeln!(
            source,
            "<img src=\"{prefix}{payload}\" alt=\"{alt}\" data-source-kind=\"table\" data-source-path=\"{path}\" aria-description=\"{CHAPTER_TABLE_DESCRIPTION}\">"
        )?;
    }
    writeln!(source, "</figure>")?;
    Ok(())
}

fn emit(
    document: &Document,
    theme: &Theme,
    profile: &LayoutProfile,
    web: WebTarget<'_>,
    images: Option<Images<'_>>,
    max_bytes: usize,
) -> Result<HtmlEdition, EditionError> {
    theme.validate()?;
    let viewport_width_px = profile.validate_web()?;
    document.validate().map_err(EditionError::InvalidDocument)?;
    let recipe_style = match web {
        WebTarget::Legacy => None,
        WebTarget::Recipe { recipe, web_scale } => Some(RecipeWebStyle::new(recipe, web_scale)?),
    };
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
    if let Some(style) = &recipe_style {
        write_recipe_page_css(&mut source, theme, style)?;
        writeln!(source, "section {{ margin-block: 2.5rem; }}")?;
        writeln!(
            source,
            "h2 {{ margin: 0 0 1rem; color: {}; font-family: {}; font-size: {}em; line-height: 1.3; overflow-wrap: anywhere; }}",
            theme.accent_color.css_hex(),
            css_font_family(&theme.heading_family, "serif"),
            style.heading1_em
        )?;
        write_recipe_body_css(&mut source, style)?;
        writeln!(source, "a {{ color: {}; }}", theme.accent_color.css_hex())?;
        writeln!(
            source,
            ".note {{ margin: 1rem 0; padding: 0.65rem 0.9rem; border: 1px solid {}; border-radius: 0.35rem; background: {}; color: {}; font-size: {}em; }}",
            theme.muted_color.css_hex(),
            theme.background.css_hex(),
            theme.text_color.css_hex(),
            style.note_em
        )?;
        writeln!(
            source,
            ".note summary {{ cursor: pointer; color: {}; }}",
            theme.accent_color.css_hex()
        )?;
        writeln!(source, "figure {{ margin: 1.5rem 0; }}")?;
        writeln!(source, "figure img {{ max-width: 100%; height: auto; }}")?;
        writeln!(
            source,
            "figcaption {{ margin-top: 0.4rem; color: {}; font-size: {}em; overflow-wrap: anywhere; }}",
            theme.muted_color.css_hex(),
            style.caption_em
        )?;
        writeln!(
            source,
            ".formula {{ box-sizing: border-box; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain; padding: 0.75rem 0.9rem; border-left: 0.2rem solid {}; background: {}; }}",
            theme.accent_color.css_hex(),
            theme.background.css_hex()
        )?;
        writeln!(
            source,
            ".formula math {{ display: block; width: max-content; min-width: 100%; max-width: none; color: {}; font-family: {}; font-size: 1em; }}",
            theme.text_color.css_hex(),
            css_font_family(&theme.formula_family, "math")
        )?;
        writeln!(
            source,
            ".formula-alt {{ display: block; margin-top: 0.35rem; color: {}; font-size: {}em; }}",
            theme.muted_color.css_hex(),
            style.display_math_description_em
        )?;
        writeln!(
            source,
            "math[display=\"inline\"] {{ font-family: {}; font-size: 1em; color: {}; }}",
            css_font_family(&theme.formula_family, "math"),
            theme.text_color.css_hex()
        )?;
    } else {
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
    }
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
