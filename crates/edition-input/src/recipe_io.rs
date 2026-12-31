//! Bounded offline JSON reading and canonical writing for v1 layout recipes.
//!
//! This module implements the wire grammar frozen in `docs/layout-recipes.md`
//! for [`LayoutRecipe`] values. It is intentionally separate from the chapter
//! JSON envelope reader: a layout recipe is a small integer-valued document
//! with its own schema, key limits and error protocol.
//!
//! Reading is bounded before allocation or decoding: at most
//! [`MAX_RECIPE_BYTES`] raw bytes, one root object, nesting depth
//! [`MAX_RECIPE_DEPTH`] (root = 1), [`MAX_RECIPE_KEYS`] keys in total and
//! [`MAX_RECIPE_STRING_BYTES`] decoded UTF-8 bytes per key or string value.
//! Decoding uses explicit `serde` visitors over the locked `serde_json`
//! deserializer without deriving `serde` support or building a `Value` tree.
//! Duplicate keys are rejected after escape decoding, unknown fields are
//! rejected at every level, and signed, fractional, exponential, `-0` or
//! overflowing numbers are rejected before any recipe is returned.
//!
//! Canonical writing emits UTF-8 JSON with two-space indentation, LF line
//! endings, one trailing newline and the contract's key order. It persists
//! only explicit author values (including zero and values equal to the
//! built-in base), omits empty optional objects, and never includes caller
//! overrides, device state or paths. Decoding and writing perform no file or
//! network access; callers supply bounded bytes or a reader/writer.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::io::{Read, Write};

use inkfacet_content::{
    BuiltinVersion, LayoutRecipe, RECIPE_SCHEMA_VERSION, RecipeField, RecipeFields, RecipeId,
};
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

/// Maximum raw input bytes accepted by [`decode_recipe`].
pub const MAX_RECIPE_BYTES: usize = 65_536;
/// Maximum object nesting depth, counting the root object as level 1.
pub const MAX_RECIPE_DEPTH: usize = 8;
/// Maximum total number of keys across all objects in one recipe document.
pub const MAX_RECIPE_KEYS: usize = 96;
/// Maximum decoded UTF-8 bytes in one key or string value.
pub const MAX_RECIPE_STRING_BYTES: usize = 256;

const RECIPE_IO_ERROR: &str = "recipe JSON validation failed";

/// Independent limits for bounded recipe decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeIoLimits {
    /// Maximum raw input bytes.
    pub max_bytes: usize,
    /// Maximum object nesting depth, counting the root object as level 1.
    pub max_depth: usize,
    /// Maximum total number of keys across all objects.
    pub max_keys: usize,
    /// Maximum decoded UTF-8 bytes in one key or string value.
    pub max_string_bytes: usize,
}

impl RecipeIoLimits {
    /// Frozen default limits from the v1 layout-recipe contract.
    pub const DEFAULT: Self = Self {
        max_bytes: MAX_RECIPE_BYTES,
        max_depth: MAX_RECIPE_DEPTH,
        max_keys: MAX_RECIPE_KEYS,
        max_string_bytes: MAX_RECIPE_STRING_BYTES,
    };
}

impl Default for RecipeIoLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Typed reason for a rejected recipe document or write request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeIoErrorKind {
    /// Raw input exceeds the configured byte limit.
    InputTooLarge,
    /// Bounded reading failed with an I/O error.
    ReadFailed,
    /// Writing canonical output failed with an I/O error.
    WriteFailed,
    /// Input starts with a UTF-8 byte order mark.
    ByteOrderMark,
    /// Input is not valid UTF-8.
    InvalidUtf8,
    /// Input is not syntactically valid JSON (including bare control
    /// characters in strings and malformed escapes or separators).
    MalformedJson,
    /// Non-whitespace data follows the single root object.
    TrailingCharacters,
    /// Object nesting exceeds the configured depth limit.
    DepthLimitExceeded,
    /// Total key count exceeds the configured limit.
    KeyLimitExceeded,
    /// A decoded key or string value exceeds the configured byte limit.
    StringLimitExceeded,
    /// A JSON value has a type not allowed at this position.
    InvalidType,
    /// A key repeats after escape decoding inside one object.
    DuplicateField,
    /// A key is not defined for its object level.
    UnknownField,
    /// A required root field is absent.
    MissingField,
    /// `schema_version` is not the integer literal 1.
    UnsupportedSchemaVersion,
    /// `id` violates the v1 identifier grammar.
    InvalidId,
    /// `base` is not one of the two frozen built-in keys.
    InvalidBase,
    /// A signed or negative number token (including `-0`) was found.
    SignedNumber,
    /// A decimal or exponential number literal was found.
    NonIntegerNumber,
    /// An unsigned integer does not fit the field's integer type.
    IntegerOverflow,
    /// A field value is outside its inclusive contract range.
    OutOfRange,
}

