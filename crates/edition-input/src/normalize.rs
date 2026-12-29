//! Single-pass HTML character-reference decoding and logical text mapping.
//!
//! The restricted chapter profile decodes text entities exactly once. Entity
//! references shrink to one Unicode scalar while literal bytes stay unchanged,
//! so decoded HTML spans and visible logical byte ranges need an explicit
//! variable-length mapping rather than an assumed one-to-one offset.

use std::fmt;

use crate::source::SourceSpan;

/// A UTF-8 byte range inside one normalized logical text string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogicalRange {
    start: usize,
    end: usize,
}

impl LogicalRange {
    /// Construct a half-open range when `start <= end`.
    pub const fn new(start: usize, end: usize) -> Option<Self> {
        if start <= end {
            Some(Self { start, end })
        } else {
            None
        }
    }

    /// Inclusive start byte offset.
    pub const fn start(&self) -> usize {
        self.start
    }

    /// Exclusive end byte offset.
    pub const fn end(&self) -> usize {
        self.end
    }

    /// Number of logical text bytes.
    pub const fn len(&self) -> usize {
        self.end - self.start
    }

    /// Whether the range contains no bytes.
    pub const fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// How one logical text segment was produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSegmentKind {
    /// Literal UTF-8 bytes copied one-to-one from the decoded HTML fragment.
    Literal,
    /// One complete character reference decoded to one scalar value.
    Entity,
}

/// One contiguous decoded-HTML-to-logical-text mapping segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSegment {
    html: SourceSpan,
    logical: LogicalRange,
    kind: TextSegmentKind,
}

impl TextSegment {
    /// Byte range in the decoded HTML fragment.
    pub const fn html(&self) -> SourceSpan {
        self.html
    }

    /// Corresponding byte range in [`NormalizedText::text`].
    pub const fn logical(&self) -> LogicalRange {
        self.logical
    }

    /// Whether this segment is literal text or one decoded entity.
    pub const fn kind(&self) -> TextSegmentKind {
        self.kind
    }
}

/// Why restricted text normalization rejected a fragment slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NormalizeErrorKind {
    /// A raw control character other than CR, LF or tab appeared in text.
    RawControlCharacter,
    /// A character reference had no terminating semicolon.
    UnclosedEntity,
    /// `&;` has no reference name or numeric value.
    EmptyEntity,
    /// A named reference is not one of the five predefined entities.
    UnknownNamedEntity,
    /// A numeric reference has no digits, non-decimal digits or overflow.
    InvalidNumericEntity,
    /// A numeric reference is not a valid, permitted Unicode scalar value.
    InvalidCodePoint,
    /// The source span cannot be represented as half-open byte offsets.
    SpanOverflow,
}

impl fmt::Display for NormalizeErrorKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::RawControlCharacter => "raw control character in text",
            Self::UnclosedEntity => "character reference has no semicolon",
            Self::EmptyEntity => "empty character reference",
            Self::UnknownNamedEntity => "unknown named character reference",
            Self::InvalidNumericEntity => "invalid numeric character reference",
            Self::InvalidCodePoint => "invalid Unicode scalar in character reference",
            Self::SpanOverflow => "text source span overflows byte offsets",
        })
    }
}

/// A text normalization failure tied to decoded HTML bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NormalizeError {
    kind: NormalizeErrorKind,
    span: SourceSpan,
}

impl NormalizeError {
    /// Typed reason.
    pub const fn kind(&self) -> NormalizeErrorKind {
        self.kind
    }

    /// Exact decoded HTML byte range that failed.
    pub const fn span(&self) -> SourceSpan {
        self.span
    }
}

impl fmt::Display for NormalizeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} in HTML bytes {}..{}",
            self.kind,
            self.span.start(),
            self.span.end()
        )
    }
}

impl std::error::Error for NormalizeError {}

/// Decoded visible text plus explicit variable-length source mappings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedText {
    text: String,
    segments: Vec<TextSegment>,
}

impl NormalizedText {
    /// Decoded logical text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Decoded logical text as a string slice.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Logical text length in UTF-8 bytes.
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Whether this normalized text is empty.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Ordered decoded-HTML-to-logical mapping segments.
    pub fn segments(&self) -> &[TextSegment] {
        &self.segments
    }

