use crate::{
    decode,
    envelope::{DEFAULT_MAX_SOURCE_BYTES, InputFormat, NewlineWarning},
    parse_decoded_chapter,
};
use inkfacet_content::ChapterDocument;
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

/// Default cumulative source, local asset and font byte budget (64 MiB).
pub const DEFAULT_MAX_INPUT_BYTES: u64 = DEFAULT_MAX_SOURCE_BYTES as u64;
/// Default cumulative decoded image and copied font byte budget (128 MiB).
pub const DEFAULT_MAX_RESOURCE_BYTES: usize = 128 << 20;
/// Maximum ordered diagnostics printed for one category (total is still reported).
pub const MAX_DIAGNOSTICS: usize = 64;

/// Explicit chapter carrier selected by a host CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapterFormat {
    /// Raw UTF-8 restricted HTML fragment.
    ChapterHtml,
    /// Strict JSON envelope (or Content-only newline compatibility).
    ChapterJson,
}

impl ChapterFormat {
    /// Parse the exact public CLI spelling.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "chapter-html" => Ok(Self::ChapterHtml),
            "chapter-json" => Ok(Self::ChapterJson),
            _ => Err(format!(
                "--input-format must be chapter-html or chapter-json, got {value:?}"
            )),
        }
    }

    /// Canonical CLI spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChapterHtml => "chapter-html",
            Self::ChapterJson => "chapter-json",
        }
    }

    /// Resolve the explicit carrier and compatibility option to a decoder format.
    pub fn input_format(self, allow_content_newlines: bool) -> Result<InputFormat, String> {
        match self {
            Self::ChapterHtml if allow_content_newlines => Err(
                "--allow-content-newlines is only valid with --input-format chapter-json".into(),
            ),
            Self::ChapterHtml => Ok(InputFormat::HtmlFragment),
            Self::ChapterJson if allow_content_newlines => Ok(InputFormat::JsonContentNewlines),
            Self::ChapterJson => Ok(InputFormat::JsonStrict),
        }
    }
}

/// A bounded chapter input read from one local file.
pub struct LoadedChapter {
    /// Validated shared chapter document.
    pub document: ChapterDocument,
    /// Compatibility newline normalization warning, if any.
    pub warning: Option<NewlineWarning>,
    /// Raw source bytes consumed from the input budget.
    pub source_bytes: usize,
    /// Input budget left after reading the source file.
    pub remaining_input_bytes: u64,
    /// Explicit carrier chosen by the caller.
    pub format: ChapterFormat,
    /// Resolved decoder format (including Content-newline compatibility).
    pub input_format: InputFormat,
}

/// Read an entire file without ever buffering more than its declared length.
pub fn read_snapshot(reader: impl Read, length: u64) -> io::Result<Vec<u8>> {
    let limit = length
        .checked_add(1)
        .ok_or_else(|| io::Error::other("file length overflow"))?;
    let mut bytes = Vec::new();
    reader.take(limit).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(io::Error::other("file length changed while reading"));
    }
    Ok(bytes)
}

/// Charge and read one stable regular local file against `--max-input-bytes`.
///
/// Symlinks and non-regular entries are rejected. The metadata check happens
/// before opening and the opened length is compared before the bounded read;
/// this assumes the trusted local tree is not changed concurrently.
pub fn read_limited(path: &Path, display: &str, remaining: &mut u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{display}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{display}: not a regular file"));
    }
    let length = meta.len();
    if length > *remaining {
        return Err(format!(
            "{display}: {length} bytes exceed --max-input-bytes ({} remaining)",
            *remaining
        ));
    }
    let file = fs::File::open(path).map_err(|e| format!("{display}: {e}"))?;
    let opened = file.metadata().map_err(|e| format!("{display}: {e}"))?;
    if !opened.is_file() || opened.len() != length {
        return Err(format!("{display}: file changed before reading"));
    }
    let bytes = read_snapshot(file, length).map_err(|e| format!("{display}: {e}"))?;
    *remaining -= length;
    Ok(bytes)
}

/// Read and validate one chapter file under the shared input budget.
pub fn load_chapter_file(
    input: &Path,
    format: ChapterFormat,
    allow_content_newlines: bool,
    max_input_bytes: u64,
) -> Result<LoadedChapter, String> {
    let input_format = format.input_format(allow_content_newlines)?;
    let mut remaining = max_input_bytes;
    let display = format!("input {}", input.display());
    let bytes = read_limited(input, &display, &mut remaining)?;
    let decoded =
        decode(&bytes, input_format).map_err(|e| format!("content {}: {e}", input.display()))?;
    let warning = decoded.newline_warning();
    let document =
        parse_decoded_chapter(&decoded).map_err(|e| format!("content {}: {e}", input.display()))?;
    Ok(LoadedChapter {
        document,
        warning,
        source_bytes: bytes.len(),
        remaining_input_bytes: remaining,
        format,
        input_format,
    })
}
