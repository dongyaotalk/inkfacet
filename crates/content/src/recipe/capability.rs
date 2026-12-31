//! Validated target plans, role projections, deterministic drawing keys and
//! capability reports for the v1 layout-recipe contract.

use std::fmt::{self, Write};

use super::{
    BuiltinVersion, Ratio, RecipeError, RecipeErrorKind, RecipeField, RecipeFields, RecipeId,
    ResolvedField, ValueSource, round_half_up_positive,
};

/// The three supported v1 projection targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RecipeTarget {
    /// Fixed paper/print target.
    Print,
    /// Reflowable Web target with a body-relative measure.
    Web,
    /// Reflowable EPUB target owned by the reading system.
    Epub,
}

impl RecipeTarget {
    /// Canonical target order in reports.
    pub const ALL: [Self; 3] = [Self::Print, Self::Web, Self::Epub];

    /// Canonical target token used in reports and drawing keys.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Print => "print",
            Self::Web => "web",
            Self::Epub => "EPUB",
        }
    }
}

impl fmt::Display for RecipeTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A deterministic drawing key for one target.
///
/// Keys are canonical UTF-8 derived solely from effective target-relevant
/// values and schema version. They exclude recipe id, base version, field
/// provenance and any whole-file digest. They are therefore stable across
/// equivalent resolutions and independent of process-local hashing.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DrawingKey(String);

impl DrawingKey {
    fn for_target(target: RecipeTarget, schema_version: u32, fields: &[(&str, i32)]) -> Self {
        let mut key = format!("{}|schema={schema_version}", target.as_str());
        for (name, value) in fields {
            write!(key, "|{name}={value}").expect("writing to String cannot fail");
        }
        Self(key)
    }

    /// Canonical key text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Canonical key bytes.
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Display for DrawingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A layout identity: recipe id plus base and target drawing key.
///
/// This is intentionally distinct from [`crate::ContentId`], locator resource
/// identities and document revisions. A recipe id never replaces content
/// identity or a saved location's resource revision.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayoutIdentity {
    schema_version: u32,
    recipe_id: RecipeId,
    base: BuiltinVersion,
    target: RecipeTarget,
    drawing_key: DrawingKey,
}

impl LayoutIdentity {
    /// Recipe schema version.
    pub const fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Layout recipe id (not a content id).
    pub fn recipe_id(&self) -> &RecipeId {
        &self.recipe_id
    }

    /// Pinned built-in base.
    pub const fn base(&self) -> BuiltinVersion {
        self.base
    }

    /// Target represented by this identity.
    pub const fn target(&self) -> RecipeTarget {
        self.target
    }

    /// Target-specific effective drawing key.
    pub fn drawing_key(&self) -> &DrawingKey {
        &self.drawing_key
    }
}

/// Typography/geometry roles that can receive resolved values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StyleRole {
    /// Ordinary paragraph body.
    Body,
    /// First-level chapter heading; also the single legacy Markdown heading.
    Heading1,
    /// Second-level chapter heading: `round((2H + B) / 3)`.
    Heading2,
    /// Third-level chapter heading: `round((H + 2B) / 3)`.
    Heading3,
    /// Image/table-group captions, sized only by C.
    Caption,
    /// Note body, sized `round(5B / 6)`.
    NoteBody,
    /// Standalone display-math description, sized `round(5B / 6)`.
    DisplayMathDescription,
}

impl StyleRole {
    /// Canonical role order.
    pub const ALL: [Self; 7] = [
        Self::Body,
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::Caption,
        Self::NoteBody,
        Self::DisplayMathDescription,
    ];

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Body => 0,
            Self::Heading1 => 1,
            Self::Heading2 => 2,
            Self::Heading3 => 3,
            Self::Caption => 4,
            Self::NoteBody => 5,
            Self::DisplayMathDescription => 6,
        }
    }

    /// Stable role spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Body => "roles.body",
            Self::Heading1 => "roles.h1",
            Self::Heading2 => "roles.h2",
            Self::Heading3 => "roles.h3",
            Self::Caption => "roles.caption",
            Self::NoteBody => "roles.note",
            Self::DisplayMathDescription => "roles.display_math_description",
        }
    }
}

impl fmt::Display for StyleRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resolved absolute role style in cpt/cem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoleStyle {
    /// Role represented by this style.
    pub role: StyleRole,
    /// Resolved type size in cpt.
    pub size_cpt: i32,
    /// First-line indent in cem; zero for every role except `Body`.
    pub first_line_cem: i32,
    /// Added paragraph spacing in cem; zero for every role except `Body`.
    pub space_after_cem: i32,
}

/// Absolute resolved typography roles for the paper projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedRoles {
    styles: [RoleStyle; 7],
}