impl RecipeIoErrorKind {
    const fn message(self) -> &'static str {
        match self {
            Self::InputTooLarge => "input exceeds the configured byte limit",
            Self::ReadFailed => "failed to read bounded recipe input",
            Self::WriteFailed => "failed to write canonical recipe output",
            Self::ByteOrderMark => "UTF-8 byte order mark is not accepted",
            Self::InvalidUtf8 => "input is not valid UTF-8",
            Self::MalformedJson => "invalid JSON syntax",
            Self::TrailingCharacters => "trailing characters after the root object",
            Self::DepthLimitExceeded => "object nesting exceeds the configured depth limit",
            Self::KeyLimitExceeded => "total key count exceeds the configured limit",
            Self::StringLimitExceeded => {
                "decoded key or string exceeds the configured UTF-8 byte limit"
            }
            Self::InvalidType => "unexpected JSON type for this field",
            Self::DuplicateField => "duplicate field after escape decoding",
            Self::UnknownField => "unknown field",
            Self::MissingField => "missing required field",
            Self::UnsupportedSchemaVersion => {
                "unsupported schema_version; expected integer literal 1"
            }
            Self::InvalidId => {
                "id must be 1 to 64 ASCII bytes starting with [a-z] and using [a-z0-9-]"
            }
            Self::InvalidBase => "base must be builtin:reading@1 or builtin:compact@1",
            Self::SignedNumber => "signed or negative number is not accepted",
            Self::NonIntegerNumber => "number must be an unsigned integer literal",
            Self::IntegerOverflow => "integer overflows the accepted field integer type",
            Self::OutOfRange => "value is outside the inclusive contract range",
        }
    }
}

/// A rejected recipe input or write request.
///
/// The error carries a stable field path, a typed reason and either a raw byte
/// offset (when known before JSON decoding) or a line/column pair reported by
/// `serde_json`. Line numbers are one-based; columns follow `serde_json`'s
/// one-based byte column convention (a column may be 0 immediately after a
/// newline). No input string, key or document body is copied into the error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeIoError {
    kind: RecipeIoErrorKind,
    path: &'static str,
    field: Option<RecipeField>,
    offset: Option<usize>,
    line: Option<usize>,
    column: Option<usize>,
}

impl RecipeIoError {
    fn at(kind: RecipeIoErrorKind, path: &'static str) -> Self {
        Self {
            kind,
            path,
            field: None,
            offset: None,
            line: None,
            column: None,
        }
    }

    fn for_field(kind: RecipeIoErrorKind, field: RecipeField) -> Self {
        Self {
            kind,
            path: field.as_str(),
            field: Some(field),
            offset: None,
            line: None,
            column: None,
        }
    }

    fn with_offset(mut self, offset: usize) -> Self {
        self.offset = Some(offset);
        self
    }

    fn with_position(mut self, line: usize, column: usize) -> Self {
        self.line = Some(line);
        self.column = Some(column);
        self
    }

    /// Typed failure category.
    pub const fn kind(&self) -> RecipeIoErrorKind {
        self.kind
    }

    /// Stable field path such as `roles.body.size_cpt`, `roles.body` or `$`.
    pub const fn path(&self) -> &'static str {
        self.path
    }

    /// Offending leaf field when the error belongs to one.
    pub const fn field(&self) -> Option<RecipeField> {
        self.field
    }

    /// Raw input byte offset when it is known without JSON decoding.
    pub const fn offset(&self) -> Option<usize> {
        self.offset
    }

    /// One-based input line when a JSON position is available.
    pub const fn line(&self) -> Option<usize> {
        self.line
    }

    /// One-based byte column reported by `serde_json` when a position is available.
    pub const fn column(&self) -> Option<usize> {
        self.column
    }
}

impl fmt::Display for RecipeIoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.path, self.kind.message())?;
        if let Some(offset) = self.offset {
            write!(formatter, " at byte {offset}")?;
        } else if let (Some(line), Some(column)) = (self.line, self.column) {
            write!(formatter, " at line {line}, column {column}")?;
        }
        Ok(())
    }
}

impl std::error::Error for RecipeIoError {}

/// Read at most [`MAX_RECIPE_BYTES`] + 1 bytes from `reader`.
///
/// Returns [`RecipeIoErrorKind::InputTooLarge`] as soon as more than the
/// configured byte limit is present, without reading further.
pub fn read_recipe_bounded<R: Read>(reader: R) -> Result<Vec<u8>, RecipeIoError> {
    read_recipe_bounded_with_limits(reader, &RecipeIoLimits::DEFAULT)
}

/// Read a bounded recipe source using explicit limits.
///
/// The reader is wrapped in a hard `take(max_bytes + 1)` bound so an
/// oversized stream is detected after at most `max_bytes + 1` bytes.
pub fn read_recipe_bounded_with_limits<R: Read>(
    reader: R,
    limits: &RecipeIoLimits,
) -> Result<Vec<u8>, RecipeIoError> {
    let cap = limits.max_bytes.saturating_add(1);
    let mut bytes = Vec::with_capacity(cap.min(8192));
    let mut bounded = reader.take(u64::try_from(cap).unwrap_or(u64::MAX));
    bounded
        .read_to_end(&mut bytes)
        .map_err(|_| RecipeIoError::at(RecipeIoErrorKind::ReadFailed, "$"))?;
    if bytes.len() > limits.max_bytes {
        return Err(RecipeIoError::at(RecipeIoErrorKind::InputTooLarge, "$"));
    }
    Ok(bytes)
}

