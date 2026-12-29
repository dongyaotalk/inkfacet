use crate::project::read_limited;
use inkfacet_content::ImagePath;
use std::{
    collections::HashMap,
    fmt, fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
};

/// Maximum Base64 HTML payload bytes for all embedded image occurrences.
pub const MAX_HTML_BYTES: usize = 128 << 20;
/// Temporary staged Typst entry name. Image paths conflicting by ASCII case are rejected.
pub const STAGING_ENTRY: &str = "edition.typ";

/// A classified asset failure with a display message compatible with the CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetError {
    kind: AssetErrorKind,
    message: String,
}

/// Stable classification for one asset failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetErrorKind {
    Root,
    UnsafePath,
    ReservedEntry,
    CaseConflict,
    UnsupportedMedia,
    Missing,
    Symlink,
    NotRegular,
    EscapesRoot,
    InputLimit,
    ResourceLimit,
    HtmlLimit,
    InvalidMedia,
    Io,
}

impl AssetError {
    fn new(kind: AssetErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> AssetErrorKind {
        self.kind
    }

    pub fn is_missing(&self) -> bool {
        self.kind == AssetErrorKind::Missing
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for AssetError {}

/// Validated image media type selected from the path suffix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Png,
    Jpeg,
}

impl Media {
    /// Validate a `.png`, `.jpg` or `.jpeg` suffix case-insensitively.
    pub fn from_path(path: &str) -> Result<Self, AssetError> {
        let suffix = path.rsplit('.').next().unwrap_or_default();
        if suffix.eq_ignore_ascii_case("png") {
            Ok(Self::Png)
        } else if suffix.eq_ignore_ascii_case("jpg") || suffix.eq_ignore_ascii_case("jpeg") {
            Ok(Self::Jpeg)
        } else {
            Err(AssetError::new(
                AssetErrorKind::UnsupportedMedia,
                format!("figure image {path:?}: expected a .png, .jpg or .jpeg file"),
            ))
        }
    }

    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

/// Dimensions and media type validated from one immutable snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetMetadata {
    pub media: Media,
    pub width: u32,
    pub height: u32,
}

/// One validated snapshot shared by repeated references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetSnapshot {
    path: ImagePath,
    metadata: AssetMetadata,
    bytes: Vec<u8>,
}

impl AssetSnapshot {
    pub fn path(&self) -> &ImagePath {
        &self.path
    }

    pub const fn metadata(&self) -> AssetMetadata {
        self.metadata
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Input, resource and fixed HTML payload budgets shared by edition and inspect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetLimits {
    pub max_input_bytes: u64,
    pub max_resource_bytes: usize,
    pub max_html_bytes: usize,
}

impl Default for AssetLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: crate::DEFAULT_MAX_INPUT_BYTES,
            max_resource_bytes: crate::DEFAULT_MAX_RESOURCE_BYTES,
            max_html_bytes: MAX_HTML_BYTES,
        }
    }
}

/// Validate a relative image path before any filesystem access.
///
/// Rejects absolute or URL/protocol-relative paths, backslashes, percent
/// escapes, empty components, dot segments, hidden/dot-ended segments and
/// characters outside the restricted `[A-Za-z0-9._/-]` ASCII set.
pub fn validate_relative_image_path(relative: &str) -> Result<Vec<&str>, AssetError> {
    let unsafe_path = || {
        AssetError::new(
            AssetErrorKind::UnsafePath,
            format!("figure image {relative:?} escapes source root"),
        )
    };
    if relative.is_empty()
        || relative.starts_with('/')
        || relative.contains('\\')
        || relative.contains(':')
        || relative.contains('%')
        || relative.contains('\0')
    {
        return Err(unsafe_path());
    }
    let mut components = Vec::new();
    for part in relative.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.starts_with('.')
            || part.ends_with('.')
            || !part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        {
            return Err(unsafe_path());
        }
        components.push(part);
    }
    if components.is_empty() {
        return Err(unsafe_path());
    }
    Ok(components)
}

/// Read one validated image snapshot once and share it across carriers.
pub struct AssetLoader {
    canonical_root: PathBuf,
    remaining_input_bytes: u64,
    remaining_resource_bytes: usize,
    remaining_html_bytes: usize,
    snapshots: HashMap<ImagePath, AssetSnapshot>,
    lowercase_paths: HashMap<String, ImagePath>,
    failures: HashMap<ImagePath, AssetError>,
}