impl ResolvedRoles {
    pub(crate) fn derive(values: &RecipeFields<i32>) -> Result<Self, RecipeError> {
        let body = values.roles.body_size_cpt;
        let heading = values.roles.heading_size_cpt;
        let caption = values.roles.caption_size_cpt;
        let body_wide = i128::from(body);
        let heading_wide = i128::from(heading);
        let overflow = || {
            RecipeError::new(
                Some(RecipeField::HeadingSizeCpt),
                None,
                RecipeErrorKind::ArithmeticOverflow {
                    operation: "role size rounding",
                },
            )
        };
        let h1 = heading_wide;
        let h2_num = heading_wide
            .checked_mul(2)
            .and_then(|twice| twice.checked_add(body_wide))
            .ok_or_else(overflow)?;
        let h3_num = heading_wide
            .checked_add(body_wide.checked_mul(2).ok_or_else(overflow)?)
            .ok_or_else(overflow)?;
        let h2 = round_half_up_positive(h2_num, 3).ok_or_else(overflow)?;
        let h3 = round_half_up_positive(h3_num, 3).ok_or_else(overflow)?;
        let note_num = body_wide.checked_mul(5).ok_or_else(overflow)?;
        let note = round_half_up_positive(note_num, 6).ok_or_else(overflow)?;
        let convert = |value: i128| {
            i32::try_from(value).map_err(|_| RecipeError {
                field: Some(RecipeField::HeadingSizeCpt),
                source: None,
                kind: RecipeErrorKind::ArithmeticOverflow {
                    operation: "role size conversion",
                },
            })
        };
        let h1 = convert(h1)?;
        let h2 = convert(h2)?;
        let h3 = convert(h3)?;
        let note = convert(note)?;
        let styles = [
            RoleStyle {
                role: StyleRole::Body,
                size_cpt: body,
                first_line_cem: values.roles.first_line_cem,
                space_after_cem: values.roles.space_after_cem,
            },
            RoleStyle {
                role: StyleRole::Heading1,
                size_cpt: h1,
                first_line_cem: 0,
                space_after_cem: 0,
            },
            RoleStyle {
                role: StyleRole::Heading2,
                size_cpt: h2,
                first_line_cem: 0,
                space_after_cem: 0,
            },
            RoleStyle {
                role: StyleRole::Heading3,
                size_cpt: h3,
                first_line_cem: 0,
                space_after_cem: 0,
            },
            RoleStyle {
                role: StyleRole::Caption,
                size_cpt: caption,
                first_line_cem: 0,
                space_after_cem: 0,
            },
            RoleStyle {
                role: StyleRole::NoteBody,
                size_cpt: note,
                first_line_cem: 0,
                space_after_cem: 0,
            },
            RoleStyle {
                role: StyleRole::DisplayMathDescription,
                size_cpt: note,
                first_line_cem: 0,
                space_after_cem: 0,
            },
        ];
        Ok(Self { styles })
    }

    /// Style of one canonical role.
    pub const fn style(&self, role: StyleRole) -> RoleStyle {
        self.styles[role.index()]
    }

    /// All resolved role styles in canonical order.
    pub const fn styles(&self) -> &[RoleStyle; 7] {
        &self.styles
    }

    /// Math follows the text role that contains it; there is no independent
    /// recipe size for math. `DisplayMathDescription` is only the accessible
    /// description text; standalone display-math itself uses the body base.
    pub const fn math_base_cpt(&self, surrounding: StyleRole) -> i32 {
        match surrounding {
            StyleRole::DisplayMathDescription => self.style(StyleRole::Body).size_cpt,
            other => self.style(other).size_cpt,
        }
    }

    /// Standalone display-math baseline follows the body text size.
    pub const fn display_math_base_cpt(&self) -> i32 {
        self.style(StyleRole::Body).size_cpt
    }
}

/// A resolved role expressed relative to the resolved body text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoleRelativeStyle {
    /// Role represented by this style.
    pub role: StyleRole,
    /// Child/body size ratio (body itself is `1/1`).
    pub size_em: Ratio,
    /// First-line indent in body em; zero except for `Body`.
    pub first_line_em: Ratio,
    /// Added spacing in body em; zero except for `Body`.
    pub space_after_em: Ratio,
}

/// Reflow role ratios shared by Web and EPUB projections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleRelativeStyles {
    styles: [RoleRelativeStyle; 7],
}

impl RoleRelativeStyles {
    fn derive(roles: &ResolvedRoles, body: i32) -> Option<Self> {
        let mut styles = [RoleRelativeStyle {
            role: StyleRole::Body,
            size_em: Ratio::from_parts(1, 1),
            first_line_em: Ratio::from_parts(0, 1),
            space_after_em: Ratio::from_parts(0, 1),
        }; 7];
        for role in StyleRole::ALL {
            let absolute = roles.style(role);
            let first_line_em = if role == StyleRole::Body {
                Ratio::from_parts(i64::from(absolute.first_line_cem), 100)
            } else {
                Ratio::from_parts(0, 1)
            };
            let space_after_em = if role == StyleRole::Body {
                Ratio::from_parts(i64::from(absolute.space_after_cem), 100)
            } else {
                Ratio::from_parts(0, 1)
            };
            styles[role.index()] = RoleRelativeStyle {
                role,
                size_em: Ratio::from_parts(i64::from(absolute.size_cpt), i64::from(body)),
                first_line_em,
                space_after_em,
            };
        }
        Some(Self { styles })
    }

    /// Relative style of one role.
    pub const fn style(&self, role: StyleRole) -> RoleRelativeStyle {
        self.styles[role.index()]
    }

