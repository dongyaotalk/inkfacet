use inkfacet_content::EpubMetadata;
use inkfacet_edition_input::ChapterFormat;
use inkfacet_import_typst::{ImportLimits, Options};
use inkfacet_render_cpu::Limits;
use inkfacet_scene::Request;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::{Component, Path, PathBuf},
    str::FromStr,
};

pub const DEFAULT_MAX_PAGES: usize = 256;
pub const MAX_PAGES: usize = 9999;
pub const DEFAULT_MAX_OUTPUT_BYTES: u64 = 256 << 20;
pub const EPUB_FILE: &str = "publication.epub";

const HELP: &str = "InkFacet — render physical pages to PNG on the CPU

Usage: inkfacet render INPUT.typ OUTPUT.png [OPTIONS]
       inkfacet edition INPUT.md --html OUTPUT.html --png OUTPUT.png [--epub OUTPUT.epub] [OPTIONS]
       inkfacet edition INPUT.md --book-dir NEWDIR [--epub publication.epub] [OPTIONS]
       inkfacet edition INPUT --input-format chapter-html|chapter-json --html OUTPUT.html --png OUTPUT.png [OPTIONS]
       inkfacet edition INPUT --input-format chapter-html|chapter-json --book-dir NEWDIR [OPTIONS]
       inkfacet inspect INPUT --input-format chapter-html|chapter-json [OPTIONS]
       inkfacet demo OUTPUT.png [--scale N]
       inkfacet --help | --version

Shared render, edition and inspect options (positive numbers, sizes in bytes):
  --page N                Physical page starting at 1 (default 1; rejected with --book-dir)
  --scale N               Pixels per point (render/edition 2, demo 1)
  --font-dir DIR          Add static fonts from one directory
  --max-input-bytes N     Source, local files and added fonts (67108864)
  --max-resource-bytes N  Copied fonts and decoded image buffers (134217728)
  --max-pixels N          Output pixels per page (16777216, also 64 MiB per surface)
  --max-work-bytes N      Live surfaces or target plus PNG buffers (134217728)

Edition options:
  --input-format FORMAT   markdown (default), chapter-html or chapter-json
  --allow-content-newlines Accept raw LF/CRLF only inside JSON Content (chapter-json only)
  --assets-dir DIR        Controlled root for chapter relative images (chapter modes only; default: input parent)
  --html OUTPUT.html      New semantic HTML output (required without --book-dir)
  --png OUTPUT.png        New rendered print PNG output (required without --book-dir)
  --columns 1|2           Print columns (default 1)
  --web-scale N           Web type scale (default 1)
  --body-font FAMILY      Override print and Web body and heading family
  --epub OUTPUT.epub      Optional new deterministic EPUB 3.3 output
  --epub-id ID            Non-empty EPUB unique identifier (required with --epub)
  --epub-language LANG    EPUB BCP 47 language tag (required with --epub)
  --epub-modified UTC     EPUB UTC modified time, YYYY-MM-DDThh:mm:ssZ (required with --epub)
  --epub-title TITLE      EPUB title (default: first verified section title)

Chapter inputs (--input-format chapter-html|chapter-json) require paired
--font-dir DIR --body-font FAMILY, use one parse, one checked asset snapshot,
one print compilation and one optional --epub/--book-dir publication path.

Book-directory options:
  --book-dir NEWDIR       New directory for index.html, page-NNNN.png and manifest.tsv
  --epub publication.epub Optional EPUB inside NEWDIR; manifest.tsv records its size
  --max-pages N           Maximum physical pages, 1 to 9999 (default 256)
  --max-output-bytes N    Cumulative bytes of index, pages, EPUB and manifest (268435456)

Inspect options (read-only; no output files, network or full-text output):
  --input-format FORMAT   Required: chapter-html or chapter-json
  --allow-content-newlines Accept raw LF/CRLF only inside JSON Content (chapter-json only)
  --assets-dir DIR        Controlled root for relative image paths (default: input parent)
  --structure-only        Check structure only; do not open images or fonts
  --font-dir DIR          Static font directory for explicit cmap coverage preflight
  --body-font FAMILY      Family to preflight with --font-dir (both flags are paired)
                          Cmap coverage is not shaping or layout proof; no system fallback

Exit status:
  2  invalid or conflicting arguments
  3  input, content, asset, compile, page-limit or import failure
  4  render or output-byte budget failure
  5  output or filesystem failure