/// Decode one bounded recipe document from bytes using the default limits.
pub fn decode_recipe(bytes: &[u8]) -> Result<LayoutRecipe, RecipeIoError> {
    decode_recipe_with_limits(bytes, &RecipeIoLimits::DEFAULT)
}

/// Decode one bounded recipe document from bytes using explicit limits.
///
/// Validation happens layer by layer through explicit visitors; no JSON
/// `Value` tree is built. The input must be one UTF-8 JSON object with no
/// BOM, no trailing values, unique keys after escape decoding and only the
/// fields of the frozen v1 recipe grammar.
pub fn decode_recipe_with_limits(
    bytes: &[u8],
    limits: &RecipeIoLimits,
) -> Result<LayoutRecipe, RecipeIoError> {
    if bytes.len() > limits.max_bytes {
        return Err(RecipeIoError::at(RecipeIoErrorKind::InputTooLarge, "$"));
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(RecipeIoError::at(RecipeIoErrorKind::ByteOrderMark, "$").with_offset(0));
    }
    if let Err(error) = std::str::from_utf8(bytes) {
        return Err(
            RecipeIoError::at(RecipeIoErrorKind::InvalidUtf8, "$").with_offset(error.valid_up_to())
        );
    }

    let ctx = DecodeContext {
        limits: *limits,
        keys_seen: Cell::new(0),
        error: RefCell::new(None),
    };
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let result = RecipeSeed { ctx: &ctx }.deserialize(&mut deserializer);
    let serde_error = match result {
        Ok(recipe) => {
            if let Err(error) = deserializer.end() {
                return Err(
                    RecipeIoError::at(RecipeIoErrorKind::TrailingCharacters, "$")
                        .with_position(error.line(), error.column()),
                );
            }
            return Ok(recipe);
        }
        Err(error) => error,
    };

    if let Some(mut error) = ctx.error.borrow_mut().take() {
        if error.line.is_none() && error.column.is_none() {
            error.line = Some(serde_error.line());
            error.column = Some(serde_error.column());
        }
        return Err(error);
    }

    let kind = match serde_error.classify() {
        serde_json::error::Category::Io => RecipeIoErrorKind::ReadFailed,
        serde_json::error::Category::Syntax
        | serde_json::error::Category::Eof
        | serde_json::error::Category::Data => RecipeIoErrorKind::MalformedJson,
    };
    Err(RecipeIoError::at(kind, "$").with_position(serde_error.line(), serde_error.column()))
}

/// Encode a recipe as canonical UTF-8 JSON text.
///
/// The output uses two-space indentation, LF line endings, exactly one
/// trailing newline and the contract key order. Only explicit author values
/// are written, including explicit zero and explicit defaults; empty optional
/// objects are omitted. Caller overrides, device state and paths are not part
/// of [`LayoutRecipe`] and are never written. Invalid schema versions and
/// out-of-range authored values fail before any output is produced.
pub fn encode_recipe_canonical(recipe: &LayoutRecipe) -> Result<String, RecipeIoError> {
    validate_for_write(recipe)?;
    let mut entries = Vec::with_capacity(6);
    entries.push("\"schema_version\": 1".to_owned());
    entries.push(format!("\"id\": {}", json_string(recipe.id.as_str())?));
    entries.push(format!("\"base\": {}", json_string(recipe.base.key())?));

    if let Some(roles) = render_roles(&recipe.fields) {
        entries.push(format!("\"roles\": {roles}"));
    }
    if let Some(print) = render_print(&recipe.fields) {
        entries.push(format!("\"print\": {print}"));
    }
    if let Some(web) = render_web(&recipe.fields) {
        entries.push(format!("\"web\": {web}"));
    }

    let mut output = render_object(0, &entries);
    output.push('\n');
    Ok(output)
}

/// Write canonical recipe JSON to a writer.
///
/// Validation and encoding complete before any byte is passed to `writer`, so
/// schema or range errors never produce a partial output.
pub fn write_recipe_canonical<W: Write>(
    recipe: &LayoutRecipe,
    writer: &mut W,
) -> Result<(), RecipeIoError> {
    let encoded = encode_recipe_canonical(recipe)?;
    writer
        .write_all(encoded.as_bytes())
        .map_err(|_| RecipeIoError::at(RecipeIoErrorKind::WriteFailed, "$"))
}

fn validate_for_write(recipe: &LayoutRecipe) -> Result<(), RecipeIoError> {
    if recipe.schema_version != RECIPE_SCHEMA_VERSION {
        return Err(RecipeIoError::at(
            RecipeIoErrorKind::UnsupportedSchemaVersion,
            "schema_version",
        ));
    }
    for field in RecipeField::ALL {
        if let Some(value) = recipe.fields.get(field) {
            let (min, max) = field.range();
            if !(min..=max).contains(&value) {
                return Err(RecipeIoError::for_field(
                    RecipeIoErrorKind::OutOfRange,
                    field,
                ));
            }
        }
    }
    Ok(())
}