    /// All relative role styles in canonical order.
    pub const fn styles(&self) -> &[RoleRelativeStyle; 7] {
        &self.styles
    }

    /// Math base follows the containing text role, expressed in body em.
    /// The accessible `DisplayMathDescription` role describes a formula but
    /// standalone display math itself uses the body base.
    pub const fn math_base_em(&self, surrounding: StyleRole) -> Ratio {
        match surrounding {
            StyleRole::DisplayMathDescription => self.style(StyleRole::Body).size_em,
            other => self.style(other).size_em,
        }
    }

    /// Standalone display-math baseline in body em.
    pub const fn display_math_base_em(&self) -> Ratio {
        self.style(StyleRole::Body).size_em
    }
}

/// Validated paper target plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintPlan {
    page_width_cpt: i32,
    page_height_cpt: i32,
    margin_cpt: i32,
    columns: u8,
    printable_width_cpt: i32,
    printable_height_cpt: i32,
    gutter_cpt: Ratio,
    column_width_cpt: Ratio,
    first_line_indent_cpt: Ratio,
    first_line_after_indent_cpt: Ratio,
    minimum_first_line_cpt: i32,
    roles: ResolvedRoles,
    drawing_key: DrawingKey,
}

impl PrintPlan {
    fn build(
        schema_version: u32,
        values: &RecipeFields<i32>,
        roles: ResolvedRoles,
        fields: &RecipeFields<ResolvedField>,
    ) -> Result<Self, RecipeError> {
        let page_width_cpt = values.print.page_width_cpt;
        let page_height_cpt = values.print.page_height_cpt;
        let margin_cpt = values.print.margin_cpt;
        let columns = u8::try_from(values.print.columns).map_err(|_| {
            RecipeError::new(
                Some(RecipeField::PrintColumns),
                Some(fields.get(RecipeField::PrintColumns).source),
                RecipeErrorKind::InvalidRange {
                    value: values.print.columns,
                    min: 1,
                    max: 2,
                },
            )
        })?;
        let printable_width_cpt = page_width_cpt
            .checked_sub(margin_cpt.saturating_mul(2))
            .ok_or_else(|| {
                overflow_error(fields, RecipeField::PrintPageWidthCpt, "printable width")
            })?;
        let printable_height_cpt = page_height_cpt
            .checked_sub(margin_cpt.saturating_mul(2))
            .ok_or_else(|| {
                overflow_error(fields, RecipeField::PrintPageHeightCpt, "printable height")
            })?;
        let printable_w = i128::from(printable_width_cpt);
        let gutter_cpt = if columns == 2 {
            ratio_from_i128(
                printable_w * i128::from(super::PRINT_COLUMN_GUTTER_PERCENT),
                100,
            )
        } else {
            Ratio::from_parts(0, 1)
        };
        let column_width_cpt = if columns == 2 {
            ratio_from_i128(printable_w * 12, 25)
        } else {
            Ratio::from_parts(i64::from(printable_width_cpt), 1)
        };
        let body = values.roles.body_size_cpt;
        let first = values.roles.first_line_cem;
        let first_line_indent_cpt = ratio_from_i128(i128::from(body) * i128::from(first), 100);
        let column_num = i128::from(column_width_cpt.numerator());
        let column_den = i128::from(column_width_cpt.denominator());
        let indent_num = i128::from(first_line_indent_cpt.numerator());
        let indent_den = i128::from(first_line_indent_cpt.denominator());
        let after_num = column_num * indent_den - indent_num * column_den;
        let after_den = column_den * indent_den;
        let first_line_after_indent_cpt = ratio_from_i128(after_num, after_den);
        if first_line_after_indent_cpt.cmp_exact(Ratio::from_parts(i64::from(body), 1))
            == std::cmp::Ordering::Less
        {
            return Err(RecipeError::new(
                Some(RecipeField::BodyFirstLineCem),
                Some(fields.get(RecipeField::BodyFirstLineCem).source),
                RecipeErrorKind::FirstLineDoesNotFitPrint {
                    available_num: i64::try_from(after_num).unwrap_or(i64::MAX),
                    available_den: i64::try_from(after_den).unwrap_or(i64::MAX),
                    required_num: i64::from(body),
                    required_den: 1,
                },
            ));
        }
        let drawing_key = print_drawing_key(schema_version, values);
        Ok(Self {
            page_width_cpt,
            page_height_cpt,
            margin_cpt,
            columns,
            printable_width_cpt,
            printable_height_cpt,
            gutter_cpt,
            column_width_cpt,
            first_line_indent_cpt,
            first_line_after_indent_cpt,
            minimum_first_line_cpt: body,
            roles,
            drawing_key,
        })
    }

    pub fn page_width_cpt(&self) -> i32 {
        self.page_width_cpt
    }

    pub fn page_height_cpt(&self) -> i32 {
        self.page_height_cpt
    }

    pub fn margin_cpt(&self) -> i32 {
        self.margin_cpt
    }

    pub fn columns(&self) -> u8 {
        self.columns
    }

    pub fn printable_width_cpt(&self) -> i32 {
        self.printable_width_cpt
    }