Use trusted local projects only. No system font search or package downloads.
Existing files are protected; book mode creates one new directory and publishes
manifest.tsv last as its completion marker.";

pub struct Job {
    pub input: Option<PathBuf>,
    pub output: PathBuf,
    pub page: usize,
    pub options: Options,
    pub import: ImportLimits,
    pub request: Request,
    pub limits: Limits,
}

pub struct EditionSettings {
    pub input: PathBuf,
    pub input_format: EditionInputFormat,
    pub allow_content_newlines: bool,
    pub assets_dir: Option<PathBuf>,
    pub columns: usize,
    pub web_scale: f32,
    pub body_font: Option<String>,
    pub options: Options,
    pub import: ImportLimits,
    pub request: Request,
    pub limits: Limits,
}

/// Explicit edition input carrier; Markdown stays the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditionInputFormat {
    Markdown,
    Chapter(ChapterFormat),
}

impl EditionInputFormat {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "markdown" => Ok(Self::Markdown),
            _ => ChapterFormat::parse(value).map(Self::Chapter).map_err(|_| {
                format!(
                    "--input-format must be markdown, chapter-html or chapter-json, got {value:?}"
                )
            }),
        }
    }

    pub const fn chapter_format(self) -> Option<ChapterFormat> {
        match self {
            Self::Markdown => None,
            Self::Chapter(format) => Some(format),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpubOptions {
    pub identifier: String,
    pub title: Option<String>,
    pub language: String,
    pub modified: String,
}

impl EpubOptions {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(title) = &self.title {
            validate_metadata_text("--epub-title", title)?;
        }
        validate_metadata_text("--epub-id", &self.identifier)?;
        validate_language("--epub-language", &self.language)?;
        validate_modified("--epub-modified", &self.modified)?;
        Ok(())
    }

    pub fn metadata(&self, default_title: &str) -> Result<EpubMetadata, String> {
        self.validate()?;
        let title = self.title.as_deref().unwrap_or(default_title);
        validate_metadata_text("EPUB metadata title", title)?;
        validate_xml_chars("EPUB metadata title", title)?;
        Ok(EpubMetadata {
            identifier: self.identifier.clone(),
            title: title.to_string(),
            language: self.language.clone(),
            modified: self.modified.clone(),
        })
    }
}

pub struct EditionJob {
    pub settings: EditionSettings,
    pub html: PathBuf,
    pub png: PathBuf,
    pub epub: Option<EpubJob>,
    pub page: usize,
}

pub struct EpubJob {
    pub output: PathBuf,
    pub options: EpubOptions,
}

pub struct BookJob {
    pub settings: EditionSettings,
    pub book_dir: PathBuf,
    pub epub: Option<EpubOptions>,
    pub max_pages: usize,
    pub max_output_bytes: u64,
}

pub struct InspectJob {
    pub input: PathBuf,
    pub format: ChapterFormat,
    pub allow_content_newlines: bool,
    pub assets_dir: Option<PathBuf>,
    pub structure_only: bool,
    pub font_dir: Option<PathBuf>,
    pub body_font: Option<String>,
    pub max_input_bytes: u64,
    pub max_resource_bytes: usize,
}

pub enum Task {
    Render(Job),
    Edition(EditionJob),
    Book(BookJob),
    Inspect(InspectJob),
}

fn positive<T: FromStr + Default + PartialOrd>(flag: &str, value: &OsStr) -> Result<T, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > T::default())
        .ok_or_else(|| format!("{flag} must be positive, got {value:?}"))
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn book_directory(value: &OsStr) -> Result<PathBuf, String> {
    if value.is_empty() {
        return Err("--book-dir must not be empty".into());
    }
    if value
        .to_str()
        .is_some_and(|text| text.ends_with('/') || text.ends_with('\\'))
    {
        return Err(format!(
            "--book-dir must not end with a path separator, got {value:?}"
        ));
    }
    let path = PathBuf::from(value);
    if path.file_name().is_none()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(format!(
            "--book-dir must name a new directory without '..', got {value:?}"
        ));
    }
    Ok(path)
}

