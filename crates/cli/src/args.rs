use inkfacet_import_typst::{ImportLimits, Options};
use inkfacet_render_cpu::Limits;
use inkfacet_scene::Request;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    str::FromStr,
};

const HELP: &str = "InkFacet — render one physical page to PNG on the CPU

Usage: inkfacet render INPUT.typ OUTPUT.png [OPTIONS]
       inkfacet edition INPUT.md --html OUTPUT.html --png OUTPUT.png [OPTIONS]
       inkfacet demo OUTPUT.png [--scale N]
       inkfacet --help | --version

Render and edition options (positive numbers):
  --page N                Physical page, starting at 1 (default 1)
  --scale N               Pixels per point (render/edition 2, demo 1)
  --font-dir DIR          Add static fonts from one directory
  --max-input-bytes N     Source, local files and added fonts (67108864)
  --max-resource-bytes N  Copied fonts and decoded image buffers (134217728)
  --max-pixels N          Output pixels (16777216, also 64 MiB per surface)
  --max-work-bytes N      Live surfaces or target plus PNG buffers (134217728)

Edition options:
  --html OUTPUT.html      New semantic HTML output (required)
  --png OUTPUT.png        New rendered print PNG output (required)
  --columns 1|2           Print columns (default 1)
  --web-scale N           Web type scale (default 1)
  --body-font FAMILY      Override print and Web body and heading family

Use trusted local projects only. No system font search or package downloads.
Outputs must be new files on a filesystem supporting hard links.";

pub struct Job {
    pub input: Option<PathBuf>,
    pub output: PathBuf,
    pub page: usize,
    pub options: Options,
    pub import: ImportLimits,
    pub request: Request,
    pub limits: Limits,
}

pub struct EditionJob {
    pub input: PathBuf,
    pub html: PathBuf,
    pub png: PathBuf,
    pub columns: usize,
    pub web_scale: f32,
    pub body_font: Option<String>,
    pub page: usize,
    pub options: Options,
    pub import: ImportLimits,
    pub request: Request,
    pub limits: Limits,
}

pub enum Task {
    Render(Job),
    Edition(EditionJob),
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
        Some("edition") => parse_edition(args).map(|job| Some(Task::Edition(job))),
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

fn parse_edition(mut args: impl Iterator<Item = OsString>) -> Result<EditionJob, String> {
    let input: PathBuf = args.next().ok_or(HELP)?.into();
    let mut html = None;
    let mut png = None;
    let mut columns = 1;
    let mut web_scale: f32 = 1.;
    let mut body_font = None;
    let mut page = 1;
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
            "--page" => page = positive(flag, &value)?,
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
    let html = html.ok_or("missing --html OUTPUT.html")?;
    let png = png.ok_or("missing --png OUTPUT.png")?;
    if html == png {
        return Err("--html and --png outputs must differ".into());
    }
    if html == input {
        return Err(format!(
            "--html output would overwrite input {}",
            html.display()
        ));
    }
    if png == input {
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
    Ok(EditionJob {
        input,
        html,
        png,
        columns,
        web_scale,
        body_font,
        page,
        options,
        import,
        request,
        limits,
    })
}
