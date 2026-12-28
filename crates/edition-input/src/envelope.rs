//! Bounded readers for chapter envelopes and raw UTF-8 HTML fragments.
//!
//! The strict reader accepts one UTF-8 JSON object with unique keys at every
//! path, integer `Code = 200`, `Error = null`, boolean `IsMult = false`,
//! `Data.Data.Content` as a non-empty string and integer
//! `Data.Data.CataParaCount = 0` as metadata only. Unknown metadata is
//! syntax-checked and skipped within budget and never changes these rules.
//! Opt-in compatibility permits raw LF or CRLF only inside the
//! `Data.Data.Content` string value, normalizes each sequence to LF, keeps the
//! raw source offsets and reports the count and first interval. A raw HTML
//! fragment is a separate explicit format and is never guessed from a suffix
//! or content.

use std::collections::HashSet;
use std::fmt;

use crate::source::{MapBuilder, SegmentKind, SourceMap, SourceSpan};

/// Default raw input ceiling: 64 MiB.
pub const DEFAULT_MAX_SOURCE_BYTES: usize = 64 * 1024 * 1024;
/// Default decoded HTML content ceiling: 16 MiB.
pub const DEFAULT_MAX_CONTENT_BYTES: usize = 16 * 1024 * 1024;
/// Default decoded-to-raw span map budget: 32 MiB.
pub const DEFAULT_MAX_SPAN_MAP_BYTES: usize = 32 * 1024 * 1024;
/// Default JSON container nesting depth, counting the root object as level 1.
pub const DEFAULT_MAX_JSON_DEPTH: usize = 32;

/// Explicit input carrier selected by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputFormat {
    /// Raw UTF-8 HTML fragment bytes mapped one-to-one; no envelope parsing.
    HtmlFragment,
    /// Strict UTF-8 JSON envelope; no raw control character in any string.
    JsonStrict,
    /// JSON envelope that additionally accepts raw LF and CRLF only inside
    /// `Data.Data.Content`; each sequence normalizes to one LF.
    JsonContentNewlines,
}

/// Independent decoding budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Maximum raw input bytes checked before UTF-8 validation or allocation.
    pub max_source_bytes: usize,
    /// Maximum decoded HTML content bytes checked before growing output.
    pub max_content_bytes: usize,
    /// Maximum span map bytes charged at [`crate::MapSegment::ACCOUNTED_BYTES`] per segment.
    pub max_span_map_bytes: usize,
    /// Maximum JSON container nesting depth, counting the root object as level 1.
    pub max_json_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_source_bytes: DEFAULT_MAX_SOURCE_BYTES,
            max_content_bytes: DEFAULT_MAX_CONTENT_BYTES,
            max_span_map_bytes: DEFAULT_MAX_SPAN_MAP_BYTES,
            max_json_depth: DEFAULT_MAX_JSON_DEPTH,
        }
    }
}

/// Envelope field paths used in diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The root JSON value itself.
    Envelope,
    /// `$.Code`.
    Code,
    /// `$.Error`.
    Error,
    /// `$.IsMult`.
    IsMult,
    /// `$.Data`.
    Data,
    /// `$.Data.Data`.
    NestedData,
    /// `$.Data.Data.Content`.
    Content,
    /// `$.Data.Data.CataParaCount`.
    CataParaCount,
}

impl Field {
    /// Stable JSON path name for diagnostics.
    pub const fn path(self) -> &'static str {
        match self {
            Self::Envelope => "$",
            Self::Code => "$.Code",
            Self::Error => "$.Error",
            Self::IsMult => "$.IsMult",
            Self::Data => "$.Data",
            Self::NestedData => "$.Data.Data",
            Self::Content => "$.Data.Data.Content",
            Self::CataParaCount => "$.Data.Data.CataParaCount",
        }
    }
}

/// Which decoding budget was exceeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// Raw input bytes.
    SourceBytes,
    /// Decoded HTML content bytes.
    ContentBytes,
    /// Span map segment bytes.
    SpanMapBytes,
    /// JSON container nesting depth.
    JsonDepth,
}

impl LimitKind {
    const fn description(self) -> &'static str {
        match self {
            Self::SourceBytes => "source byte",
            Self::ContentBytes => "decoded content byte",
            Self::SpanMapBytes => "span map",
            Self::JsonDepth => "JSON nesting depth",
        }
    }
}