fn validate_xml_chars(flag: &str, value: &str) -> Result<(), String> {
    for character in value.chars() {
        let code = u32::from(character);
        let legal = matches!(code, 0x9 | 0xa | 0xd)
            || (0x20..=0xd7ff).contains(&code)
            || (0xe000..=0xfffd).contains(&code)
            || (0x10000..=0x10ffff).contains(&code);
        if !legal || (character.is_control() && !matches!(character, '\t' | '\n' | '\r')) {
            return Err(format!("{flag} contains invalid XML characters"));
        }
    }
    Ok(())
}

fn validate_metadata_text(flag: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.trim() != value {
        return Err(format!(
            "{flag} must be non-empty without leading or trailing whitespace"
        ));
    }
    validate_xml_chars(flag, value)
}

fn validate_language(flag: &str, language: &str) -> Result<(), String> {
    if language.len() > 64 || !language.is_ascii() {
        return Err(format!("{flag} must be an ASCII BCP 47 language tag"));
    }
    let mut parts = language.split('-');
    let primary = parts.next().unwrap_or_default();
    if !(2..=8).contains(&primary.len()) || !primary.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return Err(format!(
            "{flag} must start with a 2-8 letter primary language subtag"
        ));
    }
    for part in parts {
        if part.is_empty()
            || part.len() > 8
            || !part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(format!("{flag} must contain only ASCII subtags"));
        }
    }
    Ok(())
}

fn validate_modified(flag: &str, modified: &str) -> Result<(), String> {
    let invalid = || format!("{flag} must be a valid UTC timestamp formatted YYYY-MM-DDThh:mm:ssZ");
    let bytes = modified.as_bytes();
    if bytes.len() != 20 {
        return Err(invalid());
    }
    for (index, expected) in [
        (4, b'-'),
        (7, b'-'),
        (10, b'T'),
        (13, b':'),
        (16, b':'),
        (19, b'Z'),
    ] {
        if bytes[index] != expected {
            return Err(invalid());
        }
    }
    let parse = |start: usize, end: usize| -> Option<u32> {
        let slice = modified.get(start..end)?;
        if !slice.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        slice.parse().ok()
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        parse(0, 4),
        parse(5, 7),
        parse(8, 10),
        parse(11, 13),
        parse(14, 16),
        parse(17, 19),
    ) else {
        return Err(invalid());
    };
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return Err(invalid());
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(invalid()),
    };
    if day == 0 || day > days {
        return Err(invalid());
    }
    Ok(())
}

pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Task>, String> {
    let first = args.next();
    match first.as_deref().and_then(OsStr::to_str) {
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(None)
        }
        Some("--version" | "-V") => {
            println!("inkfacet {}", env!("CARGO_PKG_VERSION"));
            Ok(None)
        }
        Some("render") => parse_render(args).map(|job| Some(Task::Render(job))),
        Some("edition") => parse_edition(args).map(Some),
        Some("inspect") => parse_inspect(args).map(Some),
        Some("demo") => parse_demo(args).map(|job| Some(Task::Render(job))),
        _ => Err(HELP.into()),
    }
}

fn parse_demo(mut args: impl Iterator<Item = OsString>) -> Result<Job, String> {
    let mut job = Job {
        input: None,
        output: args.next().ok_or(HELP)?.into(),
        page: 1,
        options: Options::default(),
        import: ImportLimits::default(),
        request: Request::default(),
        limits: Limits::default(),
    };
    if !has_extension(&job.output, "png") {
        return Err("output must have a .png extension".into());
    }
    let mut seen = HashSet::new();
    while let Some(key) = args.next() {
        let flag = key.to_str().ok_or("invalid option")?;
        if !seen.insert(key.clone()) {
            return Err(format!("duplicate option {flag}"));
        }
        let value = args
            .next()
            .ok_or_else(|| format!("expected a value after {flag}"))?;
        match flag {
            "--scale" => {
                job.request.scale = positive(flag, &value)?;
                if !job.request.scale.is_finite() {
                    return Err(format!("--scale must be finite, got {value:?}"));
                }
            }
            _ => return Err("demo only accepts --scale".into()),
        }
    }
    Ok(job)
}