fn json_string(value: &str) -> Result<String, RecipeIoError> {
    serde_json::to_string(value).map_err(|_| RecipeIoError::at(RecipeIoErrorKind::WriteFailed, "$"))
}

fn render_object(indent: usize, entries: &[String]) -> String {
    let mut output = String::from("{\n");
    let entry_indent = indent + 2;
    for (index, entry) in entries.iter().enumerate() {
        for _ in 0..entry_indent {
            output.push(' ');
        }
        output.push_str(entry);
        if index + 1 < entries.len() {
            output.push(',');
        }
        output.push('\n');
    }
    for _ in 0..indent {
        output.push(' ');
    }
    output.push('}');
    output
}

fn render_roles(fields: &RecipeFields<Option<i32>>) -> Option<String> {
    let mut entries = Vec::with_capacity(3);

    let mut body = Vec::with_capacity(3);
    if let Some(value) = fields.roles.body_size_cpt {
        body.push(format!("\"size_cpt\": {value}"));
    }
    if let Some(value) = fields.roles.first_line_cem {
        body.push(format!("\"first_line_cem\": {value}"));
    }
    if let Some(value) = fields.roles.space_after_cem {
        body.push(format!("\"space_after_cem\": {value}"));
    }
    if !body.is_empty() {
        entries.push(format!("\"body\": {}", render_object(4, &body)));
    }
    if let Some(value) = fields.roles.heading_size_cpt {
        entries.push(format!(
            "\"heading\": {}",
            render_object(4, &[format!("\"size_cpt\": {value}")])
        ));
    }
    if let Some(value) = fields.roles.caption_size_cpt {
        entries.push(format!(
            "\"caption\": {}",
            render_object(4, &[format!("\"size_cpt\": {value}")])
        ));
    }
    if entries.is_empty() {
        None
    } else {
        Some(render_object(2, &entries))
    }
}

fn render_print(fields: &RecipeFields<Option<i32>>) -> Option<String> {
    let mut entries = Vec::with_capacity(4);
    if let Some(value) = fields.print.page_width_cpt {
        entries.push(format!("\"page_w_cpt\": {value}"));
    }
    if let Some(value) = fields.print.page_height_cpt {
        entries.push(format!("\"page_h_cpt\": {value}"));
    }
    if let Some(value) = fields.print.margin_cpt {
        entries.push(format!("\"margin_cpt\": {value}"));
    }
    if let Some(value) = fields.print.columns {
        entries.push(format!("\"columns\": {value}"));
    }
    if entries.is_empty() {
        None
    } else {
        Some(render_object(2, &entries))
    }
}

fn render_web(fields: &RecipeFields<Option<i32>>) -> Option<String> {
    fields
        .web
        .measure_em
        .map(|value| render_object(2, &[format!("\"measure_em\": {value}")]))
}

struct DecodeContext {
    limits: RecipeIoLimits,
    keys_seen: Cell<usize>,
    error: RefCell<Option<RecipeIoError>>,
}

impl DecodeContext {
    fn record(&self, error: RecipeIoError) {
        let mut slot = self.error.borrow_mut();
        if slot.is_none() {
            *slot = Some(error);
        }
    }
}

fn fail<E: de::Error>(ctx: &DecodeContext, error: RecipeIoError) -> E {
    ctx.record(error);
    E::custom(RECIPE_IO_ERROR)
}

fn duplicate<E: de::Error>(ctx: &DecodeContext, path: &'static str) -> E {
    fail(
        ctx,
        RecipeIoError::at(RecipeIoErrorKind::DuplicateField, path),
    )
}

fn unknown<E: de::Error>(ctx: &DecodeContext, path: &'static str) -> E {
    fail(
        ctx,
        RecipeIoError::at(RecipeIoErrorKind::UnknownField, path),
    )
}

fn invalid_type<E: de::Error>(ctx: &DecodeContext, path: &'static str) -> E {
    fail(ctx, RecipeIoError::at(RecipeIoErrorKind::InvalidType, path))
}

macro_rules! reject_non_object_values {
    ($this:ident, $path:expr, $de:lifetime) => {
        fn visit_bool<E: de::Error>($this: Self, _value: bool) -> Result<Self::Value, E> {
            Err(invalid_type($this.ctx, $path))
        }
        fn visit_i64<E: de::Error>($this: Self, _value: i64) -> Result<Self::Value, E> {
            Err(invalid_type($this.ctx, $path))
        }
        fn visit_u64<E: de::Error>($this: Self, _value: u64) -> Result<Self::Value, E> {
            Err(invalid_type($this.ctx, $path))
        }
        fn visit_f64<E: de::Error>($this: Self, _value: f64) -> Result<Self::Value, E> {
            Err(invalid_type($this.ctx, $path))
        }
        fn visit_str<E: de::Error>($this: Self, _value: &str) -> Result<Self::Value, E> {
            Err(invalid_type($this.ctx, $path))
        }
        fn visit_unit<E: de::Error>($this: Self) -> Result<Self::Value, E> {
            Err(invalid_type($this.ctx, $path))
        }
        fn visit_seq<A: SeqAccess<$de>>($this: Self, _seq: A) -> Result<Self::Value, A::Error> {
            Err(invalid_type($this.ctx, $path))
        }
    };
}