    pub fn printable_height_cpt(&self) -> i32 {
        self.printable_height_cpt
    }

    pub fn gutter_cpt(&self) -> Ratio {
        self.gutter_cpt
    }

    pub fn column_width_cpt(&self) -> Ratio {
        self.column_width_cpt
    }

    pub fn first_line_indent_cpt(&self) -> Ratio {
        self.first_line_indent_cpt
    }

    pub fn first_line_after_indent_cpt(&self) -> Ratio {
        self.first_line_after_indent_cpt
    }

    pub fn minimum_first_line_cpt(&self) -> i32 {
        self.minimum_first_line_cpt
    }

    pub fn roles(&self) -> &ResolvedRoles {
        &self.roles
    }

    pub fn drawing_key(&self) -> &DrawingKey {
        &self.drawing_key
    }
}

/// Validated Web target plan at 100% scale and a 16px root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPlan {
    body_font_size_rem: Ratio,
    measure_em: i32,
    body_font_size_px: Ratio,
    outer_width_px: Ratio,
    content_width_px: Ratio,
    padding_each_px: Ratio,
    padding_total_px: Ratio,
    first_line_indent_em: Ratio,
    first_line_indent_px: Ratio,
    first_line_after_indent_px: Ratio,
    minimum_first_line_px: Ratio,
    space_after_em: Ratio,
    line_height: Ratio,
    roles: RoleRelativeStyles,
    drawing_key: DrawingKey,
}

impl WebPlan {
    fn build(
        schema_version: u32,
        values: &RecipeFields<i32>,
        roles: ResolvedRoles,
        fields: &RecipeFields<ResolvedField>,
    ) -> Result<Self, RecipeError> {
        let body = i128::from(values.roles.body_size_cpt);
        let measure = i128::from(values.web.measure_em);
        let body_font_size_rem = ratio_from_i128(body, 1200);
        let body_font_size_px = ratio_from_i128(body * 16, 1200);
        let outer_width_px = ratio_from_i128(measure * body, 75);
        let padding_each_px = Ratio::from_parts(20, 1);
        let padding_total_px = Ratio::from_parts(40, 1);
        let content_arg = i128::from(outer_width_px.numerator())
            * i128::from(padding_total_px.denominator())
            - i128::from(padding_total_px.numerator()) * i128::from(outer_width_px.denominator());
        let content_den =
            i128::from(outer_width_px.denominator()) * i128::from(padding_total_px.denominator());
        let content_width_px = ratio_from_i128(content_arg, content_den);
        let first_line_indent_em = ratio_from_i128(i128::from(values.roles.first_line_cem), 100);
        let first_line_indent_px = ratio_from_i128(
            i128::from(values.roles.body_size_cpt) * i128::from(values.roles.first_line_cem),
            7500,
        );
        let after_num = i128::from(content_width_px.numerator())
            * i128::from(first_line_indent_px.denominator())
            - i128::from(first_line_indent_px.numerator())
                * i128::from(content_width_px.denominator());
        let after_den = i128::from(content_width_px.denominator())
            * i128::from(first_line_indent_px.denominator());
        let first_line_after_indent_px = ratio_from_i128(after_num, after_den);
        if first_line_after_indent_px.cmp_exact(body_font_size_px) == std::cmp::Ordering::Less {
            return Err(RecipeError::new(
                Some(RecipeField::BodyFirstLineCem),
                Some(fields.get(RecipeField::BodyFirstLineCem).source),
                RecipeErrorKind::FirstLineDoesNotFitWeb {
                    available_num: i64::try_from(after_num).unwrap_or(i64::MAX),
                    available_den: i64::try_from(after_den).unwrap_or(i64::MAX),
                    required_num: body_font_size_px.numerator(),
                    required_den: body_font_size_px.denominator(),
                },
            ));
        }
        let role_relative = RoleRelativeStyles::derive(&roles, values.roles.body_size_cpt)
            .ok_or_else(|| overflow_error(fields, RecipeField::BodySizeCpt, "Web role ratios"))?;
        let space_after_em = ratio_from_i128(i128::from(values.roles.space_after_cem), 100);
        let drawing_key = web_drawing_key(schema_version, values);
        Ok(Self {
            body_font_size_rem,
            measure_em: values.web.measure_em,
            body_font_size_px,
            outer_width_px,
            content_width_px,
            padding_each_px,
            padding_total_px,
            first_line_indent_em,
            first_line_indent_px,
            first_line_after_indent_px,
            minimum_first_line_px: body_font_size_px,
            space_after_em,
            line_height: Ratio::from_parts(7, 4),
            roles: role_relative,
            drawing_key,
        })
    }

    pub fn body_font_size_rem(&self) -> Ratio {
        self.body_font_size_rem
    }

    pub fn measure_em(&self) -> i32 {
        self.measure_em
    }

    pub fn body_font_size_px(&self) -> Ratio {
        self.body_font_size_px
    }

    pub fn outer_width_px(&self) -> Ratio {
        self.outer_width_px
    }

    pub fn content_width_px(&self) -> Ratio {
        self.content_width_px
    }

    pub fn padding_each_px(&self) -> Ratio {
        self.padding_each_px
    }