fn parse_render(mut args: impl Iterator<Item = OsString>) -> Result<Job, String> {
    let mut job = Job {
        input: Some(args.next().ok_or(HELP)?.into()),
        output: args.next().ok_or(HELP)?.into(),
        page: 1,
        options: Options::default(),
        import: ImportLimits::default(),
        request: Request {
            scale: 2.,
            ..Request::default()
        },
        limits: Limits::default(),
    };
    if job.input.as_ref() == Some(&job.output) {
        return Err(format!(
            "output would overwrite input {}",
            job.output.display()
        ));
    }
    if !has_extension(&job.output, "png") {
        return Err("output must have a .png extension".into());
    }
    let mut seen = HashSet::new();
    while let Some(key) = args.next() {
        let flag = key.to_str().ok_or("invalid option")?;
        if !seen.insert(key.clone()) {
            return Err(format!("duplicate option {flag}"));
        }
        let value = args
            .next()
            .ok_or_else(|| format!("expected a value after {flag}"))?;
        match flag {
            "--scale" => {
                job.request.scale = positive(flag, &value)?;
                if !job.request.scale.is_finite() {
                    return Err(format!("--scale must be finite, got {value:?}"));
                }
            }
            "--page" => job.page = positive(flag, &value)?,
            "--font-dir" => {
                if value.is_empty() {
                    return Err("--font-dir must not be empty".into());
                }
                job.options.font_dir = Some(value.into());
            }
            "--max-input-bytes" => job.options.max_input_bytes = positive(flag, &value)?,
            "--max-resource-bytes" => job.import.resource_bytes = positive(flag, &value)?,
            "--max-pixels" => job.request.max_pixels = positive(flag, &value)?,
            "--max-work-bytes" => job.limits.max_work_bytes = positive(flag, &value)?,
            _ => return Err(format!("invalid option {flag}, see --help")),
        }
    }
    Ok(job)
}