impl AssetLoader {
    /// Create a loader rooted at one canonical trusted local directory.
    pub fn new(root: &Path, limits: AssetLimits) -> Result<Self, AssetError> {
        let canonical_root = fs::canonicalize(root).map_err(|error| {
            AssetError::new(
                AssetErrorKind::Root,
                format!("input directory {}: {error}", root.display()),
            )
        })?;
        let metadata = fs::metadata(&canonical_root).map_err(|error| {
            AssetError::new(
                AssetErrorKind::Root,
                format!("input directory {}: {error}", root.display()),
            )
        })?;
        if !metadata.is_dir() {
            return Err(AssetError::new(
                AssetErrorKind::Root,
                format!("input directory {}: not a directory", root.display()),
            ));
        }
        Ok(Self {
            canonical_root,
            remaining_input_bytes: limits.max_input_bytes,
            remaining_resource_bytes: limits.max_resource_bytes,
            remaining_html_bytes: limits.max_html_bytes,
            snapshots: HashMap::new(),
            lowercase_paths: HashMap::new(),
            failures: HashMap::new(),
        })
    }

    pub const fn remaining_input_bytes(&self) -> u64 {
        self.remaining_input_bytes
    }

    pub const fn remaining_resource_bytes(&self) -> usize {
        self.remaining_resource_bytes
    }

    pub const fn remaining_html_bytes(&self) -> usize {
        self.remaining_html_bytes
    }

    pub fn snapshot(&self, path: &ImagePath) -> Option<&AssetSnapshot> {
        self.snapshots.get(path)
    }

    pub fn snapshots(&self) -> &HashMap<ImagePath, AssetSnapshot> {
        &self.snapshots
    }

    pub fn into_snapshots(self) -> HashMap<ImagePath, AssetSnapshot> {
        self.snapshots
    }

    /// Consume into the legacy path-to-byte snapshot map.
    pub fn into_asset_bytes(self) -> HashMap<ImagePath, Vec<u8>> {
        self.snapshots
            .into_iter()
            .map(|(path, snapshot)| (path, snapshot.into_bytes()))
            .collect()
    }

    /// Resolve one reference. Repeated references reuse the same bytes,
    /// resource charge and input read, but each occurrence charges Base64 HTML bytes.
    pub fn resolve_reference(&mut self, path: &ImagePath) -> Result<AssetMetadata, AssetError> {
        if let Some(snapshot) = self.snapshots.get(path) {
            let metadata = snapshot.metadata;
            let length = snapshot.bytes.len();
            charge_payload(length, &mut self.remaining_html_bytes)
                .map_err(|message| AssetError::new(AssetErrorKind::HtmlLimit, message))?;
            return Ok(metadata);
        }
        if let Some(error) = self.failures.get(path) {
            return Err(error.clone());
        }
        let result = self.load_unique(path);
        match result {
            Ok(metadata) => Ok(metadata),
            Err(error) => {
                self.failures.insert(path.clone(), error.clone());
                Err(error)
            }
        }
    }

