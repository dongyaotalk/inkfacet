use crate::{
    DEFAULT_MAX_INPUT_BYTES, DEFAULT_MAX_RESOURCE_BYTES, MAX_DIAGNOSTICS, project::read_limited,
};
use inkfacet_content::ChapterDocument;
use skrifa::{MetadataProvider, Tag, raw::FileRef, string::StringId};
use std::{collections::HashSet, fmt, fs, path::Path};

/// Bound on entries inspected in one static font directory.
pub const DEFAULT_MAX_FONT_DIR_ENTRIES: usize = 4_096;
/// Bound on font files loaded from one static font directory.
pub const DEFAULT_MAX_FONT_FILES: usize = 256;
/// Bound on faces across all fonts loaded from one static font directory.
pub const DEFAULT_MAX_FONT_FACES: usize = 256;

/// One visible chapter text owner used for cmap coverage ownership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibleNode {
    pub id: String,
    pub key: String,
    pub kind: String,
    pub text: String,
}

/// Collect logical visible text for every semantic chapter node in walk order.
pub fn collect_visible_nodes(document: &ChapterDocument) -> Vec<VisibleNode> {
    document
        .walk()
        .filter_map(|node| {
            let text = document.logical_text(node.id().as_str())?.text;
            Some(VisibleNode {
                id: node.id().as_str().to_owned(),
                key: node.key().to_owned(),
                kind: node.kind().label().to_owned(),
                text,
            })
        })
        .collect()
}

/// Explicit budgets for a static-font cmap preflight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontCoverageLimits {
    pub max_input_bytes: u64,
    pub max_resource_bytes: usize,
    pub max_directory_entries: usize,
    pub max_font_files: usize,
    pub max_faces: usize,
}

impl Default for FontCoverageLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_resource_bytes: DEFAULT_MAX_RESOURCE_BYTES,
            max_directory_entries: DEFAULT_MAX_FONT_DIR_ENTRIES,
            max_font_files: DEFAULT_MAX_FONT_FILES,
            max_faces: DEFAULT_MAX_FONT_FACES,
        }
    }
}

/// Classification of a font preflight failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontCheckErrorKind {
    Directory,
    File,
    Limit,
    ResourceLimit,
    InvalidFont,
    UnknownFamily,
}

/// A bounded static-font preflight failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontCheckError {
    kind: FontCheckErrorKind,
    message: String,
}

impl FontCheckError {
    fn new(kind: FontCheckErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> FontCheckErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for FontCheckError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FontCheckError {}

/// One missing Unicode scalar assigned to its first owning node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingChar {
    pub character: char,
    pub codepoint: u32,
    pub node_id: String,
    pub node_key: String,
    pub node_kind: String,
}

/// Result of checking one explicit static font family's cmap coverage.
///
/// This is a cmap presence preflight only; it does not shape text, choose
/// styles or verify layout, outline rendering or system fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontCoverageReport {
    pub family: String,
    pub font_file: String,
    pub face_index: u32,
    pub loaded_faces: usize,
    pub unique_chars: usize,
    pub missing_chars: usize,
    pub missing: Vec<MissingChar>,
    pub missing_omitted: usize,
}

struct LoadedFontFile {
    name: String,
    bytes: Vec<u8>,
    families: Vec<(u32, Option<String>)>,
}

impl LoadedFontFile {
    fn face_bytes_len(&self) -> usize {
        self.bytes.len()
    }
}