    /// Map a non-empty decoded HTML range to its exact logical byte range.
    ///
    /// Literal ranges may split at any byte boundary. A character reference
    /// must be covered as a whole because its decoded UTF-8 scalar has a
    /// different length; partial coverage returns `None`.
    pub fn logical_range_for_html(&self, html: SourceSpan) -> Option<LogicalRange> {
        if html.is_empty() {
            return None;
        }
        if html.start() > html.end() {
            return None;
        }
        let mut logical_start: Option<usize> = None;
        let mut logical_end = 0usize;
        let mut covered_until = html.start();
        for segment in &self.segments {
            let segment_html = segment.html;
            if segment_html.end() <= html.start() {
                continue;
            }
            if segment_html.start() >= html.end() {
                break;
            }
            let overlap_start = html.start().max(segment_html.start());
            let overlap_end = html.end().min(segment_html.end());
            if covered_until != overlap_start {
                return None;
            }
            let (next_start, next_end) = match segment.kind {
                TextSegmentKind::Literal => {
                    let offset_start = overlap_start - segment_html.start();
                    let offset_end = overlap_end - segment_html.start();
                    (
                        segment.logical.start + offset_start,
                        segment.logical.start + offset_end,
                    )
                }
                TextSegmentKind::Entity => {
                    if overlap_start != segment_html.start() || overlap_end != segment_html.end() {
                        return None;
                    }
                    (segment.logical.start, segment.logical.end)
                }
            };
            if logical_start.is_none() {
                logical_start = Some(next_start);
            }
            logical_end = next_end;
            covered_until = overlap_end;
            if covered_until >= html.end() {
                break;
            }
        }
        if covered_until != html.end() {
            return None;
        }
        logical_start.and_then(|start| LogicalRange::new(start, logical_end))
    }

    /// Map a non-empty logical byte range back to its exact decoded HTML span.
    ///
    /// Literal ranges may split at any byte boundary. A character reference
    /// must be covered as a whole decoded scalar; partial coverage returns
    /// `None`.
    pub fn html_span_for_logical(&self, logical: LogicalRange) -> Option<SourceSpan> {
        if logical.is_empty() || logical.start > logical.end {
            return None;
        }
        let mut html_start: Option<usize> = None;
        let mut html_end = 0usize;
        let mut covered_until = logical.start;
        for segment in &self.segments {
            let segment_logical = segment.logical;
            if segment_logical.end() <= logical.start {
                continue;
            }
            if segment_logical.start >= logical.end {
                break;
            }
            let overlap_start = logical.start.max(segment_logical.start);
            let overlap_end = logical.end.min(segment_logical.end);
            if covered_until != overlap_start {
                return None;
            }
            let (next_start, next_end) = match segment.kind {
                TextSegmentKind::Literal => {
                    let offset_start = overlap_start - segment_logical.start;
                    let offset_end = overlap_end - segment_logical.start;
                    (
                        segment.html.start() + offset_start,
                        segment.html.start() + offset_end,
                    )
                }
                TextSegmentKind::Entity => {
                    if overlap_start != segment_logical.start || overlap_end != segment_logical.end
                    {
                        return None;
                    }
                    (segment.html.start(), segment.html.end())
                }
            };
            if html_start.is_none() {
                html_start = Some(next_start);
            }
            html_end = next_end;
            covered_until = overlap_end;
            if covered_until >= logical.end {
                break;
            }
        }
        if covered_until != logical.end {
            return None;
        }
        html_start.and_then(|start| SourceSpan::new(start, html_end))
    }
}

fn disallowed_control(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
}