fn parse_edition(mut args: impl Iterator<Item = OsString>) -> Result<Task, String> {
    let input: PathBuf = args.next().ok_or(HELP)?.into();
    let mut html = None;
    let mut png = None;
    let mut epub = None;
    let mut epub_id = None;
    let mut epub_title = None;
    let mut epub_language = None;
    let mut epub_modified = None;
    let mut book_dir = None;
    let mut input_format = EditionInputFormat::Markdown;
    let mut allow_content_newlines = false;
    let mut assets_dir = None;
    let mut columns = 1;
    let mut web_scale: f32 = 1.;
    let mut body_font = None;
    let mut page = None;
    let mut max_pages = None;
    let mut max_output_bytes = None;
    let mut options = Options::default();
    let mut import = ImportLimits::default();
    let mut request = Request {
        scale: 2.,
        ..Request::default()
    };
    let mut limits = Limits::default();
    let mut seen = HashSet::new();
    while let Some(key) = args.next() {
        let flag = key.to_str().ok_or("invalid option")?;
        if !seen.insert(key.clone()) {
            return Err(format!("duplicate option {flag}"));
        }
        if flag == "--allow-content-newlines" {
            allow_content_newlines = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("expected a value after {flag}"))?;
        match flag {
            "--input-format" => {
                let value = value
                    .to_str()
                    .ok_or("--input-format must be markdown, chapter-html or chapter-json")?;
                input_format = EditionInputFormat::parse(value)?;
            }
            "--assets-dir" => {
                if value.is_empty() {
                    return Err("--assets-dir must not be empty".into());
                }
                assets_dir = Some(PathBuf::from(value));
            }
            "--html" => {
                if value.is_empty() {
                    return Err("--html must not be empty".into());
                }
                html = Some(PathBuf::from(value));
            }
            "--png" => {
                if value.is_empty() {
                    return Err("--png must not be empty".into());
                }
                png = Some(PathBuf::from(value));
            }
            "--epub" => {
                if value.is_empty() {
                    return Err("--epub must not be empty".into());
                }
                epub = Some(PathBuf::from(value));
            }
            "--epub-id" => {
                epub_id = Some(
                    value
                        .into_string()
                        .map_err(|_| "--epub-id must be valid UTF-8")?,
                );
            }
            "--epub-title" => {
                epub_title = Some(
                    value
                        .into_string()
                        .map_err(|_| "--epub-title must be valid UTF-8")?,
                );
            }
            "--epub-language" => {
                epub_language = Some(
                    value
                        .into_string()
                        .map_err(|_| "--epub-language must be valid UTF-8")?,
                );
            }
            "--epub-modified" => {
                epub_modified = Some(
                    value
                        .into_string()
                        .map_err(|_| "--epub-modified must be valid UTF-8")?,
                );
            }
            "--book-dir" => book_dir = Some(book_directory(&value)?),
            "--columns" => {
                columns = value
                    .to_str()
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|v| *v == 1 || *v == 2)
                    .ok_or_else(|| format!("--columns must be 1 or 2, got {value:?}"))?;
            }
            "--web-scale" => {
                web_scale = positive(flag, &value)?;
                if !web_scale.is_finite() {
                    return Err(format!("--web-scale must be finite, got {value:?}"));
                }
            }
            "--body-font" => {
                let family = value
                    .to_str()
                    .filter(|v| !v.is_empty())
                    .ok_or("--body-font must be a non-empty UTF-8 family")?;
                body_font = Some(family.to_string());
            }
            "--page" => page = Some(positive(flag, &value)?),
            "--max-pages" => {
                let pages: usize = positive(flag, &value)?;
                if pages > MAX_PAGES {
                    return Err(format!(
                        "--max-pages must be at most {MAX_PAGES}, got {pages}"
                    ));
                }
                max_pages = Some(pages);
            }
            "--max-output-bytes" => max_output_bytes = Some(positive(flag, &value)?),
            "--scale" => {
                request.scale = positive(flag, &value)?;
                if !request.scale.is_finite() {
                    return Err(format!("--scale must be finite, got {value:?}"));
                }
            }
            "--font-dir" => {
                if value.is_empty() {
                    return Err("--font-dir must not be empty".into());
                }
                options.font_dir = Some(value.into());
            }
            "--max-input-bytes" => options.max_input_bytes = positive(flag, &value)?,
            "--max-resource-bytes" => import.resource_bytes = positive(flag, &value)?,
            "--max-pixels" => request.max_pixels = positive(flag, &value)?,
            "--max-work-bytes" => limits.max_work_bytes = positive(flag, &value)?,
            _ => return Err(format!("invalid option {flag}, see --help")),
        }
    }
    if input_format == EditionInputFormat::Markdown && allow_content_newlines {
        return Err(
            "--allow-content-newlines is only valid with --input-format chapter-json".into(),
        );
    }
    if let EditionInputFormat::Chapter(format) = input_format {
        format.input_format(allow_content_newlines)?;
        match (&options.font_dir, &body_font) {
            (Some(_), Some(_)) => {}
            (None, None) => {
                return Err("chapter input formats require --font-dir and --body-font".into());
            }
            _ => return Err("--font-dir and --body-font must be supplied together".into()),
        }
    }
    if input_format == EditionInputFormat::Markdown && assets_dir.is_some() {
        return Err(
            "--assets-dir is only valid with --input-format chapter-html or chapter-json".into(),
        );
    }
    let settings = EditionSettings {
        input,
        input_format,
        allow_content_newlines,
        assets_dir,
        columns,
        web_scale,
        body_font,
        options,
        import,
        request,
        limits,
    };
    let has_epub_metadata = epub_id.is_some()
        || epub_title.is_some()
        || epub_language.is_some()
        || epub_modified.is_some();
    if epub.is_none() && has_epub_metadata {
        return Err("EPUB metadata options require --epub OUTPUT.epub".into());
    }
    let epub_options = if epub.is_some() {
        let options = EpubOptions {
            identifier: epub_id.ok_or("missing --epub-id when --epub is specified")?,
            title: epub_title,
            language: epub_language.ok_or("missing --epub-language when --epub is specified")?,
            modified: epub_modified.ok_or("missing --epub-modified when --epub is specified")?,
        };
        options.validate()?;
        Some(options)
    } else {
        None
    };
    if let Some(book_dir) = book_dir {
        if html.is_some() || png.is_some() {
            return Err("--book-dir cannot be combined with --html or --png".into());
        }
        if page.is_some() {
            return Err("--book-dir cannot be combined with --page".into());
        }
        if let Some(path) = &epub
            && path.as_os_str() != OsStr::new(EPUB_FILE)
        {
            return Err(format!("--book-dir requires --epub {EPUB_FILE}"));
        }
        return Ok(Task::Book(BookJob {
            settings,
            book_dir,
            epub: epub_options,
            max_pages: max_pages.unwrap_or(DEFAULT_MAX_PAGES),
            max_output_bytes: max_output_bytes.unwrap_or(DEFAULT_MAX_OUTPUT_BYTES),
        }));
    }
    if max_pages.is_some() || max_output_bytes.is_some() {
        return Err("--max-pages and --max-output-bytes require --book-dir".into());
    }
    let html = html.ok_or("missing --html OUTPUT.html")?;
    let png = png.ok_or("missing --png OUTPUT.png")?;
    if html == png {
        return Err("--html and --png outputs must differ".into());
    }
    if html == settings.input {
        return Err(format!(
            "--html output would overwrite input {}",
            html.display()
        ));
    }
    if png == settings.input {
        return Err(format!(
            "--png output would overwrite input {}",
            png.display()
        ));
    }
    if !has_extension(&html, "html") {
        return Err("--html output must have a .html extension".into());
    }
    if !has_extension(&png, "png") {
        return Err("--png output must have a .png extension".into());
    }
    let epub = match (epub, epub_options) {
        (Some(output), Some(options)) => {
            if output == html || output == png {
                return Err("--epub output must differ from --html and --png outputs".into());
            }
            if output == settings.input {
                return Err(format!(
                    "--epub output would overwrite input {}",
                    output.display()
                ));
            }
            if !has_extension(&output, "epub") {
                return Err("--epub output must have a .epub extension".into());
            }
            Some(EpubJob { output, options })
        }
        (None, None) => None,
        _ => unreachable!("EPUB options are built only when --epub is present"),
    };
    Ok(Task::Edition(EditionJob {
        settings,
        html,
        png,
        epub,
        page: page.unwrap_or(1),
    }))
}