    fn load_unique(&mut self, path: &ImagePath) -> Result<AssetMetadata, AssetError> {
        let relative = path.as_str();
        let components = validate_relative_image_path(relative)?;
        let lower = relative.to_ascii_lowercase();
        if let Some(existing) = self.lowercase_paths.get(&lower)
            && existing != path
        {
            return Err(AssetError::new(
                AssetErrorKind::CaseConflict,
                format!(
                    "figure image {relative:?} conflicts by case with {:?}",
                    existing.as_str()
                ),
            ));
        }
        if lower == STAGING_ENTRY || lower.starts_with(&format!("{STAGING_ENTRY}/")) {
            return Err(AssetError::new(
                AssetErrorKind::ReservedEntry,
                format!("figure image {relative:?} conflicts with the temporary build entry"),
            ));
        }
        let media = Media::from_path(relative)?;
        self.lowercase_paths.insert(lower, path.clone());

        let mut prefix = self.canonical_root.clone();
        let last = components.len() - 1;
        for (index, part) in components.into_iter().enumerate() {
            let parent = prefix.clone();
            prefix.push(part);
            let meta = fs::symlink_metadata(&prefix).map_err(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    AssetError::new(
                        AssetErrorKind::Missing,
                        format!("figure image {relative:?}: {error}"),
                    )
                } else {
                    AssetError::new(
                        AssetErrorKind::Io,
                        format!("figure image {relative:?}: {error}"),
                    )
                }
            })?;
            if meta.file_type().is_symlink() {
                return Err(AssetError::new(
                    AssetErrorKind::Symlink,
                    format!("figure image {relative:?} uses a symlink"),
                ));
            }
            verify_exact_entry_case(&parent, part, relative)?;
            if index == last && !meta.is_file() {
                return Err(AssetError::new(
                    AssetErrorKind::NotRegular,
                    format!("figure image {relative:?} is not a regular file"),
                ));
            }
            if index != last && !meta.is_dir() {
                return Err(AssetError::new(
                    AssetErrorKind::NotRegular,
                    format!("figure image {relative:?}: a parent is not a directory"),
                ));
            }
        }
        let canonical = fs::canonicalize(&prefix).map_err(|error| {
            AssetError::new(
                AssetErrorKind::Io,
                format!("figure image {relative:?}: {error}"),
            )
        })?;
        if !canonical.starts_with(&self.canonical_root) {
            return Err(AssetError::new(
                AssetErrorKind::EscapesRoot,
                format!("figure image {relative:?} escapes source root"),
            ));
        }
        let display = format!("figure image {relative:?}");
        let bytes = read_limited(&canonical, &display, &mut self.remaining_input_bytes).map_err(
            |message| {
                let kind = if message.contains("--max-input-bytes") {
                    AssetErrorKind::InputLimit
                } else {
                    AssetErrorKind::Io
                };
                AssetError::new(kind, message)
            },
        )?;
        charge_payload(bytes.len(), &mut self.remaining_html_bytes)
            .map_err(|message| AssetError::new(AssetErrorKind::HtmlLimit, message))?;
        let (width, height) = match media {
            Media::Png => validate_png(&bytes, &mut self.remaining_resource_bytes),
            Media::Jpeg => validate_jpeg(&bytes, &mut self.remaining_resource_bytes),
        }
        .map_err(|message| {
            let kind = if message.contains("--max-resource-bytes") {
                AssetErrorKind::ResourceLimit
            } else {
                AssetErrorKind::InvalidMedia
            };
            AssetError::new(kind, format!("figure image {relative:?}: {message}"))
        })?;
        let metadata = AssetMetadata {
            media,
            width,
            height,
        };
        self.snapshots.insert(
            path.clone(),
            AssetSnapshot {
                path: path.clone(),
                metadata,
                bytes,
            },
        );
        Ok(metadata)
    }
}

fn verify_exact_entry_case(
    parent: &Path,
    expected: &str,
    relative: &str,
) -> Result<(), AssetError> {
    let entries = fs::read_dir(parent).map_err(|error| {
        AssetError::new(
            AssetErrorKind::Io,
            format!("figure image {relative:?}: {error}"),
        )
    })?;
    let mut folded_match = false;
    for entry in entries {
        let entry = entry.map_err(|error| {
            AssetError::new(
                AssetErrorKind::Io,
                format!("figure image {relative:?}: {error}"),
            )
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name == expected {
            return Ok(());
        }
        if name.eq_ignore_ascii_case(expected) {
            folded_match = true;
        }
    }
    if folded_match {
        Err(AssetError::new(
            AssetErrorKind::CaseConflict,
            format!("figure image {relative:?} conflicts by case with the local file name"),
        ))
    } else {
        Err(AssetError::new(
            AssetErrorKind::Io,
            format!("figure image {relative:?}: entry changed before reading"),
        ))
    }
}

// Reject unsupported chunks even when a decoder would ignore malformed
// ancillary data. Step over chunk bodies so payload bytes cannot match tags.
fn check_chunks(bytes: &[u8]) -> Result<(), &'static str> {
    let mut rest = bytes
        .strip_prefix(b"\x89PNG\r\n\x1a\n")
        .ok_or("invalid PNG signature")?;
    while let Some((header, tail)) = rest.split_first_chunk::<8>() {
        let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        rest = tail
            .get(size.checked_add(4).ok_or("PNG chunk overflow")?..)
            .ok_or("truncated PNG chunk")?;
        match &header[4..] {
            b"acTL" | b"fcTL" | b"fdAT" => return Err("unsupported animated PNG"),
            b"iCCP" => return Err("unsupported PNG color profile"),
            b"IEND" if size == 0 && rest.is_empty() => return Ok(()),
            b"IEND" => return Err("invalid PNG end or trailing data"),
            _ => {}
        }
    }
    Err("missing PNG end")
}

/// Validate one static, unprofiled PNG and charge its RGBA buffer before decoding.
pub fn validate_png(bytes: &[u8], remaining: &mut usize) -> Result<(u32, u32), String> {
    check_chunks(bytes)?;
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    let mut decoder = png::Decoder::new_with_options(Cursor::new(bytes), options);
    decoder.set_transformations(png::Transformations::EXPAND);
    let invalid = |e| format!("invalid PNG: {e}");
    let header = decoder.read_header_info().map_err(invalid)?;
    let width = header.width;
    let height = header.height;
    let charge = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("PNG resource bytes overflow")?;
    *remaining = remaining
        .checked_sub(charge)
        .ok_or("PNG resource bytes exceed --max-resource-bytes")?;
    let mut reader = decoder.read_info().map_err(invalid)?;
    while reader.next_row().map_err(invalid)?.is_some() {}
    reader.finish().map_err(invalid)?;
    Ok((width, height))
}

/// Validate one static JPEG envelope and charge its RGBA buffer before decoding.
pub fn validate_jpeg(bytes: &[u8], remaining: &mut usize) -> Result<(u32, u32), String> {
    let (w, h) = jpeg_dimensions(bytes)?;
    let charge = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("JPEG resource bytes overflow")?;
    *remaining = remaining
        .checked_sub(charge)
        .ok_or("JPEG resource bytes exceed --max-resource-bytes")?;
    // Decode even an asset not on the chosen physical page. No pixels from
    // this validation pass are cached; Typst owns orientation and paper pixels.
    let options = zune_core::options::DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(w as usize)
        .set_max_height(h as usize);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
        zune_core::bytestream::ZCursor::new(bytes),
        options,
    );
    decoder.decode().map_err(|e| format!("invalid JPEG: {e}"))?;
    Ok((w, h))
}

