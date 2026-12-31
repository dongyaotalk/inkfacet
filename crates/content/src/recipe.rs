//! Pure-value layout recipes and target projections.
//!
//! This module implements the T50 typed value model for the v1 layout-recipe
//! contract frozen in `docs/layout-recipes.md`. It deliberately contains no
//! JSON reader/writer, I/O, clock, GUI, CSS parser, Typst dependency or font
//! resolution. The existing [`crate::Theme`], [`crate::LayoutProfile`] and
//! emitter APIs remain the no-recipe compatibility path; callers opt into a
//! [`LayoutRecipe`] explicitly.
//!
//! A recipe resolves in three layers: an immutable built-in base, explicit
//! author fields, and explicit caller overrides. Missing author fields inherit,
//! while `Some(0)` and `Some(value)` equal to the built-in remain authored
//! values. Validation checks authored field ranges before caller overrides are
//! overlaid; cross-field relations and checked wide arithmetic are validated
//! before any target plan is created. Every target plan has a deterministic
//! drawing key derived only from its effective target-relevant values, never
//! from a whole-file digest, provenance or process-local hashing.

use std::cmp::Ordering;
use std::fmt;

pub mod capability;
pub mod resolve;

pub use capability::{
    Capability, CapabilityOutcome, DocumentKind, DocumentRoleSet, DrawingKey, EpubPlan,
    LayoutIdentity, PrintPlan, ProjectionRow, ProjectionStatus, RecipeTarget, ResolvedRecipe,
    ResolvedRoles, RoleRelativeStyle, RoleRelativeStyles, RoleStyle, StyleRole, TargetPlan,
    WebPlan, target_capability,
};
pub use resolve::{resolve_builtin, resolve_recipe, resolve_recipe_with_defaults};

/// Frozen schema version for the v1 recipe value model.
pub const RECIPE_SCHEMA_VERSION: u32 = 1;

/// Maximum accepted ASCII bytes in a recipe identifier.
pub const MAX_RECIPE_ID_BYTES: usize = 64;

/// Pinned ratio of the Typst default two-column gutter to printable width.
pub const PRINT_COLUMN_GUTTER_PERCENT: i64 = 4;

/// A validated layout-recipe identifier.
///
/// This is a layout identity, not a [`crate::ContentId`]. A recipe identifier
/// never replaces a document node ID, locator resource identity or revision.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecipeId(String);

/// Failure while validating a recipe identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeIdError;

impl fmt::Display for RecipeIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("recipe id must be 1 to 64 ASCII bytes, start with [a-z], and use [a-z0-9-]")
    }
}

impl std::error::Error for RecipeIdError {}

impl RecipeId {
    /// Validate a recipe identifier against the frozen v1 grammar.
    pub fn new(value: impl Into<String>) -> Result<Self, RecipeIdError> {
        let value = value.into();
        let bytes = value.as_bytes();
        let valid = (1..=MAX_RECIPE_ID_BYTES).contains(&bytes.len())
            && bytes[0].is_ascii_lowercase()
            && bytes[1..]
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-');
        if valid {
            Ok(Self(value))
        } else {
            Err(RecipeIdError)
        }
    }

    /// Borrow the identifier as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RecipeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for RecipeId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Immutable built-in values pinned by the v1 contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BuiltinVersion {
    /// `builtin:reading@1` / specimen id `reading-v1`.
    ReadingV1,
    /// `builtin:compact@1` / specimen id `compact-v1`.
    CompactV1,
}

impl BuiltinVersion {
    /// Stable version keys in canonical order.
    pub const ALL: [Self; 2] = [Self::ReadingV1, Self::CompactV1];

    /// The pinned built-in version key used by recipe `base`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::ReadingV1 => "builtin:reading@1",
            Self::CompactV1 => "builtin:compact@1",
        }
    }

    /// The public specimen id carried by the frozen T49 v1 example.
    pub const fn specimen_id(self) -> &'static str {
        match self {
            Self::ReadingV1 => "reading-v1",
            Self::CompactV1 => "compact-v1",
        }
    }

    /// Return a fresh copy of the immutable built-in values.
    pub const fn values(self) -> RecipeFields<i32> {
        match self {
            Self::ReadingV1 => READING_V1_DEFAULTS,
            Self::CompactV1 => COMPACT_V1_DEFAULTS,
        }
    }

    pub(crate) fn recipe_id(self) -> RecipeId {
        RecipeId(self.specimen_id().to_string())
    }
}