    pub fn padding_total_px(&self) -> Ratio {
        self.padding_total_px
    }

    pub fn first_line_indent_em(&self) -> Ratio {
        self.first_line_indent_em
    }

    pub fn first_line_indent_px(&self) -> Ratio {
        self.first_line_indent_px
    }

    pub fn first_line_after_indent_px(&self) -> Ratio {
        self.first_line_after_indent_px
    }

    pub fn minimum_first_line_px(&self) -> Ratio {
        self.minimum_first_line_px
    }

    pub fn space_after_em(&self) -> Ratio {
        self.space_after_em
    }

    pub fn line_height(&self) -> Ratio {
        self.line_height
    }

    pub fn roles(&self) -> &RoleRelativeStyles {
        &self.roles
    }

    pub fn drawing_key(&self) -> &DrawingKey {
        &self.drawing_key
    }
}

/// Validated EPUB reflow plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpubPlan {
    body_percentage: i32,
    roles: RoleRelativeStyles,
    first_line_indent_em: Ratio,
    space_after_em: Ratio,
    line_height: Ratio,
    drawing_key: DrawingKey,
}

impl EpubPlan {
    fn build(
        schema_version: u32,
        values: &RecipeFields<i32>,
        roles: ResolvedRoles,
        fields: &RecipeFields<ResolvedField>,
    ) -> Result<Self, RecipeError> {
        let role_relative = RoleRelativeStyles::derive(&roles, values.roles.body_size_cpt)
            .ok_or_else(|| overflow_error(fields, RecipeField::BodySizeCpt, "EPUB role ratios"))?;
        Ok(Self {
            body_percentage: 100,
            roles: role_relative,
            first_line_indent_em: ratio_from_i128(i128::from(values.roles.first_line_cem), 100),
            space_after_em: ratio_from_i128(i128::from(values.roles.space_after_cem), 100),
            line_height: Ratio::from_parts(7, 4),
            drawing_key: epub_drawing_key(schema_version, values),
        })
    }

    pub fn body_percentage(&self) -> i32 {
        self.body_percentage
    }

    pub fn roles(&self) -> &RoleRelativeStyles {
        &self.roles
    }

    pub fn first_line_indent_em(&self) -> Ratio {
        self.first_line_indent_em
    }

    pub fn space_after_em(&self) -> Ratio {
        self.space_after_em
    }

    pub fn line_height(&self) -> Ratio {
        self.line_height
    }

    pub fn drawing_key(&self) -> &DrawingKey {
        &self.drawing_key
    }
}

/// Borrowed view over one target plan in canonical target order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetPlan<'a> {
    Print(&'a PrintPlan),
    Web(&'a WebPlan),
    Epub(&'a EpubPlan),
}

impl<'a> TargetPlan<'a> {
    pub const fn target(&self) -> RecipeTarget {
        match self {
            Self::Print(_) => RecipeTarget::Print,
            Self::Web(_) => RecipeTarget::Web,
            Self::Epub(_) => RecipeTarget::Epub,
        }
    }

    pub fn drawing_key(&self) -> &DrawingKey {
        match self {
            Self::Print(plan) => plan.drawing_key(),
            Self::Web(plan) => plan.drawing_key(),
            Self::Epub(plan) => plan.drawing_key(),
        }
    }
}

/// Projection status of one target/field report row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectionStatus {
    /// Engine-controlled and verifiable in this target.
    Exact,
    /// Materialized author advice that a reader may override.
    Advisory,
    /// No such geometry/setting exists in this target.
    NotApplicable,
    /// A valid intention that this target cannot represent.
    Unsupported,
}

impl ProjectionStatus {
    /// Stable report spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "Exact",
            Self::Advisory => "Advisory",
            Self::NotApplicable => "NotApplicable",
            Self::Unsupported => "Unsupported",
        }
    }
}

impl fmt::Display for ProjectionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One row in the fixed report order:
/// target / field / requested / effective / status / source / reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectionRow {
    pub target: RecipeTarget,
    pub field: RecipeField,
    pub requested: Option<i32>,
    pub effective: Option<i32>,
    pub status: ProjectionStatus,
    pub source: ValueSource,
    pub reason: &'static str,
}

impl ProjectionRow {
    /// Canonical slash-separated report line.
    pub fn canonical_line(&self) -> String {
        format!(
            "{}/{}/{}/{}/{}/{}/{}",
            self.target.as_str(),
            self.field.as_str(),
            display_optional(self.requested),
            display_optional(self.effective),
            self.status.as_str(),
            self.source.label(),
            self.reason
        )
    }
}

impl fmt::Display for ProjectionRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{}/{}/{}/{}/{}/{}",
            self.target.as_str(),
            self.field.as_str(),
            display_optional(self.requested),
            display_optional(self.effective),
            self.status.as_str(),
            self.source.label(),
            self.reason
        )
    }
}

fn display_optional(value: Option<i32>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "none".to_string(),
    }
}

/// Capability description keys for explicit target capabilities/non-goals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Capability {
    FixedPaperGeometry,
    PhysicalColumns,
    WebMeasure,
    AuthorRelativeTypography,
    DevicePaginationGuarantee,
    CrossReaderBookmarkSync,
}