/// Typed reason for a rejected input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Input is not valid UTF-8.
    InvalidUtf8,
    /// A configured decoding budget would be exceeded.
    Limit(LimitKind),
    /// Input is empty.
    EmptyInput,
    /// Input ended before a complete JSON value.
    UnexpectedEnd,
    /// A JSON token appeared where another one was required.
    UnexpectedByte,
    /// Non-whitespace bytes follow the single root JSON value.
    TrailingData,
    /// A JSON number does not follow the strict grammar.
    InvalidNumber,
    /// A JSON literal such as `true`, `false` or `null` is malformed.
    InvalidLiteral,
    /// A string escape is not one of the JSON escapes.
    InvalidEscape,
    /// A `\u` escape is incomplete or contains non-hexadecimal digits.
    InvalidUnicodeEscape,
    /// A UTF-16 surrogate code unit is unpaired.
    LoneSurrogate,
    /// A raw line break appeared where only escapes are accepted.
    RawNewline,
    /// A raw CR was not part of an accepted CRLF sequence.
    BareCarriageReturn,
    /// Another unescaped control character appeared in a JSON string.
    ControlCharacter(u8),
    /// An object repeats a key in the same object.
    DuplicateKey,
    /// A required envelope field is absent.
    MissingField(Field),
    /// A field has the wrong type or an unsupported value.
    InvalidField(Field),
    /// `Data.Data.Content` is an empty string.
    EmptyContent,
}

impl ErrorKind {
    fn message(self) -> &'static str {
        match self {
            Self::InvalidUtf8 => "input is not valid UTF-8",
            Self::Limit(kind) => match kind {
                LimitKind::SourceBytes => "source byte limit exceeded",
                LimitKind::ContentBytes => "decoded content byte limit exceeded",
                LimitKind::SpanMapBytes => "span map budget exceeded",
                LimitKind::JsonDepth => "JSON nesting depth limit exceeded",
            },
            Self::EmptyInput => "input is empty",
            Self::UnexpectedEnd => "unexpected end of JSON input",
            Self::UnexpectedByte => "unexpected byte in JSON input",
            Self::TrailingData => "trailing data after the JSON value",
            Self::InvalidNumber => "invalid JSON number",
            Self::InvalidLiteral => "invalid JSON literal",
            Self::InvalidEscape => "invalid JSON string escape",
            Self::InvalidUnicodeEscape => "invalid JSON Unicode escape",
            Self::LoneSurrogate => "unpaired UTF-16 surrogate in JSON string",
            Self::RawNewline => "raw line break is not accepted in this JSON string",
            Self::BareCarriageReturn => "bare carriage return is not accepted",
            Self::ControlCharacter(_) => "unescaped control character in JSON string",
            Self::DuplicateKey => "duplicate object key",
            Self::MissingField(field) => match field {
                Field::Envelope => "missing JSON object envelope",
                _ => "missing required envelope field",
            },
            Self::InvalidField(_) => "invalid envelope field",
            Self::EmptyContent => "Data.Data.Content must be non-empty",
        }
    }
}

/// A rejected input with a byte offset and no copied body text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError {
    kind: ErrorKind,
    offset: usize,
}

impl DecodeError {
    /// Construct an error for a reason and raw input byte offset.
    pub const fn new(kind: ErrorKind, offset: usize) -> Self {
        Self { kind, offset }
    }

    /// Typed reason.
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Raw input byte offset where decoding failed.
    pub const fn offset(&self) -> usize {
        self.offset
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ErrorKind::Limit(kind) => {
                write!(formatter, "{} at byte {}", kind.description(), self.offset)
            }
            ErrorKind::ControlCharacter(byte) => {
                write!(
                    formatter,
                    "unescaped control character U+{byte:04X} at byte {}",
                    self.offset
                )
            }
            ErrorKind::MissingField(field) => {
                write!(
                    formatter,
                    "missing required field {} at byte {}",
                    field.path(),
                    self.offset
                )
            }
            ErrorKind::InvalidField(field) => {
                write!(
                    formatter,
                    "invalid value for field {} at byte {}",
                    field.path(),
                    self.offset
                )
            }
            kind => write!(formatter, "{} at byte {}", kind.message(), self.offset),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Warning for raw line breaks normalized in the opt-in compatibility mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewlineWarning {
    /// Number of raw LF or CRLF sequences normalized to one LF each.
    pub count: usize,
    /// Raw source interval of the first normalized sequence.
    pub first: SourceSpan,
}

/// Validated envelope metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvelopeMetadata {
    /// Validated `Data.Data.CataParaCount`; always zero and never a paragraph count.
    pub cata_para_count: u32,
    /// Raw source bytes between the quotes of `Data.Data.Content`.
    pub content_source: SourceSpan,
}

/// Decoded HTML content together with its exact raw source locations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedChapter {
    format: InputFormat,
    content: String,
    source_map: SourceMap,
    warning: Option<NewlineWarning>,
    envelope: Option<EnvelopeMetadata>,
}