impl fmt::Display for BuiltinVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// Frozen `builtin:reading@1` values from the T49 contract table.
pub const READING_V1_DEFAULTS: RecipeFields<i32> = RecipeFields {
    roles: RoleFields {
        body_size_cpt: 1200,
        first_line_cem: 200,
        space_after_cem: 65,
        heading_size_cpt: 1800,
        caption_size_cpt: 950,
    },
    print: PrintFields {
        page_width_cpt: 42000,
        page_height_cpt: 59500,
        margin_cpt: 3600,
        columns: 1,
    },
    web: WebFields { measure_em: 36 },
};

/// Frozen `builtin:compact@1` values from the T49 contract table.
pub const COMPACT_V1_DEFAULTS: RecipeFields<i32> = RecipeFields {
    roles: RoleFields {
        body_size_cpt: 1050,
        first_line_cem: 150,
        space_after_cem: 40,
        heading_size_cpt: 1600,
        caption_size_cpt: 850,
    },
    print: PrintFields {
        page_width_cpt: 42000,
        page_height_cpt: 59500,
        margin_cpt: 2700,
        columns: 2,
    },
    web: WebFields { measure_em: 44 },
};

/// Role-grouped recipe values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleFields<T> {
    pub body_size_cpt: T,
    pub first_line_cem: T,
    pub space_after_cem: T,
    pub heading_size_cpt: T,
    pub caption_size_cpt: T,
}

/// Print-grouped recipe values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrintFields<T> {
    pub page_width_cpt: T,
    pub page_height_cpt: T,
    pub margin_cpt: T,
    pub columns: T,
}

/// Web-grouped recipe values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebFields<T> {
    pub measure_em: T,
}

/// Recipe values in canonical group and table order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeFields<T> {
    pub roles: RoleFields<T>,
    pub print: PrintFields<T>,
    pub web: WebFields<T>,
}

impl RecipeFields<Option<i32>> {
    /// An empty author/override field set.
    pub const fn empty() -> Self {
        Self {
            roles: RoleFields {
                body_size_cpt: None,
                first_line_cem: None,
                space_after_cem: None,
                heading_size_cpt: None,
                caption_size_cpt: None,
            },
            print: PrintFields {
                page_width_cpt: None,
                page_height_cpt: None,
                margin_cpt: None,
                columns: None,
            },
            web: WebFields { measure_em: None },
        }
    }

    /// Read one canonical field.
    pub fn get(&self, field: RecipeField) -> Option<i32> {
        match field {
            RecipeField::BodySizeCpt => self.roles.body_size_cpt,
            RecipeField::BodyFirstLineCem => self.roles.first_line_cem,
            RecipeField::BodySpaceAfterCem => self.roles.space_after_cem,
            RecipeField::HeadingSizeCpt => self.roles.heading_size_cpt,
            RecipeField::CaptionSizeCpt => self.roles.caption_size_cpt,
            RecipeField::PrintPageWidthCpt => self.print.page_width_cpt,
            RecipeField::PrintPageHeightCpt => self.print.page_height_cpt,
            RecipeField::PrintMarginCpt => self.print.margin_cpt,
            RecipeField::PrintColumns => self.print.columns,
            RecipeField::WebMeasureEm => self.web.measure_em,
        }
    }

    /// Set or clear one canonical field.
    pub fn set(&mut self, field: RecipeField, value: Option<i32>) {
        match field {
            RecipeField::BodySizeCpt => self.roles.body_size_cpt = value,
            RecipeField::BodyFirstLineCem => self.roles.first_line_cem = value,
            RecipeField::BodySpaceAfterCem => self.roles.space_after_cem = value,
            RecipeField::HeadingSizeCpt => self.roles.heading_size_cpt = value,
            RecipeField::CaptionSizeCpt => self.roles.caption_size_cpt = value,
            RecipeField::PrintPageWidthCpt => self.print.page_width_cpt = value,
            RecipeField::PrintPageHeightCpt => self.print.page_height_cpt = value,
            RecipeField::PrintMarginCpt => self.print.margin_cpt = value,
            RecipeField::PrintColumns => self.print.columns = value,
            RecipeField::WebMeasureEm => self.web.measure_em = value,
        }
    }
}