fn parse_inspect(mut args: impl Iterator<Item = OsString>) -> Result<Task, String> {
    let input: PathBuf = args.next().ok_or(HELP)?.into();
    if input.as_os_str().is_empty() {
        return Err("inspect INPUT must not be empty".into());
    }
    let mut format = None;
    let mut allow_content_newlines = false;
    let mut assets_dir = None;
    let mut structure_only = false;
    let mut font_dir = None;
    let mut body_font = None;
    let mut max_input_bytes = Options::default().max_input_bytes;
    let mut max_resource_bytes = ImportLimits::default().resource_bytes;
    let mut seen = HashSet::new();
    while let Some(key) = args.next() {
        let flag = key.to_str().ok_or("invalid option")?;
        if !seen.insert(key.clone()) {
            return Err(format!("duplicate option {flag}"));
        }
        match flag {
            "--allow-content-newlines" => {
                allow_content_newlines = true;
                continue;
            }
            "--structure-only" => {
                structure_only = true;
                continue;
            }
            _ => {}
        }
        let value = args
            .next()
            .ok_or_else(|| format!("expected a value after {flag}"))?;
        match flag {
            "--input-format" => {
                let value = value
                    .to_str()
                    .ok_or("--input-format must be chapter-html or chapter-json")?;
                format = Some(ChapterFormat::parse(value)?);
            }
            "--assets-dir" => {
                if value.is_empty() {
                    return Err("--assets-dir must not be empty".into());
                }
                assets_dir = Some(PathBuf::from(value));
            }
            "--font-dir" => {
                if value.is_empty() {
                    return Err("--font-dir must not be empty".into());
                }
                font_dir = Some(PathBuf::from(value));
            }
            "--body-font" => {
                let family = value
                    .to_str()
                    .filter(|v| !v.is_empty())
                    .ok_or("--body-font must be a non-empty UTF-8 family")?;
                body_font = Some(family.to_string());
            }
            "--max-input-bytes" => max_input_bytes = positive(flag, &value)?,
            "--max-resource-bytes" => max_resource_bytes = positive(flag, &value)?,
            _ => return Err(format!("invalid option {flag}, see --help")),
        }
    }
    let format = format.ok_or("missing --input-format chapter-html|chapter-json")?;
    if allow_content_newlines && format == ChapterFormat::ChapterHtml {
        return Err(
            "--allow-content-newlines is only valid with --input-format chapter-json".into(),
        );
    }
    match (&font_dir, &body_font) {
        (Some(_), None) | (None, Some(_)) => {
            return Err("--font-dir and --body-font must be supplied together".into());
        }
        _ => {}
    }
    if structure_only && (font_dir.is_some() || body_font.is_some()) {
        return Err("--structure-only cannot be combined with font checks".into());
    }
    Ok(Task::Inspect(InspectJob {
        input,
        format,
        allow_content_newlines,
        assets_dir,
        structure_only,
        font_dir,
        body_font,
        max_input_bytes,
        max_resource_bytes,
    }))
}