struct KeySeed<'a> {
    ctx: &'a DecodeContext,
    path: &'static str,
}

impl<'de, 'a> DeserializeSeed<'de> for KeySeed<'a> {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(KeyVisitor {
            ctx: self.ctx,
            path: self.path,
        })
    }
}

struct KeyVisitor<'a> {
    ctx: &'a DecodeContext,
    path: &'static str,
}

impl<'de, 'a> Visitor<'de> for KeyVisitor<'a> {
    type Value = String;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object key string")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        let count = self.ctx.keys_seen.get().saturating_add(1);
        self.ctx.keys_seen.set(count);
        if count > self.ctx.limits.max_keys {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::KeyLimitExceeded, self.path),
            ));
        }
        if value.len() > self.ctx.limits.max_string_bytes {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::StringLimitExceeded, self.path),
            ));
        }
        Ok(value.to_owned())
    }
}

struct RecipeSeed<'a> {
    ctx: &'a DecodeContext,
}

impl<'de, 'a> DeserializeSeed<'de> for RecipeSeed<'a> {
    type Value = LayoutRecipe;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(RootVisitor { ctx: self.ctx })
    }
}

struct RootVisitor<'a> {
    ctx: &'a DecodeContext,
}

impl<'de, 'a> Visitor<'de> for RootVisitor<'a> {
    type Value = LayoutRecipe;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a layout recipe JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if 1 > self.ctx.limits.max_depth {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::DepthLimitExceeded, "$"),
            ));
        }
        let mut schema_version = None;
        let mut id = None;
        let mut base = None;
        let mut fields = RecipeFields::empty();
        let mut seen = 0u32;

        while let Some(key) = map.next_key_seed(KeySeed {
            ctx: self.ctx,
            path: "$",
        })? {
            match key.as_str() {
                "schema_version" => {
                    if seen & 1 != 0 {
                        return Err(duplicate(self.ctx, "schema_version"));
                    }
                    seen |= 1;
                    schema_version =
                        Some(map.next_value_seed(SchemaVersionSeed { ctx: self.ctx })?);
                }
                "id" => {
                    if seen & 2 != 0 {
                        return Err(duplicate(self.ctx, "id"));
                    }
                    seen |= 2;
                    let value = map.next_value_seed(StringSeed {
                        ctx: self.ctx,
                        path: "id",
                    })?;
                    match RecipeId::new(value) {
                        Ok(parsed) => id = Some(parsed),
                        Err(_) => {
                            return Err(fail(
                                self.ctx,
                                RecipeIoError::at(RecipeIoErrorKind::InvalidId, "id"),
                            ));
                        }
                    }
                }
                "base" => {
                    if seen & 4 != 0 {
                        return Err(duplicate(self.ctx, "base"));
                    }
                    seen |= 4;
                    let value = map.next_value_seed(StringSeed {
                        ctx: self.ctx,
                        path: "base",
                    })?;
                    match value.as_str() {
                        "builtin:reading@1" => base = Some(BuiltinVersion::ReadingV1),
                        "builtin:compact@1" => base = Some(BuiltinVersion::CompactV1),
                        _ => {
                            return Err(fail(
                                self.ctx,
                                RecipeIoError::at(RecipeIoErrorKind::InvalidBase, "base"),
                            ));
                        }
                    }
                }
                "roles" => {
                    if seen & 8 != 0 {
                        return Err(duplicate(self.ctx, "roles"));
                    }
                    seen |= 8;
                    let partial = map.next_value_seed(RolesSeed {
                        ctx: self.ctx,
                        depth: 2,
                    })?;
                    fields.roles.body_size_cpt = partial.body.size_cpt;
                    fields.roles.first_line_cem = partial.body.first_line_cem;
                    fields.roles.space_after_cem = partial.body.space_after_cem;
                    fields.roles.heading_size_cpt = partial.heading;
                    fields.roles.caption_size_cpt = partial.caption;
                }
                "print" => {
                    if seen & 16 != 0 {
                        return Err(duplicate(self.ctx, "print"));
                    }
                    seen |= 16;
                    let partial = map.next_value_seed(PrintSeed {
                        ctx: self.ctx,
                        depth: 2,
                    })?;
                    fields.print.page_width_cpt = partial.page_width_cpt;
                    fields.print.page_height_cpt = partial.page_height_cpt;
                    fields.print.margin_cpt = partial.margin_cpt;
                    fields.print.columns = partial.columns;
                }
                "web" => {
                    if seen & 32 != 0 {
                        return Err(duplicate(self.ctx, "web"));
                    }
                    seen |= 32;
                    fields.web.measure_em = map.next_value_seed(WebSeed {
                        ctx: self.ctx,
                        depth: 2,
                    })?;
                }
                _ => return Err(unknown(self.ctx, "$")),
            }
        }

        let Some(schema_version) = schema_version else {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::MissingField, "schema_version"),
            ));
        };
        let Some(id) = id else {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::MissingField, "id"),
            ));
        };
        let Some(base) = base else {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::MissingField, "base"),
            ));
        };
        Ok(LayoutRecipe {
            schema_version,
            id,
            base,
            fields,
        })
    }

    reject_non_object_values!(self, "$", 'de);
}