impl RecipeFields<i32> {
    /// Read one canonical field.
    pub fn get(&self, field: RecipeField) -> i32 {
        match field {
            RecipeField::BodySizeCpt => self.roles.body_size_cpt,
            RecipeField::BodyFirstLineCem => self.roles.first_line_cem,
            RecipeField::BodySpaceAfterCem => self.roles.space_after_cem,
            RecipeField::HeadingSizeCpt => self.roles.heading_size_cpt,
            RecipeField::CaptionSizeCpt => self.roles.caption_size_cpt,
            RecipeField::PrintPageWidthCpt => self.print.page_width_cpt,
            RecipeField::PrintPageHeightCpt => self.print.page_height_cpt,
            RecipeField::PrintMarginCpt => self.print.margin_cpt,
            RecipeField::PrintColumns => self.print.columns,
            RecipeField::WebMeasureEm => self.web.measure_em,
        }
    }

    /// Set one canonical field.
    pub fn set(&mut self, field: RecipeField, value: i32) {
        match field {
            RecipeField::BodySizeCpt => self.roles.body_size_cpt = value,
            RecipeField::BodyFirstLineCem => self.roles.first_line_cem = value,
            RecipeField::BodySpaceAfterCem => self.roles.space_after_cem = value,
            RecipeField::HeadingSizeCpt => self.roles.heading_size_cpt = value,
            RecipeField::CaptionSizeCpt => self.roles.caption_size_cpt = value,
            RecipeField::PrintPageWidthCpt => self.print.page_width_cpt = value,
            RecipeField::PrintPageHeightCpt => self.print.page_height_cpt = value,
            RecipeField::PrintMarginCpt => self.print.margin_cpt = value,
            RecipeField::PrintColumns => self.print.columns = value,
            RecipeField::WebMeasureEm => self.web.measure_em = value,
        }
    }
}

impl RecipeFields<ResolvedField> {
    /// Read one canonical resolved field.
    pub fn get(&self, field: RecipeField) -> ResolvedField {
        match field {
            RecipeField::BodySizeCpt => self.roles.body_size_cpt,
            RecipeField::BodyFirstLineCem => self.roles.first_line_cem,
            RecipeField::BodySpaceAfterCem => self.roles.space_after_cem,
            RecipeField::HeadingSizeCpt => self.roles.heading_size_cpt,
            RecipeField::CaptionSizeCpt => self.roles.caption_size_cpt,
            RecipeField::PrintPageWidthCpt => self.print.page_width_cpt,
            RecipeField::PrintPageHeightCpt => self.print.page_height_cpt,
            RecipeField::PrintMarginCpt => self.print.margin_cpt,
            RecipeField::PrintColumns => self.print.columns,
            RecipeField::WebMeasureEm => self.web.measure_em,
        }
    }

    /// Read one canonical resolved field.
    pub fn set(&mut self, field: RecipeField, value: ResolvedField) {
        match field {
            RecipeField::BodySizeCpt => self.roles.body_size_cpt = value,
            RecipeField::BodyFirstLineCem => self.roles.first_line_cem = value,
            RecipeField::BodySpaceAfterCem => self.roles.space_after_cem = value,
            RecipeField::HeadingSizeCpt => self.roles.heading_size_cpt = value,
            RecipeField::CaptionSizeCpt => self.roles.caption_size_cpt = value,
            RecipeField::PrintPageWidthCpt => self.print.page_width_cpt = value,
            RecipeField::PrintPageHeightCpt => self.print.page_height_cpt = value,
            RecipeField::PrintMarginCpt => self.print.margin_cpt = value,
            RecipeField::PrintColumns => self.print.columns = value,
            RecipeField::WebMeasureEm => self.web.measure_em = value,
        }
    }
}