/// Decode predefined and numeric character references exactly once.
///
/// `source_start` is the absolute byte offset of `raw` in the decoded HTML
/// fragment. Every returned segment preserves the exact encoded HTML span and
/// its decoded logical range.
pub fn normalize_text(raw: &str, source_start: usize) -> Result<NormalizedText, NormalizeError> {
    source_start
        .checked_add(raw.len())
        .ok_or_else(|| NormalizeError {
            kind: NormalizeErrorKind::SpanOverflow,
            span: SourceSpan::new(source_start, source_start).expect("valid point span"),
        })?;
    let error = |kind: NormalizeErrorKind, start: usize, end: usize| NormalizeError {
        kind,
        span: SourceSpan::new(source_start + start, source_start + end).expect("ordered offsets"),
    };
    for (index, character) in raw.char_indices() {
        if disallowed_control(character) {
            return Err(error(
                NormalizeErrorKind::RawControlCharacter,
                index,
                index + character.len_utf8(),
            ));
        }
    }

    let bytes = raw.as_bytes();
    let mut text = String::with_capacity(raw.len());
    let mut segments = Vec::new();
    let mut literal_start = 0usize;
    let mut position = 0usize;

    while position < bytes.len() {
        if bytes[position] != b'&' {
            position += 1;
            continue;
        }
        push_literal(
            &mut text,
            &mut segments,
            raw,
            source_start,
            literal_start,
            position,
        );
        let Some(relative) = raw[position + 1..].find(';') else {
            return Err(error(
                NormalizeErrorKind::UnclosedEntity,
                position,
                raw.len(),
            ));
        };
        let semicolon = position + 1 + relative;
        let body = &raw[position + 1..semicolon];
        if body.is_empty() {
            return Err(error(
                NormalizeErrorKind::EmptyEntity,
                position,
                semicolon + 1,
            ));
        }
        let decoded = if let Some(numeric) = body.strip_prefix('#') {
            let (digits, radix) = if let Some(hex) = numeric.strip_prefix('x') {
                (hex, 16)
            } else if let Some(hex) = numeric.strip_prefix('X') {
                (hex, 16)
            } else {
                (numeric, 10)
            };
            if digits.is_empty() {
                return Err(error(
                    NormalizeErrorKind::InvalidNumericEntity,
                    position,
                    semicolon + 1,
                ));
            }
            let mut value: u32 = 0;
            for byte in digits.bytes() {
                let digit = match byte {
                    b'0'..=b'9' => u32::from(byte - b'0'),
                    b'a'..=b'f' if radix == 16 => u32::from(byte - b'a') + 10,
                    b'A'..=b'F' if radix == 16 => u32::from(byte - b'A') + 10,
                    _ => {
                        return Err(error(
                            NormalizeErrorKind::InvalidNumericEntity,
                            position,
                            semicolon + 1,
                        ));
                    }
                };
                value = value
                    .checked_mul(radix)
                    .and_then(|value| value.checked_add(digit))
                    .ok_or_else(|| {
                        error(
                            NormalizeErrorKind::InvalidNumericEntity,
                            position,
                            semicolon + 1,
                        )
                    })?;
            }
            let character = char::from_u32(value).ok_or_else(|| {
                error(
                    NormalizeErrorKind::InvalidCodePoint,
                    position,
                    semicolon + 1,
                )
            })?;
            if disallowed_control(character) {
                return Err(error(
                    NormalizeErrorKind::InvalidCodePoint,
                    position,
                    semicolon + 1,
                ));
            }
            character
        } else {
            match body {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    return Err(error(
                        NormalizeErrorKind::UnknownNamedEntity,
                        position,
                        semicolon + 1,
                    ));
                }
            }
        };
        let logical_start = text.len();
        text.push(decoded);
        segments.push(TextSegment {
            html: SourceSpan::new(source_start + position, source_start + semicolon + 1)
                .expect("entity span"),
            logical: LogicalRange::new(logical_start, text.len()).expect("logical span"),
            kind: TextSegmentKind::Entity,
        });
        position = semicolon + 1;
        literal_start = position;
    }
    push_literal(
        &mut text,
        &mut segments,
        raw,
        source_start,
        literal_start,
        raw.len(),
    );
    Ok(NormalizedText { text, segments })
}

fn push_literal(
    text: &mut String,
    segments: &mut Vec<TextSegment>,
    raw: &str,
    source_start: usize,
    start: usize,
    end: usize,
) {
    if start >= end {
        return;
    }
    let logical_start = text.len();
    text.push_str(&raw[start..end]);
    segments.push(TextSegment {
        html: SourceSpan::new(source_start + start, source_start + end).expect("literal span"),
        logical: LogicalRange::new(logical_start, text.len()).expect("logical span"),
        kind: TextSegmentKind::Literal,
    });
}