impl Capability {
    pub const ALL: [Self; 6] = [
        Self::FixedPaperGeometry,
        Self::PhysicalColumns,
        Self::WebMeasure,
        Self::AuthorRelativeTypography,
        Self::DevicePaginationGuarantee,
        Self::CrossReaderBookmarkSync,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FixedPaperGeometry => "fixed_paper_geometry",
            Self::PhysicalColumns => "physical_columns",
            Self::WebMeasure => "web_measure",
            Self::AuthorRelativeTypography => "author_relative_typography",
            Self::DevicePaginationGuarantee => "device_pagination_guarantee",
            Self::CrossReaderBookmarkSync => "cross_reader_bookmark_sync",
        }
    }
}

/// Outcome of probing one target capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityOutcome {
    pub target: RecipeTarget,
    pub capability: Capability,
    pub status: ProjectionStatus,
    pub reason: &'static str,
    pub next_action: Option<&'static str>,
}

/// Describe whether a target can represent one valid capability intention.
pub const fn target_capability(target: RecipeTarget, capability: Capability) -> CapabilityOutcome {
    use Capability::{
        AuthorRelativeTypography, CrossReaderBookmarkSync, DevicePaginationGuarantee,
        FixedPaperGeometry, PhysicalColumns, WebMeasure,
    };
    use ProjectionStatus::{Advisory, Exact, NotApplicable, Unsupported};
    use RecipeTarget::{Epub, Print, Web};
    let (status, reason, next_action) = match (capability, target) {
        (FixedPaperGeometry, Print) => {
            (Exact, "fixed paper page and positive printable area", None)
        }
        (FixedPaperGeometry, Web) => (
            NotApplicable,
            "reflow Web target has no fixed paper geometry",
            None,
        ),
        (FixedPaperGeometry, Epub) => (
            NotApplicable,
            "reflow reader has no fixed paper page geometry",
            None,
        ),
        (PhysicalColumns, Print) => (Exact, "one or two physical columns", None),
        (PhysicalColumns, Web) => (
            NotApplicable,
            "reflow Web target has no physical columns",
            None,
        ),
        (PhysicalColumns, Epub) => (NotApplicable, "reflow reader owns columns", None),
        (WebMeasure, Web) => (Exact, "body-relative Web measure", None),
        (WebMeasure, Print) => (NotApplicable, "print target has no Web measure", None),
        (WebMeasure, Epub) => (NotApplicable, "reflow reader owns line width", None),
        (AuthorRelativeTypography, Print) => {
            (Exact, "cpt role sizes and body-only indent/spacing", None)
        }
        (AuthorRelativeTypography, Web) => (Exact, "derived relative body ratios", None),
        (AuthorRelativeTypography, Epub) => {
            (Advisory, "reader may override author suggestions", None)
        }
        (DevicePaginationGuarantee, Print) => (
            Exact,
            "fixed paper geometry determines printed page breaks",
            None,
        ),
        (DevicePaginationGuarantee, Web) => (
            Unsupported,
            "responsive Web pagination varies with viewport and zoom",
            Some("use the Print target for fixed page breaks"),
        ),
        (DevicePaginationGuarantee, Epub) => (
            Unsupported,
            "reading system owns pagination",
            Some("use the Print target for fixed pages or store reader-specific locations"),
        ),
        (CrossReaderBookmarkSync, Print | Web | Epub) => (
            Unsupported,
            "layout recipe id is not a content id; locations remain backend-specific",
            Some(
                "resolve saved locations against stable document ContentIds for the same resource",
            ),
        ),
    };
    CapabilityOutcome {
        target,
        capability,
        status,
        reason,
        next_action,
    }
}

/// Fully resolved and validated recipe with three target plans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedRecipe {
    schema_version: u32,
    id: RecipeId,
    base: BuiltinVersion,
    fields: RecipeFields<ResolvedField>,
    values: RecipeFields<i32>,
    roles: ResolvedRoles,
    print: PrintPlan,
    web: WebPlan,
    epub: EpubPlan,
    report: Vec<ProjectionRow>,
}

impl ResolvedRecipe {
    pub(crate) fn assemble(
        schema_version: u32,
        id: RecipeId,
        base: BuiltinVersion,
        fields: RecipeFields<ResolvedField>,
    ) -> Result<Self, RecipeError> {
        let mut values = base.values();
        for field in RecipeField::ALL {
            values.set(field, fields.get(field).value);
        }
        let roles = ResolvedRoles::derive(&values)?;
        let print = PrintPlan::build(schema_version, &values, roles, &fields)?;
        let web = WebPlan::build(schema_version, &values, roles, &fields)?;
        let epub = EpubPlan::build(schema_version, &values, roles, &fields)?;
        let report = build_report(&values, &fields);
        Ok(Self {
            schema_version,
            id,
            base,
            fields,
            values,
            roles,
            print,
            web,
            epub,
            report,
        })
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn id(&self) -> &RecipeId {
        &self.id
    }

    pub fn base(&self) -> BuiltinVersion {
        self.base
    }

    pub fn field(&self, field: RecipeField) -> ResolvedField {
        self.fields.get(field)
    }

    pub fn fields(&self) -> &RecipeFields<ResolvedField> {
        &self.fields
    }

    pub fn values(&self) -> &RecipeFields<i32> {
        &self.values
    }

    pub fn roles(&self) -> &ResolvedRoles {
        &self.roles
    }

    pub fn print_plan(&self) -> &PrintPlan {
        &self.print
    }

    pub fn web_plan(&self) -> &WebPlan {
        &self.web
    }

    pub fn epub_plan(&self) -> &EpubPlan {
        &self.epub
    }

    pub fn plan(&self, target: RecipeTarget) -> TargetPlan<'_> {
        match target {
            RecipeTarget::Print => TargetPlan::Print(&self.print),
            RecipeTarget::Web => TargetPlan::Web(&self.web),
            RecipeTarget::Epub => TargetPlan::Epub(&self.epub),
        }
    }