/// Optional leaf fields in canonical order of the T49 contract table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RecipeField {
    BodySizeCpt,
    BodyFirstLineCem,
    BodySpaceAfterCem,
    HeadingSizeCpt,
    CaptionSizeCpt,
    PrintPageWidthCpt,
    PrintPageHeightCpt,
    PrintMarginCpt,
    PrintColumns,
    WebMeasureEm,
}

impl RecipeField {
    /// Canonical field order used by validation and reports.
    pub const ALL: [Self; 10] = [
        Self::BodySizeCpt,
        Self::BodyFirstLineCem,
        Self::BodySpaceAfterCem,
        Self::HeadingSizeCpt,
        Self::CaptionSizeCpt,
        Self::PrintPageWidthCpt,
        Self::PrintPageHeightCpt,
        Self::PrintMarginCpt,
        Self::PrintColumns,
        Self::WebMeasureEm,
    ];

    /// Canonical report-field spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BodySizeCpt => "roles.body.size_cpt",
            Self::BodyFirstLineCem => "roles.body.first_line_cem",
            Self::BodySpaceAfterCem => "roles.body.space_after_cem",
            Self::HeadingSizeCpt => "roles.heading.size_cpt",
            Self::CaptionSizeCpt => "roles.caption.size_cpt",
            Self::PrintPageWidthCpt => "print.page_w_cpt",
            Self::PrintPageHeightCpt => "print.page_h_cpt",
            Self::PrintMarginCpt => "print.margin_cpt",
            Self::PrintColumns => "print.columns",
            Self::WebMeasureEm => "web.measure_em",
        }
    }

    /// Inclusive integer range frozen by the v1 contract table.
    pub const fn range(self) -> (i32, i32) {
        match self {
            Self::BodySizeCpt => (800, 2400),
            Self::BodyFirstLineCem => (0, 400),
            Self::BodySpaceAfterCem => (0, 300),
            Self::HeadingSizeCpt => (900, 4000),
            Self::CaptionSizeCpt => (700, 2000),
            Self::PrintPageWidthCpt | Self::PrintPageHeightCpt => (10_000, 120_000),
            Self::PrintMarginCpt => (100, 20_000),
            Self::PrintColumns => (1, 2),
            Self::WebMeasureEm => (20, 80),
        }
    }
}

/// Field-level provenance in the three-layer resolution order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ValueSource {
    /// Inherited from the pinned immutable built-in version.
    Builtin(BuiltinVersion),
    /// Explicitly written by the author (`file` in reports).
    Authored,
    /// Explicit caller override after the authored file.
    Override,
}

impl ValueSource {
    /// Stable source spelling used in projection reports.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Builtin(BuiltinVersion::ReadingV1) => "builtin:reading@1",
            Self::Builtin(BuiltinVersion::CompactV1) => "builtin:compact@1",
            Self::Authored => "file",
            Self::Override => "override",
        }
    }
}

impl fmt::Display for ValueSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// One resolved integer field with its explicit request and provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResolvedField {
    /// Effective value after the three-layer merge.
    pub value: i32,
    /// Explicit authored or caller value; `None` means inherited from base.
    pub requested: Option<i32>,
    /// Source of the effective value.
    pub source: ValueSource,
}

/// Authored pure-value recipe with optional explicit leaves.
///
/// The in-memory shape mirrors the v1 file grammar; T50 does not implement a
/// JSON reader/writer. Validation occurs in [`resolve_recipe`] rather than on
/// field mutation so a caller can build or reset multiple fields first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutRecipe {
    /// Must be [`RECIPE_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Layout identity, not a content identifier.
    pub id: RecipeId,
    /// Pinned built-in base.
    pub base: BuiltinVersion,
    /// Explicit author fields; missing fields inherit from `base`.
    pub fields: RecipeFields<Option<i32>>,
}

impl LayoutRecipe {
    /// Construct an empty authored recipe with all fields inherited.
    pub fn new(id: RecipeId, base: BuiltinVersion) -> Self {
        Self {
            schema_version: RECIPE_SCHEMA_VERSION,
            id,
            base,
            fields: RecipeFields::empty(),
        }
    }