/// Preflight a bounded static font directory and cmap coverage for `family`.
///
/// Only explicitly listed font extensions (`otf`, `ttf`, `ttc`, `otc`) are
/// loaded, symlinks are rejected, all loaded faces must be static outline
/// faces, and no system font lookup or fallback is performed. Every loaded
/// font file is charged against input bytes; the selected face's source file
/// is charged against resource bytes as a copied-font reservation.
pub fn check_font_coverage(
    font_dir: &Path,
    family: &str,
    nodes: &[VisibleNode],
    limits: FontCoverageLimits,
) -> Result<FontCoverageReport, FontCheckError> {
    if family.is_empty() {
        return Err(FontCheckError::new(
            FontCheckErrorKind::UnknownFamily,
            "font family must not be empty",
        ));
    }
    let root = fs::canonicalize(font_dir).map_err(|error| {
        FontCheckError::new(
            FontCheckErrorKind::Directory,
            format!("font directory {}: {error}", font_dir.display()),
        )
    })?;
    let metadata = fs::metadata(&root).map_err(|error| {
        FontCheckError::new(
            FontCheckErrorKind::Directory,
            format!("font directory {}: {error}", font_dir.display()),
        )
    })?;
    if !metadata.is_dir() {
        return Err(FontCheckError::new(
            FontCheckErrorKind::Directory,
            format!("font directory {}: not a directory", font_dir.display()),
        ));
    }

    let mut paths = Vec::new();
    let mut entries = 0_usize;
    for entry in fs::read_dir(&root).map_err(|error| {
        FontCheckError::new(
            FontCheckErrorKind::Directory,
            format!("font directory {}: {error}", font_dir.display()),
        )
    })? {
        let entry = entry.map_err(|error| {
            FontCheckError::new(
                FontCheckErrorKind::Directory,
                format!("font directory {}: {error}", font_dir.display()),
            )
        })?;
        entries += 1;
        if entries > limits.max_directory_entries {
            return Err(FontCheckError::new(
                FontCheckErrorKind::Limit,
                format!(
                    "font directory {}: more than {} entries",
                    font_dir.display(),
                    limits.max_directory_entries
                ),
            ));
        }
        let path = entry.path();
        let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        if matches!(
            extension.to_ascii_lowercase().as_str(),
            "otf" | "ttf" | "ttc" | "otc"
        ) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        return Err(FontCheckError::new(
            FontCheckErrorKind::InvalidFont,
            format!("font directory {}: no fonts", font_dir.display()),
        ));
    }
    if paths.len() > limits.max_font_files {
        return Err(FontCheckError::new(
            FontCheckErrorKind::Limit,
            format!(
                "font directory {}: more than {} font files",
                font_dir.display(),
                limits.max_font_files
            ),
        ));
    }
    paths.sort();

    let mut remaining_input = limits.max_input_bytes;
    let mut files: Vec<LoadedFontFile> = Vec::with_capacity(paths.len());
    let mut loaded_faces = 0_usize;
    for path in paths {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "<font>".into());
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            FontCheckError::new(FontCheckErrorKind::File, format!("font {name:?}: {error}"))
        })?;
        if meta.file_type().is_symlink() {
            return Err(FontCheckError::new(
                FontCheckErrorKind::File,
                format!("font {name:?} uses a symlink"),
            ));
        }
        if !meta.is_file() {
            return Err(FontCheckError::new(
                FontCheckErrorKind::File,
                format!("font {name:?} is not a regular file"),
            ));
        }
        let canonical = fs::canonicalize(&path).map_err(|error| {
            FontCheckError::new(FontCheckErrorKind::File, format!("font {name:?}: {error}"))
        })?;
        if !canonical.starts_with(&root) {
            return Err(FontCheckError::new(
                FontCheckErrorKind::File,
                format!("font {name:?} escapes font directory"),
            ));
        }
        let display = format!("font {name:?}");
        let bytes = read_limited(&path, &display, &mut remaining_input).map_err(|message| {
            let kind = if message.contains("--max-input-bytes") {
                FontCheckErrorKind::Limit
            } else {
                FontCheckErrorKind::File
            };
            FontCheckError::new(kind, message)
        })?;
        let file_ref = FileRef::new(&bytes).map_err(|_| {
            FontCheckError::new(
                FontCheckErrorKind::InvalidFont,
                format!("font {name:?}: invalid font"),
            )
        })?;
        let mut families = Vec::new();
        for (index, face) in file_ref.fonts().enumerate() {
            let face = face.map_err(|_| {
                FontCheckError::new(
                    FontCheckErrorKind::InvalidFont,
                    format!("font {name:?}: invalid font"),
                )
            })?;
            loaded_faces += 1;
            if loaded_faces > limits.max_faces {
                return Err(FontCheckError::new(
                    FontCheckErrorKind::Limit,
                    format!(
                        "font directory {}: more than {} faces",
                        font_dir.display(),
                        limits.max_faces
                    ),
                ));
            }
            validate_static_face(&face, &name, index as u32)?;
            families.push((index as u32, face_family(&face)));
        }
        if families.is_empty() {
            return Err(FontCheckError::new(
                FontCheckErrorKind::InvalidFont,
                format!("font {name:?}: invalid font or no faces"),
            ));
        }
        files.push(LoadedFontFile {
            name,
            bytes,
            families,
        });
    }

    let Some((file_index, face_index)) = files.iter().enumerate().find_map(|(fi, file)| {
        file.families
            .iter()
            .find(|(_, name)| name.as_deref() == Some(family))
            .map(|(face_index, _)| (fi, *face_index))
    }) else {
        return Err(FontCheckError::new(
            FontCheckErrorKind::UnknownFamily,
            format!("unknown font family {family:?} in {}", font_dir.display()),
        ));
    };
    let file = &files[file_index];
    let charge = file.face_bytes_len();
    limits
        .max_resource_bytes
        .checked_sub(charge)
        .ok_or_else(|| {
            FontCheckError::new(
                FontCheckErrorKind::ResourceLimit,
                format!(
                    "font {:?}: {charge} bytes exceed --max-resource-bytes",
                    file.name
                ),
            )
        })?;

    let face_ref = FileRef::new(&file.bytes).map_err(|_| {
        FontCheckError::new(
            FontCheckErrorKind::InvalidFont,
            format!("font {:?}: invalid font", file.name),
        )
    })?;
    let face = face_ref
        .fonts()
        .nth(face_index as usize)
        .ok_or_else(|| {
            FontCheckError::new(
                FontCheckErrorKind::InvalidFont,
                format!("font {:?}: missing face {face_index}", file.name),
            )
        })?
        .map_err(|_| {
            FontCheckError::new(
                FontCheckErrorKind::InvalidFont,
                format!("font {:?}: invalid face {face_index}", file.name),
            )
        })?;
    let charmap = face.charmap();
    let mut seen = HashSet::new();
    let mut seen_missing = HashSet::new();
    let mut unique_chars = 0_usize;
    let mut missing_chars = 0_usize;
    let mut missing = Vec::new();
    for node in nodes {
        for character in node.text.chars() {
            if character.is_control() || !seen.insert(character) {
                continue;
            }
            unique_chars += 1;
            if charmap.map(character as u32).is_none() && seen_missing.insert(character) {
                missing_chars += 1;
                if missing.len() < MAX_DIAGNOSTICS {
                    missing.push(MissingChar {
                        character,
                        codepoint: character as u32,
                        node_id: node.id.clone(),
                        node_key: node.key.clone(),
                        node_kind: node.kind.clone(),
                    });
                }
            }
        }
    }
    let missing_omitted = missing_chars - missing.len();
    Ok(FontCoverageReport {
        family: family.to_owned(),
        font_file: file.name.clone(),
        face_index,
        loaded_faces,
        unique_chars,
        missing_chars,
        missing,
        missing_omitted,
    })
}