/// Base64 padded encoded byte length without allocating or using a codec table.
pub fn encoded_payload_len(length: usize) -> Option<usize> {
    length.checked_add(2)?.checked_div(3)?.checked_mul(4)
}

/// Charge one image occurrence's padded Base64 HTML payload before allocation.
pub fn charge_payload(length: usize, remaining: &mut usize) -> Result<(), String> {
    let size = encoded_payload_len(length)
        .ok_or_else(|| format!("embedded images exceed HTML limit of {MAX_HTML_BYTES} bytes"))?;
    let next = remaining
        .checked_sub(size)
        .ok_or_else(|| format!("embedded images exceed HTML limit of {MAX_HTML_BYTES} bytes"))?;
    *remaining = next;
    Ok(())
}

/// Bounded raw-marker and color-space policy for static JPEG snapshots.
///
/// Kept here for the shared host snapshot validator and EPUB resource callback;
/// the Typst importer retains its equivalent marker policy for compilation.
pub fn jpeg_dimensions(bytes: &[u8]) -> Result<(u32, u32), &'static str> {
    let mut rest = bytes
        .strip_prefix(&[0xff, 0xd8])
        .ok_or("invalid JPEG signature")?;
    let mut frame = None;
    let mut component_ids = [0; 3];
    let mut count = 0;
    let mut saw_scan = false;
    let mut scan_has_data = false;
    let mut progressive = false;
    let mut dc_components = 0u8;
    let mut entropy = false;
    let mut adobe_transform = None;
    let mut jfif = false;
    loop {
        if entropy {
            let i = rest
                .iter()
                .position(|&b| b == 0xff)
                .ok_or("truncated JPEG scan")?;
            scan_has_data |= i > 0;
            rest = &rest[i..];
        }
        if rest.first() != Some(&0xff) {
            return Err("missing JPEG marker");
        }
        while rest.first() == Some(&0xff) {
            rest = &rest[1..];
        }
        let (&tag, tail) = rest.split_first().ok_or("truncated JPEG marker")?;
        rest = tail;
        match tag {
            0 if entropy => {
                scan_has_data = true;
                continue;
            }
            0xd0..=0xd7 if entropy => continue,
            _ if entropy && !scan_has_data => return Err("empty JPEG entropy scan"),
            0xd9 if saw_scan && dc_components == (1 << count) - 1 && rest.is_empty() => {
                return frame.ok_or("missing JPEG frame");
            }
            // Standalone markers must not be interpreted as length fields.
            0 | 1 | 0xd0..=0xd9 => {
                return Err("unexpected standalone JPEG marker or trailing data");
            }
            _ => {}
        }
        entropy = false;
        let (len, tail) = rest
            .split_first_chunk::<2>()
            .ok_or("truncated JPEG segment")?;
        let n = usize::from(u16::from_be_bytes(*len))
            .checked_sub(2)
            .ok_or("invalid JPEG segment length")?;
        let (data, next) = tail.split_at_checked(n).ok_or("truncated JPEG segment")?;
        rest = next;
        match tag {
            0xc0 | 0xc2 => {
                let h = data.get(..6).ok_or("truncated JPEG frame")?;
                count = usize::from(h[5]);
                let height = u16::from_be_bytes([h[1], h[2]]);
                let width = u16::from_be_bytes([h[3], h[4]]);
                if frame.is_some()
                    || h[0] != 8
                    || width == 0
                    || height == 0
                    || !matches!(count, 1 | 3)
                    || data.len() != 6 + 3 * count
                {
                    return Err("unsupported JPEG frame or component count");
                }
                for (i, c) in data[6..].as_chunks::<3>().0.iter().enumerate() {
                    if component_ids[..i].contains(&c[0])
                        || !(1..=4).contains(&(c[1] >> 4))
                        || !(1..=4).contains(&(c[1] & 15))
                        || c[2] > 3
                    {
                        return Err("invalid JPEG frame component");
                    }
                    component_ids[i] = c[0];
                }
                progressive = tag == 0xc2;
                frame = Some((u32::from(width), u32::from(height)));
            }
            0xda => {
                let ns = usize::from(*data.first().ok_or("empty JPEG scan")?);
                if frame.is_none() || ns == 0 || ns > count || data.len() != 4 + 2 * ns {
                    return Err("invalid JPEG scan header");
                }
                let mut seen = 0u8;
                for c in data[1..1 + 2 * ns].as_chunks::<2>().0 {
                    let i = component_ids[..count]
                        .iter()
                        .position(|v| *v == c[0])
                        .ok_or("unknown JPEG scan component")?;
                    if seen & (1 << i) != 0 || c[1] >> 4 > 3 || c[1] & 15 > 3 {
                        return Err("invalid JPEG scan component");
                    }
                    seen |= 1 << i;
                }
                // Do not guess an unspecified three-channel color space from the
                // number of channels alone. JFIF/Adobe and the two common ID
                // conventions are affirmative evidence; reject conflicting tags.
                if count == 3 {
                    let rgb = component_ids == *b"RGB";
                    if (!jfif && adobe_transform.is_none() && !rgb && component_ids != [1, 2, 3])
                        || (rgb && (jfif || adobe_transform == Some(1)))
                        || (jfif && adobe_transform == Some(0))
                    {
                        return Err("unknown or conflicting JPEG color space");
                    }
                }
                if matches!(adobe_transform, Some(1)) && count != 3 {
                    return Err("unsupported JPEG color transform");
                }
                let ss = data[1 + ns * 2];
                let se = data[2 + ns * 2];
                let ah = data[3 + ns * 2] >> 4;
                let al = data[3 + ns * 2] & 15;
                if !progressive && (ss, se, ah, al) != (0, 63, 0, 0)
                    || progressive
                        && (ss > se
                            || se > 63
                            || (ss == 0 && se != 0)
                            || (ss > 0 && ns != 1)
                            || ah > 13
                            || al > 13
                            || (ah != 0 && ah != al + 1))
                {
                    return Err("invalid JPEG spectral selection");
                }
                if ss == 0 && ah == 0 {
                    if dc_components & seen != 0 {
                        return Err("duplicate JPEG DC scan");
                    }
                    dc_components |= seen;
                } else if dc_components & seen != seen {
                    return Err("JPEG scan before initial DC");
                }
                saw_scan = true;
                scan_has_data = false;
                entropy = true;
            }
            0xe0 if data.starts_with(b"JFIF\0") => {
                if saw_scan || data.len() < 14 {
                    return Err("invalid JFIF metadata");
                }
                jfif = true;
            }
            0xe1 if data.starts_with(b"G3FAX") => return Err("unsupported JPEG fax color space"),
            0xe8 if data.starts_with(b"SPIFF\0") => {
                return Err("unsupported SPIFF JPEG color space");
            }
            0xe2 if data.starts_with(b"ICC_PROFILE") => return Err("JPEG color profile"),
            0xe2 if data.starts_with(b"MPF\0") => return Err("multi-picture JPEG"),
            0xee if data.starts_with(b"Adobe") => {
                let t = *data.get(11).ok_or("truncated Adobe JPEG metadata")?;
                if t > 1 || adobe_transform.is_some() || saw_scan {
                    return Err("unsupported JPEG color transform");
                }
                adobe_transform = Some(t);
            }
            // Ordinary APP/COM metadata, Huffman and quantization tables, restart interval.
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return Err("unsupported JPEG frame or marker"),
        }
    }
}