    /// Set one explicit author field (chainable helper).
    pub fn with(mut self, field: RecipeField, value: i32) -> Self {
        self.fields.set(field, Some(value));
        self
    }

    /// Set or clear one explicit author field.
    pub fn set(&mut self, field: RecipeField, value: Option<i32>) {
        self.fields.set(field, value);
    }

    /// Read one explicit author field.
    pub fn get(&self, field: RecipeField) -> Option<i32> {
        self.fields.get(field)
    }

    /// Reset one field to inherit from the pinned built-in base.
    pub fn reset(&mut self, field: RecipeField) {
        self.fields.set(field, None);
    }
}

/// Explicit caller overrides; a missing override is never inferred from a
/// default or from an authored field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeOverrides {
    /// Optional caller overrides in canonical field order.
    pub fields: RecipeFields<Option<i32>>,
}

impl Default for RecipeOverrides {
    fn default() -> Self {
        Self::empty()
    }
}

impl RecipeOverrides {
    /// No caller overrides.
    pub const fn empty() -> Self {
        Self {
            fields: RecipeFields::empty(),
        }
    }

    /// Set one explicit caller override (chainable helper).
    pub fn with(mut self, field: RecipeField, value: i32) -> Self {
        self.fields.set(field, Some(value));
        self
    }

    /// Set or clear one explicit caller override.
    pub fn set(&mut self, field: RecipeField, value: Option<i32>) {
        self.fields.set(field, value);
    }

    /// Read one explicit caller override.
    pub fn get(&self, field: RecipeField) -> Option<i32> {
        self.fields.get(field)
    }

    /// Remove one caller override so the lower layer is visible again.
    pub fn reset(&mut self, field: RecipeField) {
        self.fields.set(field, None);
    }
}

/// Exact reduced rational represented with signed 64-bit parts.
///
/// Counts and cpt values are small enough for exact ratios; all arithmetic
/// used in validation is checked wide arithmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ratio {
    numerator: i64,
    denominator: i64,
}

impl Ratio {
    /// Construct a reduced ratio; a zero denominator returns `None`.
    pub fn new(numerator: i64, denominator: i64) -> Option<Self> {
        if denominator == 0 {
            return None;
        }
        Some(Self::from_parts(numerator, denominator))
    }

    pub(crate) fn from_parts(mut numerator: i64, mut denominator: i64) -> Self {
        debug_assert!(denominator != 0);
        if denominator < 0 {
            numerator = numerator.checked_neg().unwrap_or(i64::MIN);
            denominator = denominator.checked_neg().unwrap_or(i64::MAX);
        }
        if numerator == 0 {
            return Self {
                numerator: 0,
                denominator: 1,
            };
        }
        let mut a = numerator.unsigned_abs();
        let mut b = denominator.unsigned_abs();
        while b != 0 {
            let remainder = a % b;
            a = b;
            b = remainder;
        }
        let gcd = i64::try_from(a).unwrap_or(1);
        Self {
            numerator: numerator / gcd,
            denominator: denominator / gcd,
        }
    }

    /// Numerator in the ratio's units.
    pub const fn numerator(self) -> i64 {
        self.numerator
    }

    /// Positive reduced denominator.
    pub const fn denominator(self) -> i64 {
        self.denominator
    }

    /// Compare two ratios exactly without floating point.
    pub fn cmp_exact(self, other: Self) -> Ordering {
        let left = i128::from(self.numerator) * i128::from(other.denominator);
        let right = i128::from(other.numerator) * i128::from(self.denominator);
        left.cmp(&right)
    }

    /// Whether the ratio is strictly positive.
    pub const fn is_positive(self) -> bool {
        self.numerator > 0
    }

    /// Convert to `f64` for diagnostic output only; never for validation.
    pub fn to_f64(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }
}

impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

pub(crate) fn round_half_up_positive(numerator: i128, denominator: i128) -> Option<i128> {
    if numerator < 0 || denominator <= 0 {
        return None;
    }
    let doubled = numerator.checked_mul(2)?;
    let adjusted = doubled.checked_add(denominator)?;
    let two_denominator = denominator.checked_mul(2)?;
    Some(adjusted / two_denominator)
}