fn validate_static_face(
    face: &skrifa::FontRef<'_>,
    name: &str,
    index: u32,
) -> Result<(), FontCheckError> {
    let has = |tag: &[u8; 4]| face.table_data(Tag::new(tag)).is_some();
    if has(b"fvar") {
        return Err(FontCheckError::new(
            FontCheckErrorKind::InvalidFont,
            format!("font {name:?} face {index}: variable font"),
        ));
    }
    if has(b"COLR") || has(b"SVG ") || has(b"sbix") || has(b"CBDT") || has(b"EBDT") || has(b"bdat")
    {
        return Err(FontCheckError::new(
            FontCheckErrorKind::InvalidFont,
            format!("font {name:?} face {index}: color, SVG or bitmap font"),
        ));
    }
    if !has(b"CFF ") && !has(b"glyf") {
        return Err(FontCheckError::new(
            FontCheckErrorKind::InvalidFont,
            format!("font {name:?} face {index}: unsupported outline tables"),
        ));
    }
    Ok(())
}

fn face_family(face: &skrifa::FontRef<'_>) -> Option<String> {
    for id in [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME] {
        if let Some(value) = face.localized_strings(id).english_or_first() {
            let family: String = value.chars().collect();
            let family = family.trim();
            if !family.is_empty() {
                return Some(family.to_owned());
            }
        }
    }
    None
}
