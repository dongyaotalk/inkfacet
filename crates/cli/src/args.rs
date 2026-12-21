use inkfacet_import_typst::{ImportLimits, Options};
use inkfacet_render_cpu::Limits;
use inkfacet_scene::Request;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::PathBuf,
    str::FromStr,
};

const HELP: &str = "InkFacet — render one physical page to PNG on the CPU

Usage: inkfacet render INPUT.typ OUTPUT.png [OPTIONS]
       inkfacet demo OUTPUT.png [--scale N]
       inkfacet --help | --version

Render options (positive numbers):
  --page N                Physical page, starting at 1 (default 1)
  --scale N               Pixels per point (render 2, demo 1)
  --font-dir DIR          Add static fonts from one directory
  --max-input-bytes N     Source, local files and added fonts (67108864)
  --max-resource-bytes N  Copied fonts and decoded image buffers (134217728)
  --max-pixels N          Output pixels (16777216, also 64 MiB per surface)
  --max-work-bytes N      Live surfaces or target plus PNG buffers (134217728)

Use trusted local projects only. No system font search or package downloads.
Output must be a new .png on a filesystem supporting hard links.";

#[derive(Default)]
pub struct Job {
    pub input: Option<PathBuf>,
    pub output: PathBuf,
    pub page: usize,
    pub options: Options,
    pub import: ImportLimits,
    pub request: Request,
    pub limits: Limits,
}

fn positive<T: FromStr + Default + PartialOrd>(flag: &str, value: &OsStr) -> Result<T, String> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > T::default())
        .ok_or_else(|| format!("{flag} must be positive, got {value:?}"))
}

pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Job>, String> {
    let mut job = Job {
        page: 1,
        ..Job::default()
    };
    match args.next().as_deref().and_then(OsStr::to_str) {
        Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(None);
        }
        Some("--version" | "-V") => {
            println!("inkfacet {}", env!("CARGO_PKG_VERSION"));
            return Ok(None);
        }
        Some("render") => {
            job.input = Some(args.next().ok_or(HELP)?.into());
            job.request.scale = 2.;
        }
        Some("demo") => {}
        _ => return Err(HELP.into()),
    }
    job.output = args.next().ok_or(HELP)?.into();
    if job.input.as_ref() == Some(&job.output) {
        return Err(format!(
            "output would overwrite input {}",
            job.output.display()
        ));
    }
    if !job
        .output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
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
            _ if job.input.is_none() => return Err("demo only accepts --scale".into()),
            "--page" => job.page = positive(flag, &value)?,
            "--font-dir" if !value.is_empty() => job.options.font_dir = Some(value.into()),
            "--max-input-bytes" => job.options.max_input_bytes = positive(flag, &value)?,
            "--max-resource-bytes" => job.import.resource_bytes = positive(flag, &value)?,
            "--max-pixels" => job.request.max_pixels = positive(flag, &value)?,
            "--max-work-bytes" => job.limits.max_work_bytes = positive(flag, &value)?,
            _ => return Err(format!("invalid option {flag}, see --help")),
        }
    }
    Ok(Some(job))
}