struct StringSeed<'a> {
    ctx: &'a DecodeContext,
    path: &'static str,
}

impl<'de, 'a> DeserializeSeed<'de> for StringSeed<'a> {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(StringVisitor {
            ctx: self.ctx,
            path: self.path,
        })
    }
}

struct StringVisitor<'a> {
    ctx: &'a DecodeContext,
    path: &'static str,
}

impl<'de, 'a> Visitor<'de> for StringVisitor<'a> {
    type Value = String;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON string")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        if value.len() > self.ctx.limits.max_string_bytes {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::StringLimitExceeded, self.path),
            ));
        }
        Ok(value.to_owned())
    }

    fn visit_bool<E: de::Error>(self, _value: bool) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, self.path))
    }

    fn visit_i64<E: de::Error>(self, _value: i64) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, self.path))
    }

    fn visit_u64<E: de::Error>(self, _value: u64) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, self.path))
    }

    fn visit_f64<E: de::Error>(self, _value: f64) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, self.path))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, self.path))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Self::Value, A::Error> {
        Err(invalid_type(self.ctx, self.path))
    }

    fn visit_map<A: MapAccess<'de>>(self, _map: A) -> Result<Self::Value, A::Error> {
        Err(invalid_type(self.ctx, self.path))
    }
}

struct SchemaVersionSeed<'a> {
    ctx: &'a DecodeContext,
}

impl<'de, 'a> DeserializeSeed<'de> for SchemaVersionSeed<'a> {
    type Value = u32;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(SchemaVersionVisitor { ctx: self.ctx })
    }
}

struct SchemaVersionVisitor<'a> {
    ctx: &'a DecodeContext,
}

impl<'de, 'a> Visitor<'de> for SchemaVersionVisitor<'a> {
    type Value = u32;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("integer literal 1")
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        if value == u64::from(RECIPE_SCHEMA_VERSION) {
            Ok(RECIPE_SCHEMA_VERSION)
        } else {
            Err(fail(
                self.ctx,
                RecipeIoError::at(
                    RecipeIoErrorKind::UnsupportedSchemaVersion,
                    "schema_version",
                ),
            ))
        }
    }

    fn visit_i64<E: de::Error>(self, _value: i64) -> Result<Self::Value, E> {
        Err(fail(
            self.ctx,
            RecipeIoError::at(RecipeIoErrorKind::SignedNumber, "schema_version"),
        ))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        let kind = if value.is_sign_negative() {
            RecipeIoErrorKind::SignedNumber
        } else {
            RecipeIoErrorKind::NonIntegerNumber
        };
        Err(fail(self.ctx, RecipeIoError::at(kind, "schema_version")))
    }

    fn visit_bool<E: de::Error>(self, _value: bool) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, "schema_version"))
    }

    fn visit_str<E: de::Error>(self, _value: &str) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, "schema_version"))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Err(invalid_type(self.ctx, "schema_version"))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Self::Value, A::Error> {
        Err(invalid_type(self.ctx, "schema_version"))
    }

    fn visit_map<A: MapAccess<'de>>(self, _map: A) -> Result<Self::Value, A::Error> {
        Err(invalid_type(self.ctx, "schema_version"))
    }
}

struct UIntSeed<'a> {
    ctx: &'a DecodeContext,
    field: RecipeField,
}

impl<'de, 'a> DeserializeSeed<'de> for UIntSeed<'a> {
    type Value = i32;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(UIntVisitor {
            ctx: self.ctx,
            field: self.field,
        })
    }
}

struct UIntVisitor<'a> {
    ctx: &'a DecodeContext,
    field: RecipeField,
}