    pub fn report(&self) -> &[ProjectionRow] {
        &self.report
    }

    pub fn layout_identity(&self, target: RecipeTarget) -> LayoutIdentity {
        LayoutIdentity {
            schema_version: self.schema_version,
            recipe_id: self.id.clone(),
            base: self.base,
            target,
            drawing_key: self.plan(target).drawing_key().clone(),
        }
    }

    /// Select resolved styles only for roles actually present in a document.
    pub fn role_styles(&self, role_set: &DocumentRoleSet) -> Vec<RoleStyle> {
        role_set
            .roles()
            .iter()
            .map(|role| self.roles.style(*role))
            .collect()
    }

    /// Apply resolved typography to a legacy Markdown document's real roles.
    pub fn document_role_styles(&self, document: &crate::Document) -> Vec<RoleStyle> {
        self.role_styles(&document.recipe_roles())
    }

    /// Apply resolved typography to a chapter document's real roles.
    pub fn chapter_role_styles(&self, chapter: &crate::ChapterDocument) -> Vec<RoleStyle> {
        self.role_styles(&chapter.recipe_roles())
    }
}

/// Document carrier whose real roles are selected for a projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DocumentKind {
    /// Restricted Chinese Markdown `Document`.
    Markdown,
    /// Hierarchical chapter `ChapterDocument`.
    Chapter,
}

impl DocumentKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Chapter => "chapter",
        }
    }
}

/// Canonical subset of roles actually present in a concrete document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentRoleSet {
    kind: DocumentKind,
    roles: Vec<StyleRole>,
}

impl DocumentRoleSet {
    /// Build a canonical deduplicated role set.
    pub fn new(kind: DocumentKind, roles: impl IntoIterator<Item = StyleRole>) -> Self {
        let mut selected = [false; 7];
        for role in roles {
            selected[role.index()] = true;
        }
        let roles = StyleRole::ALL
            .into_iter()
            .filter(|role| selected[role.index()])
            .collect();
        Self { kind, roles }
    }

    pub const fn kind(&self) -> DocumentKind {
        self.kind
    }

    pub fn roles(&self) -> &[StyleRole] {
        &self.roles
    }

    pub fn contains(&self, role: StyleRole) -> bool {
        self.roles.contains(&role)
    }
}

fn ratio_from_i128(numerator: i128, denominator: i128) -> Ratio {
    debug_assert!(denominator > 0);
    if numerator == 0 {
        return Ratio::from_parts(0, 1);
    }
    let mut a = numerator.unsigned_abs();
    let mut b = denominator.unsigned_abs();
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    let gcd = i128::try_from(a).unwrap_or(1);
    let numerator = i64::try_from(numerator / gcd).unwrap_or(0);
    let denominator = i64::try_from(denominator / gcd).unwrap_or(1);
    Ratio::from_parts(numerator, denominator)
}

fn overflow_error(
    fields: &RecipeFields<ResolvedField>,
    field: RecipeField,
    operation: &'static str,
) -> RecipeError {
    RecipeError::new(
        Some(field),
        Some(fields.get(field).source),
        RecipeErrorKind::ArithmeticOverflow { operation },
    )
}

fn print_drawing_key(schema_version: u32, values: &RecipeFields<i32>) -> DrawingKey {
    DrawingKey::for_target(
        RecipeTarget::Print,
        schema_version,
        &[
            ("roles.body.size_cpt", values.roles.body_size_cpt),
            ("roles.body.first_line_cem", values.roles.first_line_cem),
            ("roles.body.space_after_cem", values.roles.space_after_cem),
            ("roles.heading.size_cpt", values.roles.heading_size_cpt),
            ("roles.caption.size_cpt", values.roles.caption_size_cpt),
            ("print.page_w_cpt", values.print.page_width_cpt),
            ("print.page_h_cpt", values.print.page_height_cpt),
            ("print.margin_cpt", values.print.margin_cpt),
            ("print.columns", values.print.columns),
        ],
    )
}