impl DecodedChapter {
    /// Format used to decode this chapter.
    pub const fn format(&self) -> InputFormat {
        self.format
    }

    /// Decoded HTML fragment as UTF-8 text.
    pub fn content(&self) -> &str {
        &self.content
    }

    /// Decoded HTML fragment bytes.
    pub fn content_bytes(&self) -> &[u8] {
        self.content.as_bytes()
    }

    /// Compact decoded-to-raw byte map.
    pub fn source_map(&self) -> &SourceMap {
        &self.source_map
    }

    /// Present only when compatibility normalized at least one raw line break.
    pub const fn newline_warning(&self) -> Option<NewlineWarning> {
        self.warning
    }

    /// Present only for JSON envelope formats.
    pub fn envelope(&self) -> Option<&EnvelopeMetadata> {
        self.envelope.as_ref()
    }
}

/// Decode with the default [`Limits`].
pub fn decode(input: &[u8], format: InputFormat) -> Result<DecodedChapter, DecodeError> {
    decode_with_limits(input, format, &Limits::default())
}

/// Decode with explicit budgets.
///
/// The source length is checked before UTF-8 validation, scanning or output
/// allocation. Content and span map limits are checked before each growth.
pub fn decode_with_limits(
    input: &[u8],
    format: InputFormat,
    limits: &Limits,
) -> Result<DecodedChapter, DecodeError> {
    if input.len() > limits.max_source_bytes {
        return Err(DecodeError::new(
            ErrorKind::Limit(LimitKind::SourceBytes),
            limits.max_source_bytes,
        ));
    }
    if let Err(error) = std::str::from_utf8(input) {
        return Err(DecodeError::new(
            ErrorKind::InvalidUtf8,
            error.valid_up_to(),
        ));
    }
    match format {
        InputFormat::HtmlFragment => decode_html_fragment(input, limits),
        InputFormat::JsonStrict => decode_json(input, false, limits),
        InputFormat::JsonContentNewlines => decode_json(input, true, limits),
    }
}

fn decode_html_fragment(input: &[u8], limits: &Limits) -> Result<DecodedChapter, DecodeError> {
    if input.is_empty() {
        return Err(DecodeError::new(ErrorKind::EmptyInput, 0));
    }
    if input.len() > limits.max_content_bytes {
        return Err(DecodeError::new(
            ErrorKind::Limit(LimitKind::ContentBytes),
            limits.max_content_bytes,
        ));
    }
    let mut map = MapBuilder::new(limits.max_span_map_bytes);
    map.extend_literal(0, input.len())
        .map_err(|()| DecodeError::new(ErrorKind::Limit(LimitKind::SpanMapBytes), 0))?;
    let text = std::str::from_utf8(input)
        .map_err(|error| DecodeError::new(ErrorKind::InvalidUtf8, error.valid_up_to()))?;
    Ok(DecodedChapter {
        format: InputFormat::HtmlFragment,
        content: text.to_owned(),
        source_map: map.finish(input.len()),
        warning: None,
        envelope: None,
    })
}

fn decode_json(
    input: &[u8],
    allow_content_newlines: bool,
    limits: &Limits,
) -> Result<DecodedChapter, DecodeError> {
    if input.is_empty() {
        return Err(DecodeError::new(ErrorKind::EmptyInput, 0));
    }
    let mut parser = Parser {
        input,
        pos: 0,
        limits,
        allow_content_newlines,
    };
    parser.skip_ws();
    if parser.pos == input.len() {
        return Err(DecodeError::new(ErrorKind::UnexpectedEnd, parser.pos));
    }
    if parser.peek() != Some(b'{') {
        return Err(DecodeError::new(
            ErrorKind::InvalidField(Field::Envelope),
            parser.pos,
        ));
    }
    if limits.max_json_depth == 0 {
        return Err(DecodeError::new(
            ErrorKind::Limit(LimitKind::JsonDepth),
            parser.pos,
        ));
    }
    let content = parser.parse_root_object()?;
    parser.skip_ws();
    if parser.pos != input.len() {
        return Err(DecodeError::new(ErrorKind::TrailingData, parser.pos));
    }
    Ok(DecodedChapter {
        format: if allow_content_newlines {
            InputFormat::JsonContentNewlines
        } else {
            InputFormat::JsonStrict
        },
        content: content.content,
        source_map: content.map,
        warning: content.warning,
        envelope: Some(EnvelopeMetadata {
            cata_para_count: 0,
            content_source: content.source,
        }),
    })
}