impl<'de, 'a> Visitor<'de> for UIntVisitor<'a> {
    type Value = i32;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an unsigned integer literal")
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        if value > i64::from(i32::MAX) as u64 {
            return Err(fail(
                self.ctx,
                RecipeIoError::for_field(RecipeIoErrorKind::IntegerOverflow, self.field),
            ));
        }
        let value = value as i32;
        let (min, max) = self.field.range();
        if !(min..=max).contains(&value) {
            return Err(fail(
                self.ctx,
                RecipeIoError::for_field(RecipeIoErrorKind::OutOfRange, self.field),
            ));
        }
        Ok(value)
    }

    fn visit_i64<E: de::Error>(self, _value: i64) -> Result<Self::Value, E> {
        Err(fail(
            self.ctx,
            RecipeIoError::for_field(RecipeIoErrorKind::SignedNumber, self.field),
        ))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        let kind = if value.is_sign_negative() {
            RecipeIoErrorKind::SignedNumber
        } else {
            RecipeIoErrorKind::NonIntegerNumber
        };
        Err(fail(self.ctx, RecipeIoError::for_field(kind, self.field)))
    }

    fn visit_bool<E: de::Error>(self, _value: bool) -> Result<Self::Value, E> {
        Err(fail(
            self.ctx,
            RecipeIoError::for_field(RecipeIoErrorKind::InvalidType, self.field),
        ))
    }

    fn visit_str<E: de::Error>(self, _value: &str) -> Result<Self::Value, E> {
        Err(fail(
            self.ctx,
            RecipeIoError::for_field(RecipeIoErrorKind::InvalidType, self.field),
        ))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Err(fail(
            self.ctx,
            RecipeIoError::for_field(RecipeIoErrorKind::InvalidType, self.field),
        ))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Self::Value, A::Error> {
        Err(fail(
            self.ctx,
            RecipeIoError::for_field(RecipeIoErrorKind::InvalidType, self.field),
        ))
    }

    fn visit_map<A: MapAccess<'de>>(self, _map: A) -> Result<Self::Value, A::Error> {
        Err(fail(
            self.ctx,
            RecipeIoError::for_field(RecipeIoErrorKind::InvalidType, self.field),
        ))
    }
}

#[derive(Clone, Copy)]
enum RoleGroup {
    Body,
    Heading,
    Caption,
}

impl RoleGroup {
    const fn path(self) -> &'static str {
        match self {
            Self::Body => "roles.body",
            Self::Heading => "roles.heading",
            Self::Caption => "roles.caption",
        }
    }

    const fn size_field(self) -> RecipeField {
        match self {
            Self::Body => RecipeField::BodySizeCpt,
            Self::Heading => RecipeField::HeadingSizeCpt,
            Self::Caption => RecipeField::CaptionSizeCpt,
        }
    }
}

#[derive(Default)]
struct RoleGroupPartial {
    size_cpt: Option<i32>,
    first_line_cem: Option<i32>,
    space_after_cem: Option<i32>,
}

struct RolesSeed<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
}

impl<'de, 'a> DeserializeSeed<'de> for RolesSeed<'a> {
    type Value = RolesPartial;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(RolesVisitor {
            ctx: self.ctx,
            depth: self.depth,
        })
    }
}

#[derive(Default)]
struct RolesPartial {
    body: RoleGroupPartial,
    heading: Option<i32>,
    caption: Option<i32>,
}

struct RolesVisitor<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
}

impl<'de, 'a> Visitor<'de> for RolesVisitor<'a> {
    type Value = RolesPartial;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a roles object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if self.depth > self.ctx.limits.max_depth {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::DepthLimitExceeded, "roles"),
            ));
        }
        let mut partial = RolesPartial::default();
        let mut seen = 0u8;
        while let Some(key) = map.next_key_seed(KeySeed {
            ctx: self.ctx,
            path: "roles",
        })? {
            match key.as_str() {
                "body" => {
                    if seen & 1 != 0 {
                        return Err(duplicate(self.ctx, "roles.body"));
                    }
                    seen |= 1;
                    partial.body = map.next_value_seed(RoleGroupSeed {
                        ctx: self.ctx,
                        depth: self.depth + 1,
                        group: RoleGroup::Body,
                    })?;
                }
                "heading" => {
                    if seen & 2 != 0 {
                        return Err(duplicate(self.ctx, "roles.heading"));
                    }
                    seen |= 2;
                    let group = map.next_value_seed(RoleGroupSeed {
                        ctx: self.ctx,
                        depth: self.depth + 1,
                        group: RoleGroup::Heading,
                    })?;
                    partial.heading = group.size_cpt;
                }
                "caption" => {
                    if seen & 4 != 0 {
                        return Err(duplicate(self.ctx, "roles.caption"));
                    }
                    seen |= 4;
                    let group = map.next_value_seed(RoleGroupSeed {
                        ctx: self.ctx,
                        depth: self.depth + 1,
                        group: RoleGroup::Caption,
                    })?;
                    partial.caption = group.size_cpt;
                }
                _ => return Err(unknown(self.ctx, "roles")),
            }
        }
        Ok(partial)
    }

    reject_non_object_values!(self, "roles", 'de);
}

struct RoleGroupSeed<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
    group: RoleGroup,
}

impl<'de, 'a> DeserializeSeed<'de> for RoleGroupSeed<'a> {
    type Value = RoleGroupPartial;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(RoleGroupVisitor {
            ctx: self.ctx,
            depth: self.depth,
            group: self.group,
        })
    }
}

struct RoleGroupVisitor<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
    group: RoleGroup,
}