pub(crate) fn round_headings(body: i128, heading: i128) -> Option<(i128, i128, i128)> {
    let h1 = heading;
    let h2_num = heading.checked_mul(2)?.checked_add(body)?;
    let h3_num = heading.checked_add(body.checked_mul(2)?)?;
    let h2 = round_half_up_positive(h2_num, 3)?;
    let h3 = round_half_up_positive(h3_num, 3)?;
    Some((h1, h2, h3))
}

/// Typed recipe validation and projection error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeError {
    /// Offending leaf when one can be identified.
    pub field: Option<RecipeField>,
    /// Input layer associated with the failure.
    pub source: Option<ValueSource>,
    /// Machine-readable failure detail.
    pub kind: RecipeErrorKind,
}

impl RecipeError {
    pub(crate) const fn new(
        field: Option<RecipeField>,
        source: Option<ValueSource>,
        kind: RecipeErrorKind,
    ) -> Self {
        Self {
            field,
            source,
            kind,
        }
    }
}

/// Hard-error variants; these are returned before any target plan is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeErrorKind {
    /// Only schema version 1 is supported.
    UnsupportedSchema { found: u32 },
    /// An authored or overridden field is outside its inclusive range.
    InvalidRange { value: i32, min: i32, max: i32 },
    /// Rounded heading order violates h1 > h2 > h3 >= body.
    HeadingOrder {
        body_cpt: i32,
        heading_cpt: i32,
        h1_cpt: i64,
        h2_cpt: i64,
        h3_cpt: i64,
    },
    /// Paper width/height minus twice margin is not positive.
    PrintableAreaNotPositive {
        width_cpt: i32,
        height_cpt: i32,
        margin_cpt: i32,
    },
    /// Two-column/one-column paper cannot fit one fullwidth glyph after indent.
    FirstLineDoesNotFitPrint {
        available_num: i64,
        available_den: i64,
        required_num: i64,
        required_den: i64,
    },
    /// Web content width cannot fit one fullwidth glyph after first-line indent.
    FirstLineDoesNotFitWeb {
        available_num: i64,
        available_den: i64,
        required_num: i64,
        required_den: i64,
    },
    /// Checked wide arithmetic detected an overflow.
    ArithmeticOverflow { operation: &'static str },
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(field) = self.field {
            write!(f, "{}: ", field.as_str())?;
        }
        if let Some(source) = self.source {
            write!(f, "{source}: ")?;
        }
        match &self.kind {
            RecipeErrorKind::UnsupportedSchema { found } => {
                write!(f, "unsupported recipe schema_version {found}")
            }
            RecipeErrorKind::InvalidRange { value, min, max } => {
                write!(f, "value {value} is outside {min}..={max}")
            }
            RecipeErrorKind::HeadingOrder {
                body_cpt,
                heading_cpt,
                h1_cpt,
                h2_cpt,
                h3_cpt,
            } => write!(
                f,
                "heading order after rounding failed for body {body_cpt} cpt and heading {heading_cpt} cpt: h1={h1_cpt}, h2={h2_cpt}, h3={h3_cpt}"
            ),
            RecipeErrorKind::PrintableAreaNotPositive {
                width_cpt,
                height_cpt,
                margin_cpt,
            } => write!(
                f,
                "page {width_cpt}x{height_cpt} cpt with margin {margin_cpt} cpt has no positive printable area"
            ),
            RecipeErrorKind::FirstLineDoesNotFitPrint {
                available_num,
                available_den,
                required_num,
                required_den,
            } => write!(
                f,
                "paper first line needs {required_num}/{required_den} cpt after indent but column width is {available_num}/{available_den} cpt"
            ),
            RecipeErrorKind::FirstLineDoesNotFitWeb {
                available_num,
                available_den,
                required_num,
                required_den,
            } => write!(
                f,
                "Web first line needs {required_num}/{required_den} px after indent but content width is {available_num}/{available_den} px"
            ),
            RecipeErrorKind::ArithmeticOverflow { operation } => {
                write!(f, "arithmetic overflow during {operation}")
            }
        }
    }
}

impl std::error::Error for RecipeError {}
