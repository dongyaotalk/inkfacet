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

const HELP: &str = "InkFacet — render physical pages to PNG on the CPU

Usage: inkfacet render INPUT.typ OUTPUT.png [OPTIONS]
       inkfacet edition INPUT.md --html OUTPUT.html --png OUTPUT.png [OPTIONS]
       inkfacet edition INPUT.md --book-dir NEWDIR [OPTIONS]
       inkfacet demo OUTPUT.png [--scale N]
       inkfacet --help | --version

Render and edition options (positive numbers, sizes in bytes):
  --page N                Physical page starting at 1 (default 1; rejected with --book-dir)
  --scale N               Pixels per point (render/edition 2, demo 1)
  --font-dir DIR          Add static fonts from one directory
  --max-input-bytes N     Source, local files and added fonts (67108864)
  --max-resource-bytes N  Copied fonts and decoded image buffers (134217728)
  --max-pixels N          Output pixels per page (16777216, also 64 MiB per surface)
  --max-work-bytes N      Live surfaces or target plus PNG buffers (134217728)

Edition options:
  --html OUTPUT.html      New semantic HTML output (required without --book-dir)
  --png OUTPUT.png        New rendered print PNG output (required without --book-dir)
  --columns 1|2           Print columns (default 1)
  --web-scale N           Web type scale (default 1)
  --body-font FAMILY      Override print and Web body and heading family

Book-directory options:
  --book-dir NEWDIR       New directory for index.html, page-NNNN.png and manifest.tsv
  --max-pages N           Maximum physical pages, 1 to 9999 (default 256)
  --max-output-bytes N    Cumulative bytes of index, pages and manifest (268435456)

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
    pub columns: usize,
    pub web_scale: f32,
    pub body_font: Option<String>,
    pub options: Options,
    pub import: ImportLimits,
    pub request: Request,
    pub limits: Limits,
}

pub struct EditionJob {
    pub settings: EditionSettings,
    pub html: PathBuf,
    pub png: PathBuf,
    pub page: usize,
}

pub struct BookJob {
    pub settings: EditionSettings,
    pub book_dir: PathBuf,
    pub max_pages: usize,
    pub max_output_bytes: u64,
}

pub enum Task {
    Render(Job),
    Edition(EditionJob),
    Book(BookJob),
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
    let mut book_dir = None;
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
        let value = args
            .next()
            .ok_or_else(|| format!("expected a value after {flag}"))?;
        match flag {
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
    let settings = EditionSettings {
        input,
        columns,
        web_scale,
        body_font,
        options,
        import,
        request,
        limits,
    };
    if let Some(book_dir) = book_dir {
        if html.is_some() || png.is_some() {
            return Err("--book-dir cannot be combined with --html or --png".into());
        }
        if page.is_some() {
            return Err("--book-dir cannot be combined with --page".into());
        }
        return Ok(Task::Book(BookJob {
            settings,
            book_dir,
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
    Ok(Task::Edition(EditionJob {
        settings,
        html,
        png,
        page: page.unwrap_or(1),
    }))
}