fn web_drawing_key(schema_version: u32, values: &RecipeFields<i32>) -> DrawingKey {
    DrawingKey::for_target(
        RecipeTarget::Web,
        schema_version,
        &[
            ("roles.body.size_cpt", values.roles.body_size_cpt),
            ("roles.body.first_line_cem", values.roles.first_line_cem),
            ("roles.body.space_after_cem", values.roles.space_after_cem),
            ("roles.heading.size_cpt", values.roles.heading_size_cpt),
            ("roles.caption.size_cpt", values.roles.caption_size_cpt),
            ("web.measure_em", values.web.measure_em),
        ],
    )
}

fn epub_drawing_key(schema_version: u32, values: &RecipeFields<i32>) -> DrawingKey {
    DrawingKey::for_target(
        RecipeTarget::Epub,
        schema_version,
        &[
            ("roles.body.size_cpt", values.roles.body_size_cpt),
            ("roles.body.first_line_cem", values.roles.first_line_cem),
            ("roles.body.space_after_cem", values.roles.space_after_cem),
            ("roles.heading.size_cpt", values.roles.heading_size_cpt),
            ("roles.caption.size_cpt", values.roles.caption_size_cpt),
        ],
    )
}

fn build_report(
    values: &RecipeFields<i32>,
    fields: &RecipeFields<ResolvedField>,
) -> Vec<ProjectionRow> {
    let mut rows = Vec::with_capacity(RecipeTarget::ALL.len() * RecipeField::ALL.len());
    for target in RecipeTarget::ALL {
        for field in RecipeField::ALL {
            let resolved = fields.get(field);
            let (status, reason) = projection_outcome(target, field, values);
            let effective = if status == ProjectionStatus::NotApplicable {
                None
            } else {
                Some(resolved.value)
            };
            rows.push(ProjectionRow {
                target,
                field,
                requested: resolved.requested,
                effective,
                status,
                source: resolved.source,
                reason,
            });
        }
    }
    rows
}

fn projection_outcome(
    target: RecipeTarget,
    field: RecipeField,
    values: &RecipeFields<i32>,
) -> (ProjectionStatus, &'static str) {
    use ProjectionStatus::{Advisory, Exact, NotApplicable};
    match target {
        RecipeTarget::Print => match field {
            RecipeField::BodySizeCpt => (Exact, "engine-controlled cpt body size"),
            RecipeField::BodyFirstLineCem => (Exact, "body-only first-line indent in cem"),
            RecipeField::BodySpaceAfterCem => (Exact, "body-only added paragraph spacing in cem"),
            RecipeField::HeadingSizeCpt => (Exact, "derived h1/h2/h3 hierarchy in cpt"),
            RecipeField::CaptionSizeCpt => (Exact, "caption-only size in cpt"),
            RecipeField::PrintPageWidthCpt => (Exact, "fixed paper width in cpt"),
            RecipeField::PrintPageHeightCpt => (Exact, "fixed paper height in cpt"),
            RecipeField::PrintMarginCpt => (Exact, "fixed paper margin in cpt"),
            RecipeField::PrintColumns if values.print.columns == 2 => {
                (Exact, "two physical columns")
            }
            RecipeField::PrintColumns => (Exact, "one physical column"),
            RecipeField::WebMeasureEm => (NotApplicable, "print target has no Web measure"),
        },
        RecipeTarget::Web => match field {
            RecipeField::BodySizeCpt => (Exact, "CSS rem body size"),
            RecipeField::BodyFirstLineCem => (Exact, "body-only CSS text-indent in em"),
            RecipeField::BodySpaceAfterCem => (Exact, "body-only CSS paragraph spacing in em"),
            RecipeField::HeadingSizeCpt => (Exact, "derived heading ratios relative to body"),
            RecipeField::CaptionSizeCpt => (Exact, "caption-only ratio relative to body"),
            RecipeField::PrintPageWidthCpt | RecipeField::PrintPageHeightCpt => (
                NotApplicable,
                "reflow Web target has no fixed paper geometry",
            ),
            RecipeField::PrintMarginCpt => (NotApplicable, "reflow Web target has no fixed margin"),
            RecipeField::PrintColumns => (NotApplicable, "reflow Web target has no fixed columns"),
            RecipeField::WebMeasureEm => (Exact, "body-relative Web measure"),
        },
        RecipeTarget::Epub => match field {
            RecipeField::BodySizeCpt => {
                (Advisory, "reader-relative typography; reader may override")
            }
            RecipeField::BodyFirstLineCem => (
                Advisory,
                "reader-relative body-only indent advice; reader may override",
            ),
            RecipeField::BodySpaceAfterCem => (
                Advisory,
                "reader-relative body-only spacing advice; reader may override",
            ),
            RecipeField::HeadingSizeCpt => (
                Advisory,
                "reader-relative derived heading ratios; reader may override",
            ),
            RecipeField::CaptionSizeCpt => (
                Advisory,
                "reader-relative caption ratio; reader may override",
            ),
            RecipeField::PrintPageWidthCpt | RecipeField::PrintPageHeightCpt => {
                (NotApplicable, "reflow reader owns pagination")
            }
            RecipeField::PrintMarginCpt => (NotApplicable, "reflow reader owns margins"),
            RecipeField::PrintColumns => (NotApplicable, "reflow reader owns columns"),
            RecipeField::WebMeasureEm => (NotApplicable, "reflow reader owns line width"),
        },
    }
}
