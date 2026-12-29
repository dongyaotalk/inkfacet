#![forbid(unsafe_code)]
//! Bounded reading of InkFacet chapter inputs.
//!
//! `inkfacet-edition-input` is the library layer for reading the restricted
//! chapter HTML input profile. It has no external third-party dependencies; its
//! only production dependency is the workspace `inkfacet-content` chapter
//! model. It accepts bounded bytes plus an explicit [`InputFormat`]:
//!
//! * [`InputFormat::JsonStrict`] reads one strict UTF-8 JSON envelope.
//! * [`InputFormat::JsonContentNewlines`] additionally accepts raw LF or CRLF
//!   only inside the `Data.Data.Content` string, normalizes each to LF, keeps
//!   the raw offsets in the [`SourceMap`] and returns a [`NewlineWarning`]
//!   with the count and first interval.
//! * [`InputFormat::HtmlFragment`] reads a raw UTF-8 HTML fragment with an
//!   identity map. It is a separate explicit input and is never guessed from a
//!   file suffix or content.
//!
//! Decoding is bounded by [`Limits`]: source bytes, decoded content bytes,
//! span map bytes and JSON nesting depth are checked before growth. The
//! restricted HTML reader (`html.rs`) tokenizes decoded content without
//! executing or repairing browser markup, then validates the documented
//! chapter grammar under [`HtmlLimits`] before constructing a shared
//! [`inkfacet_content::ChapterDocument`]. Text entities are decoded once with
//! a variable-length logical mapping in [`NormalizedText`]. Errors are typed
//! and report decoded HTML and raw-input byte spans without echoing input
//! bodies. No filesystem, network, layout or rendering work happens in this
//! crate.
//!
//! ```
//! use inkfacet_edition_input::{InputFormat, decode};
//!
//! let input = br#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"<p>Hi</p>","CataParaCount":0}}}"#;
//! let decoded = decode(input, InputFormat::JsonStrict)?;
//! assert_eq!(decoded.content(), "<p>Hi</p>");
//! # Ok::<(), inkfacet_edition_input::DecodeError>(())
//! ```

mod envelope;
mod html;
mod normalize;
mod source;

pub use envelope::{
    DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_JSON_DEPTH, DEFAULT_MAX_SOURCE_BYTES,
    DEFAULT_MAX_SPAN_MAP_BYTES, DecodeError, DecodedChapter, EnvelopeMetadata, ErrorKind, Field,
    InputFormat, LimitKind, Limits, NewlineWarning, decode, decode_with_limits,
};
pub use html::{
    ChapterImportError, DEFAULT_MAX_CHAPTER_IMAGE_REFERENCES, DEFAULT_MAX_CHAPTER_KEY_BYTES,
    DEFAULT_MAX_CHAPTER_PARTS_PER_GROUP, DEFAULT_MAX_HTML_ATTRIBUTE_BYTES,
    DEFAULT_MAX_HTML_ATTRIBUTES_PER_ELEMENT, DEFAULT_MAX_HTML_DEPTH, DEFAULT_MAX_HTML_TEXT_BYTES,
    DEFAULT_MAX_HTML_TOKENS, HtmlError, HtmlErrorKind, HtmlLimitKind, HtmlLimits, parse_chapter,
    parse_chapter_with_limits, parse_decoded_chapter, parse_decoded_chapter_with_limits,
};
pub use normalize::{
    LogicalRange, NormalizeError, NormalizeErrorKind, NormalizedText, TextSegment, TextSegmentKind,
    normalize_text,
};
pub use source::{MapRangeError, MapSegment, SegmentKind, SourceMap, SourceSpan};