struct ParsedContent {
    content: String,
    map: SourceMap,
    warning: Option<NewlineWarning>,
    source: SourceSpan,
}

enum RootKey {
    Code,
    Error,
    IsMult,
    Data,
    Other,
}

enum PayloadKey {
    Content,
    CataParaCount,
    Other,
}

enum SkipFrame {
    Array,
    Object(HashSet<String>),
}

struct NumberToken {
    integer: bool,
    negative: bool,
    digits_start: usize,
    digits_end: usize,
}

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
    limits: &'a Limits,
    allow_content_newlines: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect_byte(&mut self, byte: u8) -> Result<(), DecodeError> {
        match self.peek() {
            Some(found) if found == byte => {
                self.pos += 1;
                Ok(())
            }
            Some(_) => Err(DecodeError::new(ErrorKind::UnexpectedByte, self.pos)),
            None => Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos)),
        }
    }

    fn expect_literal(&mut self, literal: &[u8]) -> Result<(), DecodeError> {
        let start = self.pos;
        let remaining = &self.input[start..];
        if remaining.starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else if remaining.len() < literal.len() && literal.starts_with(remaining) {
            Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.input.len()))
        } else {
            Err(DecodeError::new(ErrorKind::InvalidLiteral, start))
        }
    }

    fn check_depth(&self, depth: usize) -> Result<(), DecodeError> {
        if depth > self.limits.max_json_depth {
            Err(DecodeError::new(
                ErrorKind::Limit(LimitKind::JsonDepth),
                self.pos,
            ))
        } else {
            Ok(())
        }
    }

    fn object_separator(&mut self) -> Result<bool, DecodeError> {
        self.skip_ws();
        match self.peek() {
            Some(b',') => {
                self.pos += 1;
                Ok(true)
            }
            Some(b'}') => {
                self.pos += 1;
                Ok(false)
            }
            Some(_) => Err(DecodeError::new(ErrorKind::UnexpectedByte, self.pos)),
            None => Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos)),
        }
    }

    fn control_error(&self, byte: u8) -> DecodeError {
        let kind = if byte == b'\n' || byte == b'\r' {
            ErrorKind::RawNewline
        } else {
            ErrorKind::ControlCharacter(byte)
        };
        DecodeError::new(kind, self.pos)
    }

    fn parse_escape(&mut self, escape_start: usize) -> Result<char, DecodeError> {
        self.pos += 1;
        let Some(escaped) = self.peek() else {
            return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos));
        };
        let simple = match escaped {
            b'"' => Some('"'),
            b'\\' => Some('\\'),
            b'/' => Some('/'),
            b'b' => Some('\u{0008}'),
            b'f' => Some('\u{000C}'),
            b'n' => Some('\n'),
            b'r' => Some('\r'),
            b't' => Some('\t'),
            _ => None,
        };
        if let Some(character) = simple {
            self.pos += 1;
            return Ok(character);
        }
        if escaped != b'u' {
            return Err(DecodeError::new(ErrorKind::InvalidEscape, escape_start));
        }
        self.pos += 1;
        let first = self.read_hex4(escape_start)?;
        if (0xD800..=0xDBFF).contains(&first) {
            if self.peek() != Some(b'\\') || self.input.get(self.pos + 1) != Some(&b'u') {
                return Err(DecodeError::new(ErrorKind::LoneSurrogate, escape_start));
            }
            self.pos += 2;
            let second = self.read_hex4(escape_start)?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return Err(DecodeError::new(ErrorKind::LoneSurrogate, escape_start));
            }
            let code_point =
                0x10000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00);
            char::from_u32(code_point)
                .ok_or(DecodeError::new(ErrorKind::LoneSurrogate, escape_start))
        } else if (0xDC00..=0xDFFF).contains(&first) {
            Err(DecodeError::new(ErrorKind::LoneSurrogate, escape_start))
        } else {
            char::from_u32(u32::from(first))
                .ok_or(DecodeError::new(ErrorKind::LoneSurrogate, escape_start))
        }
    }

    fn read_hex4(&mut self, escape_start: usize) -> Result<u16, DecodeError> {
        if self.input.len() - self.pos < 4 {
            return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.input.len()));
        }
        let digits = &self.input[self.pos..self.pos + 4];
        let mut value = 0u16;
        for &byte in digits {
            let digit = match byte {
                b'0'..=b'9' => u16::from(byte - b'0'),
                b'a'..=b'f' => u16::from(byte - b'a') + 10,
                b'A'..=b'F' => u16::from(byte - b'A') + 10,
                _ => {
                    return Err(DecodeError::new(
                        ErrorKind::InvalidUnicodeEscape,
                        escape_start,
                    ));
                }
            };
            value = (value << 4) | digit;
        }
        self.pos += 4;
        Ok(value)
    }

    fn parse_key(&mut self) -> Result<String, DecodeError> {
        match self.peek() {
            Some(b'"') => {}
            Some(_) => return Err(DecodeError::new(ErrorKind::UnexpectedByte, self.pos)),
            None => return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos)),
        }
        self.pos += 1;
        let mut key = String::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos));
            };
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(key);
                }
                b'\\' => {
                    let escape_start = self.pos;
                    let character = self.parse_escape(escape_start)?;
                    key.push(character);
                }
                byte if byte < 0x20 => return Err(self.control_error(byte)),
                _ => {
                    let start = self.pos;
                    while let Some(next) = self.peek() {
                        if next == b'"' || next == b'\\' || next < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    let text =
                        std::str::from_utf8(&self.input[start..self.pos]).map_err(|error| {
                            DecodeError::new(ErrorKind::InvalidUtf8, start + error.valid_up_to())
                        })?;
                    key.push_str(text);
                }
            }
        }
    }

    fn skip_string(&mut self) -> Result<(), DecodeError> {
        self.pos += 1;
        loop {
            match self.peek() {
                None => return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos)),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(b'\\') => {
                    let escape_start = self.pos;
                    self.parse_escape(escape_start)?;
                }
                Some(byte) if byte < 0x20 => return Err(self.control_error(byte)),
                Some(_) => {
                    while let Some(next) = self.peek() {
                        if next == b'"' || next == b'\\' || next < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                }
            }
        }
    }

    fn parse_content_string(&mut self) -> Result<ParsedContent, DecodeError> {
        let quote_start = self.pos;
        self.pos += 1;
        let inner_start = self.pos;
        let mut content = String::new();
        let mut map = MapBuilder::new(self.limits.max_span_map_bytes);
        let mut normalized = 0usize;
        let mut first_normalized: Option<SourceSpan> = None;
        loop {
            match self.peek() {
                None => return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos)),
                Some(b'"') => {
                    let inner_end = self.pos;
                    self.pos += 1;
                    if content.is_empty() {
                        return Err(DecodeError::new(ErrorKind::EmptyContent, quote_start));
                    }
                    let source = SourceSpan::new(inner_start, inner_end)
                        .ok_or(DecodeError::new(ErrorKind::UnexpectedByte, quote_start))?;
                    return Ok(ParsedContent {
                        content,
                        map: map.finish(self.input.len()),
                        warning: first_normalized.map(|first| NewlineWarning {
                            count: normalized,
                            first,
                        }),
                        source,
                    });
                }
                Some(b'\\') => {
                    let escape_start = self.pos;
                    let character = self.parse_escape(escape_start)?;
                    let source_len = self.pos - escape_start;
                    let decoded_len = character.len_utf8();
                    let new_len =
                        content
                            .len()
                            .checked_add(decoded_len)
                            .ok_or(DecodeError::new(
                                ErrorKind::Limit(LimitKind::ContentBytes),
                                escape_start,
                            ))?;
                    if new_len > self.limits.max_content_bytes {
                        return Err(DecodeError::new(
                            ErrorKind::Limit(LimitKind::ContentBytes),
                            escape_start,
                        ));
                    }
                    map.push_segment(escape_start, source_len, decoded_len, SegmentKind::Escape)
                        .map_err(|()| {
                            DecodeError::new(
                                ErrorKind::Limit(LimitKind::SpanMapBytes),
                                escape_start,
                            )
                        })?;
                    content.push(character);
                }
                Some(b'\n') if self.allow_content_newlines => {
                    let position = self.pos;
                    if content.len() >= self.limits.max_content_bytes {
                        return Err(DecodeError::new(
                            ErrorKind::Limit(LimitKind::ContentBytes),
                            position,
                        ));
                    }
                    map.extend_literal(position, 1).map_err(|()| {
                        DecodeError::new(ErrorKind::Limit(LimitKind::SpanMapBytes), position)
                    })?;
                    content.push('\n');
                    normalized = normalized.saturating_add(1);
                    if first_normalized.is_none() {
                        first_normalized = SourceSpan::new(position, position + 1);
                    }
                    self.pos += 1;
                }
                Some(b'\r') if self.allow_content_newlines => {
                    let position = self.pos;
                    if self.input.get(position + 1) != Some(&b'\n') {
                        return Err(DecodeError::new(ErrorKind::BareCarriageReturn, position));
                    }
                    if content.len() >= self.limits.max_content_bytes {
                        return Err(DecodeError::new(
                            ErrorKind::Limit(LimitKind::ContentBytes),
                            position,
                        ));
                    }
                    map.push_segment(position, 2, 1, SegmentKind::NormalizedCrlf)
                        .map_err(|()| {
                            DecodeError::new(ErrorKind::Limit(LimitKind::SpanMapBytes), position)
                        })?;
                    content.push('\n');
                    normalized = normalized.saturating_add(1);
                    if first_normalized.is_none() {
                        first_normalized = SourceSpan::new(position, position + 2);
                    }
                    self.pos += 2;
                }
                Some(byte) if byte < 0x20 => return Err(self.control_error(byte)),
                Some(_) => {
                    let run_start = self.pos;
                    while let Some(next) = self.peek() {
                        if next == b'"' || next == b'\\' || next < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    let run_end = self.pos;
                    let run_len = run_end - run_start;
                    let Some(new_len) = content.len().checked_add(run_len) else {
                        return Err(DecodeError::new(
                            ErrorKind::Limit(LimitKind::ContentBytes),
                            run_start,
                        ));
                    };
                    if new_len > self.limits.max_content_bytes {
                        let remaining = self.limits.max_content_bytes.saturating_sub(content.len());
                        let offset = run_start.saturating_add(remaining).min(run_end);
                        return Err(DecodeError::new(
                            ErrorKind::Limit(LimitKind::ContentBytes),
                            offset,
                        ));
                    }
                    let text =
                        std::str::from_utf8(&self.input[run_start..run_end]).map_err(|error| {
                            DecodeError::new(
                                ErrorKind::InvalidUtf8,
                                run_start + error.valid_up_to(),
                            )
                        })?;
                    map.extend_literal(run_start, run_len).map_err(|()| {
                        DecodeError::new(ErrorKind::Limit(LimitKind::SpanMapBytes), run_start)
                    })?;
                    content.push_str(text);
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<NumberToken, DecodeError> {
        let negative = self.peek() == Some(b'-');
        if negative {
            self.pos += 1;
        }
        let digits_start = self.pos;
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(DecodeError::new(ErrorKind::InvalidNumber, self.pos));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            Some(_) => return Err(DecodeError::new(ErrorKind::InvalidNumber, self.pos)),
            None => return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos)),
        }
        let digits_end = self.pos;
        let mut integer = true;
        if self.peek() == Some(b'.') {
            integer = false;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(DecodeError::new(ErrorKind::InvalidNumber, self.pos));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            integer = false;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(DecodeError::new(ErrorKind::InvalidNumber, self.pos));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        Ok(NumberToken {
            integer,
            negative,
            digits_start,
            digits_end,
        })
    }

    fn small_integer(&self, token: &NumberToken) -> Option<i128> {
        let digits = &self.input[token.digits_start..token.digits_end];
        let mut value = 0i128;
        for &byte in digits {
            value = value
                .checked_mul(10)?
                .checked_add(i128::from(byte - b'0'))?;
        }
        if token.negative {
            value = -value;
        }
        Some(value)
    }

    fn parse_code_field(&mut self) -> Result<(), DecodeError> {
        let start = self.pos;
        if !matches!(self.peek(), Some(b'-' | b'0'..=b'9')) {
            return Err(DecodeError::new(
                ErrorKind::InvalidField(Field::Code),
                start,
            ));
        }
        let token = self.parse_number()?;
        if !token.integer || self.small_integer(&token) != Some(200) {
            return Err(DecodeError::new(
                ErrorKind::InvalidField(Field::Code),
                start,
            ));
        }
        Ok(())
    }

    fn parse_zero_field(&mut self, field: Field) -> Result<(), DecodeError> {
        let start = self.pos;
        if !matches!(self.peek(), Some(b'-' | b'0'..=b'9')) {
            return Err(DecodeError::new(ErrorKind::InvalidField(field), start));
        }
        let token = self.parse_number()?;
        if !token.integer || self.small_integer(&token) != Some(0) {
            return Err(DecodeError::new(ErrorKind::InvalidField(field), start));
        }
        Ok(())
    }

    fn parse_null_field(&mut self, field: Field) -> Result<(), DecodeError> {
        let start = self.pos;
        match self.peek() {
            Some(b'n') => self.expect_literal(b"null"),
            Some(b't') => {
                self.expect_literal(b"true")?;
                Err(DecodeError::new(ErrorKind::InvalidField(field), start))
            }
            Some(b'f') => {
                self.expect_literal(b"false")?;
                Err(DecodeError::new(ErrorKind::InvalidField(field), start))
            }
            _ => Err(DecodeError::new(ErrorKind::InvalidField(field), start)),
        }
    }

    fn parse_false_field(&mut self) -> Result<(), DecodeError> {
        let start = self.pos;
        match self.peek() {
            Some(b'f') => {
                self.expect_literal(b"false")?;
                Ok(())
            }
            Some(b't') => {
                self.expect_literal(b"true")?;
                Err(DecodeError::new(
                    ErrorKind::InvalidField(Field::IsMult),
                    start,
                ))
            }
            _ => Err(DecodeError::new(
                ErrorKind::InvalidField(Field::IsMult),
                start,
            )),
        }
    }

    fn check_skip_depth(
        &self,
        container_depth: usize,
        open_frames: usize,
    ) -> Result<(), DecodeError> {
        let depth = container_depth
            .checked_add(open_frames)
            .and_then(|depth| depth.checked_add(1))
            .ok_or(DecodeError::new(
                ErrorKind::Limit(LimitKind::JsonDepth),
                self.pos,
            ))?;
        if depth > self.limits.max_json_depth {
            return Err(DecodeError::new(
                ErrorKind::Limit(LimitKind::JsonDepth),
                self.pos,
            ));
        }
        Ok(())
    }

    fn skip_value(&mut self, container_depth: usize) -> Result<(), DecodeError> {
        let mut stack: Vec<SkipFrame> = Vec::new();
        'value: loop {
            self.skip_ws();
            let Some(byte) = self.peek() else {
                return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos));
            };
            match byte {
                b'{' => {
                    self.check_skip_depth(container_depth, stack.len())?;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                    } else {
                        let mut keys = HashSet::new();
                        let key = self.parse_key()?;
                        keys.insert(key);
                        self.skip_ws();
                        self.expect_byte(b':')?;
                        stack.push(SkipFrame::Object(keys));
                        continue 'value;
                    }
                }
                b'[' => {
                    self.check_skip_depth(container_depth, stack.len())?;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                    } else {
                        stack.push(SkipFrame::Array);
                        continue 'value;
                    }
                }
                b'"' => self.skip_string()?,
                b'-' | b'0'..=b'9' => {
                    self.parse_number()?;
                }
                b't' => self.expect_literal(b"true")?,
                b'f' => self.expect_literal(b"false")?,
                b'n' => self.expect_literal(b"null")?,
                _ => return Err(DecodeError::new(ErrorKind::UnexpectedByte, self.pos)),
            }
            loop {
                if stack.is_empty() {
                    return Ok(());
                }
                let is_array = matches!(stack.last(), Some(SkipFrame::Array));
                self.skip_ws();
                let Some(next) = self.peek() else {
                    return Err(DecodeError::new(ErrorKind::UnexpectedEnd, self.pos));
                };
                if is_array {
                    if next == b',' {
                        self.pos += 1;
                        continue 'value;
                    }
                    if next == b']' {
                        self.pos += 1;
                        stack.pop();
                        continue;
                    }
                    return Err(DecodeError::new(ErrorKind::UnexpectedByte, self.pos));
                }
                if next == b',' {
                    self.pos += 1;
                    self.skip_ws();
                    let key_pos = self.pos;
                    let key = self.parse_key()?;
                    let duplicate = match stack.last_mut() {
                        Some(SkipFrame::Object(keys)) => !keys.insert(key),
                        _ => false,
                    };
                    if duplicate {
                        return Err(DecodeError::new(ErrorKind::DuplicateKey, key_pos));
                    }
                    self.skip_ws();
                    self.expect_byte(b':')?;
                    continue 'value;
                }
                if next == b'}' {
                    self.pos += 1;
                    stack.pop();
                    continue;
                }
                return Err(DecodeError::new(ErrorKind::UnexpectedByte, self.pos));
            }
        }
    }

    fn parse_root_object(&mut self) -> Result<ParsedContent, DecodeError> {
        self.expect_byte(b'{')?;
        let mut keys: HashSet<String> = HashSet::new();
        let mut has_code = false;
        let mut has_error = false;
        let mut has_is_mult = false;
        let mut data: Option<ParsedContent> = None;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
        } else {
            loop {
                self.skip_ws();
                let key_pos = self.pos;
                let key = self.parse_key()?;
                let kind = match key.as_str() {
                    "Code" => RootKey::Code,
                    "Error" => RootKey::Error,
                    "IsMult" => RootKey::IsMult,
                    "Data" => RootKey::Data,
                    _ => RootKey::Other,
                };
                if !keys.insert(key) {
                    return Err(DecodeError::new(ErrorKind::DuplicateKey, key_pos));
                }
                self.skip_ws();
                self.expect_byte(b':')?;
                self.skip_ws();
                match kind {
                    RootKey::Code => {
                        self.parse_code_field()?;
                        has_code = true;
                    }
                    RootKey::Error => {
                        self.parse_null_field(Field::Error)?;
                        has_error = true;
                    }
                    RootKey::IsMult => {
                        self.parse_false_field()?;
                        has_is_mult = true;
                    }
                    RootKey::Data => {
                        if self.peek() != Some(b'{') {
                            return Err(DecodeError::new(
                                ErrorKind::InvalidField(Field::Data),
                                self.pos,
                            ));
                        }
                        data = Some(self.parse_data_object(2)?);
                    }
                    RootKey::Other => self.skip_value(1)?,
                }
                if !self.object_separator()? {
                    break;
                }
            }
        }
        if !has_code {
            return Err(DecodeError::new(
                ErrorKind::MissingField(Field::Code),
                self.pos,
            ));
        }
        if !has_error {
            return Err(DecodeError::new(
                ErrorKind::MissingField(Field::Error),
                self.pos,
            ));
        }
        if !has_is_mult {
            return Err(DecodeError::new(
                ErrorKind::MissingField(Field::IsMult),
                self.pos,
            ));
        }
        match data {
            Some(data) => Ok(data),
            None => Err(DecodeError::new(
                ErrorKind::MissingField(Field::Data),
                self.pos,
            )),
        }
    }

    fn parse_data_object(&mut self, depth: usize) -> Result<ParsedContent, DecodeError> {
        self.check_depth(depth)?;
        self.expect_byte(b'{')?;
        let mut keys: HashSet<String> = HashSet::new();
        let mut payload: Option<ParsedContent> = None;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
        } else {
            loop {
                self.skip_ws();
                let key_pos = self.pos;
                let key = self.parse_key()?;
                let is_data = key == "Data";
                if !keys.insert(key) {
                    return Err(DecodeError::new(ErrorKind::DuplicateKey, key_pos));
                }
                self.skip_ws();
                self.expect_byte(b':')?;
                self.skip_ws();
                if is_data {
                    if self.peek() != Some(b'{') {
                        return Err(DecodeError::new(
                            ErrorKind::InvalidField(Field::NestedData),
                            self.pos,
                        ));
                    }
                    payload = Some(self.parse_payload_object(depth + 1)?);
                } else {
                    self.skip_value(depth)?;
                }
                if !self.object_separator()? {
                    break;
                }
            }
        }
        match payload {
            Some(payload) => Ok(payload),
            None => Err(DecodeError::new(
                ErrorKind::MissingField(Field::NestedData),
                self.pos,
            )),
        }
    }

    fn parse_payload_object(&mut self, depth: usize) -> Result<ParsedContent, DecodeError> {
        self.check_depth(depth)?;
        self.expect_byte(b'{')?;
        let mut keys: HashSet<String> = HashSet::new();
        let mut content: Option<ParsedContent> = None;
        let mut has_cata_para_count = false;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
        } else {
            loop {
                self.skip_ws();
                let key_pos = self.pos;
                let key = self.parse_key()?;
                let kind = match key.as_str() {
                    "Content" => PayloadKey::Content,
                    "CataParaCount" => PayloadKey::CataParaCount,
                    _ => PayloadKey::Other,
                };
                if !keys.insert(key) {
                    return Err(DecodeError::new(ErrorKind::DuplicateKey, key_pos));
                }
                self.skip_ws();
                self.expect_byte(b':')?;
                self.skip_ws();
                match kind {
                    PayloadKey::Content => {
                        if self.peek() != Some(b'"') {
                            return Err(DecodeError::new(
                                ErrorKind::InvalidField(Field::Content),
                                self.pos,
                            ));
                        }
                        content = Some(self.parse_content_string()?);
                    }
                    PayloadKey::CataParaCount => {
                        self.parse_zero_field(Field::CataParaCount)?;
                        has_cata_para_count = true;
                    }
                    PayloadKey::Other => self.skip_value(depth)?,
                }
                if !self.object_separator()? {
                    break;
                }
            }
        }
        let Some(content) = content else {
            return Err(DecodeError::new(
                ErrorKind::MissingField(Field::Content),
                self.pos,
            ));
        };
        if !has_cata_para_count {
            return Err(DecodeError::new(
                ErrorKind::MissingField(Field::CataParaCount),
                self.pos,
            ));
        }
        Ok(content)
    }
}