impl<'de, 'a> Visitor<'de> for RoleGroupVisitor<'a> {
    type Value = RoleGroupPartial;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a role group object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if self.depth > self.ctx.limits.max_depth {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::DepthLimitExceeded, self.group.path()),
            ));
        }
        let mut partial = RoleGroupPartial::default();
        let mut seen = 0u8;
        while let Some(key) = map.next_key_seed(KeySeed {
            ctx: self.ctx,
            path: self.group.path(),
        })? {
            match key.as_str() {
                "size_cpt" => {
                    if seen & 1 != 0 {
                        return Err(duplicate(self.ctx, self.group.size_field().as_str()));
                    }
                    seen |= 1;
                    partial.size_cpt = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: self.group.size_field(),
                    })?);
                }
                "first_line_cem" if matches!(self.group, RoleGroup::Body) => {
                    if seen & 2 != 0 {
                        return Err(duplicate(self.ctx, RecipeField::BodyFirstLineCem.as_str()));
                    }
                    seen |= 2;
                    partial.first_line_cem = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::BodyFirstLineCem,
                    })?);
                }
                "space_after_cem" if matches!(self.group, RoleGroup::Body) => {
                    if seen & 4 != 0 {
                        return Err(duplicate(self.ctx, RecipeField::BodySpaceAfterCem.as_str()));
                    }
                    seen |= 4;
                    partial.space_after_cem = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::BodySpaceAfterCem,
                    })?);
                }
                _ => return Err(unknown(self.ctx, self.group.path())),
            }
        }
        Ok(partial)
    }

    reject_non_object_values!(self, self.group.path(), 'de);
}

struct PrintSeed<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
}

impl<'de, 'a> DeserializeSeed<'de> for PrintSeed<'a> {
    type Value = PrintPartial;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(PrintVisitor {
            ctx: self.ctx,
            depth: self.depth,
        })
    }
}

#[derive(Default)]
struct PrintPartial {
    page_width_cpt: Option<i32>,
    page_height_cpt: Option<i32>,
    margin_cpt: Option<i32>,
    columns: Option<i32>,
}

struct PrintVisitor<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
}

impl<'de, 'a> Visitor<'de> for PrintVisitor<'a> {
    type Value = PrintPartial;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a print object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if self.depth > self.ctx.limits.max_depth {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::DepthLimitExceeded, "print"),
            ));
        }
        let mut partial = PrintPartial::default();
        let mut seen = 0u8;
        while let Some(key) = map.next_key_seed(KeySeed {
            ctx: self.ctx,
            path: "print",
        })? {
            match key.as_str() {
                "page_w_cpt" => {
                    if seen & 1 != 0 {
                        return Err(duplicate(self.ctx, RecipeField::PrintPageWidthCpt.as_str()));
                    }
                    seen |= 1;
                    partial.page_width_cpt = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::PrintPageWidthCpt,
                    })?);
                }
                "page_h_cpt" => {
                    if seen & 2 != 0 {
                        return Err(duplicate(
                            self.ctx,
                            RecipeField::PrintPageHeightCpt.as_str(),
                        ));
                    }
                    seen |= 2;
                    partial.page_height_cpt = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::PrintPageHeightCpt,
                    })?);
                }
                "margin_cpt" => {
                    if seen & 4 != 0 {
                        return Err(duplicate(self.ctx, RecipeField::PrintMarginCpt.as_str()));
                    }
                    seen |= 4;
                    partial.margin_cpt = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::PrintMarginCpt,
                    })?);
                }
                "columns" => {
                    if seen & 8 != 0 {
                        return Err(duplicate(self.ctx, RecipeField::PrintColumns.as_str()));
                    }
                    seen |= 8;
                    partial.columns = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::PrintColumns,
                    })?);
                }
                _ => return Err(unknown(self.ctx, "print")),
            }
        }
        Ok(partial)
    }

    reject_non_object_values!(self, "print", 'de);
}

struct WebSeed<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
}

impl<'de, 'a> DeserializeSeed<'de> for WebSeed<'a> {
    type Value = Option<i32>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(WebVisitor {
            ctx: self.ctx,
            depth: self.depth,
        })
    }
}

struct WebVisitor<'a> {
    ctx: &'a DecodeContext,
    depth: usize,
}

impl<'de, 'a> Visitor<'de> for WebVisitor<'a> {
    type Value = Option<i32>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a web object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if self.depth > self.ctx.limits.max_depth {
            return Err(fail(
                self.ctx,
                RecipeIoError::at(RecipeIoErrorKind::DepthLimitExceeded, "web"),
            ));
        }
        let mut measure_em = None;
        let mut seen = false;
        while let Some(key) = map.next_key_seed(KeySeed {
            ctx: self.ctx,
            path: "web",
        })? {
            match key.as_str() {
                "measure_em" => {
                    if seen {
                        return Err(duplicate(self.ctx, RecipeField::WebMeasureEm.as_str()));
                    }
                    seen = true;
                    measure_em = Some(map.next_value_seed(UIntSeed {
                        ctx: self.ctx,
                        field: RecipeField::WebMeasureEm,
                    })?);
                }
                _ => return Err(unknown(self.ctx, "web")),
            }
        }
        Ok(measure_em)
    }

    reject_non_object_values!(self, "web", 'de);
}
