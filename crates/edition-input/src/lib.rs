#![forbid(unsafe_code)]
//! Bounded reading of InkFacet chapter inputs.
//!
//! `inkfacet-edition-input` is the dependency-free library layer for the
//! chapter HTML input profile. It accepts bounded bytes plus an explicit
//! [`InputFormat`]:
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
//! span map bytes and JSON nesting depth are checked before growth. Errors are
//! typed and report a byte offset without echoing input bodies. No filesystem,
//! network, layout or HTML structure parsing happens in this crate.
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
mod source;

pub use envelope::{
    DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_JSON_DEPTH, DEFAULT_MAX_SOURCE_BYTES,
    DEFAULT_MAX_SPAN_MAP_BYTES, DecodeError, DecodedChapter, EnvelopeMetadata, ErrorKind, Field,
    InputFormat, LimitKind, Limits, NewlineWarning, decode, decode_with_limits,
};
pub use source::{MapRangeError, MapSegment, SegmentKind, SourceMap, SourceSpan};
