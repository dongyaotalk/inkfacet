#![forbid(unsafe_code)]
//! Bounded reading of InkFacet chapter inputs.
//!
//! `inkfacet-edition-input` is the library layer for reading the restricted
//! chapter HTML input profile and its host-side static resource policy. It
//! depends only on the workspace `inkfacet-content` chapter model plus the
//! already locked PNG/JPEG decoders and `skrifa` font parser. It accepts
//! bounded bytes plus an explicit [`InputFormat`]:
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
//! bodies. Host helpers in the same crate provide bounded local reads
//! ([`read_limited`]), validated PNG/JPEG snapshots under a controlled root
//! ([`AssetLoader`]), explicit chapter file loading
//! ([`load_chapter_file`]) and cmap-only static-font coverage preflight
//! ([`check_font_coverage`]). The separate [`recipe_io`] module provides
//! bounded offline reading and canonical writing for v1 layout-recipe JSON
//! without reusing the chapter envelope protocol or building a JSON `Value`
//! tree. The opt-in print helpers stage immutable assets and fonts, delegate
//! layout to the pinned Typst importer, then verify physical labels and text
//! bounds. They neither rasterize nor consult a system font catalog. No network;
//! filesystem access is restricted to explicitly supplied local input, asset
//! and font paths.
//!
//! ```
//! use inkfacet_edition_input::{InputFormat, decode};
//!
//! let input = br#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"<p>Hi</p>","CataParaCount":0}}}"#;
//! let decoded = decode(input, InputFormat::JsonStrict)?;
//! assert_eq!(decoded.content(), "<p>Hi</p>");
//! # Ok::<(), inkfacet_edition_input::DecodeError>(())
//! ```

mod assets;
mod envelope;
mod fonts;
mod html;
mod normalize;
mod project;
mod recipe_io;
mod source;

pub use assets::{
    AssetError, AssetErrorKind, AssetLimits, AssetLoader, AssetMetadata, AssetSnapshot,
    MAX_HTML_BYTES, Media, STAGING_ENTRY, charge_payload, encoded_payload_len, jpeg_dimensions,
    validate_jpeg, validate_png, validate_relative_image_path,
};
pub use envelope::{
    DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_JSON_DEPTH, DEFAULT_MAX_SOURCE_BYTES,
    DEFAULT_MAX_SPAN_MAP_BYTES, DecodeError, DecodedChapter, EnvelopeMetadata, ErrorKind, Field,
    InputFormat, LimitKind, Limits, NewlineWarning, decode, decode_with_limits,
};
pub use fonts::{
    DEFAULT_MAX_FONT_DIR_ENTRIES, DEFAULT_MAX_FONT_FACES, DEFAULT_MAX_FONT_FILES, FontCheckError,
    FontCheckErrorKind, FontCoverageLimits, FontCoverageReport, FontSnapshot, MissingChar,
    StagedFonts, VisibleNode, check_font_coverage, collect_document_visible_nodes,
    collect_visible_nodes,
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
pub use project::{
    ChapterFormat, CompiledChapterPrint, CompiledRecipePrint, DEFAULT_MAX_INPUT_BYTES,
    DEFAULT_MAX_RESOURCE_BYTES, LoadedChapter, MAX_DIAGNOSTICS, PrintBudgetReport,
    compile_chapter_print, compile_chapter_print_from_snapshots, compile_chapter_recipe_print,
    compile_chapter_recipe_print_from_snapshots, compile_document_recipe_print,
    compile_document_recipe_print_from_snapshots, load_chapter_file, read_limited, read_snapshot,
};
pub use recipe_io::{
    MAX_RECIPE_BYTES, MAX_RECIPE_DEPTH, MAX_RECIPE_KEYS, MAX_RECIPE_STRING_BYTES, RecipeIoError,
    RecipeIoErrorKind, RecipeIoLimits, decode_recipe, decode_recipe_with_limits,
    encode_recipe_canonical, read_recipe_bounded, read_recipe_bounded_with_limits,
    write_recipe_canonical,
};
pub use source::{MapRangeError, MapSegment, SegmentKind, SourceMap, SourceSpan};
