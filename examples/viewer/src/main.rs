#[cfg(feature = "desktop")]
mod app;
#[cfg(feature = "desktop")]
mod edition;
mod host;
#[cfg(feature = "desktop")]
mod interaction;
#[cfg(feature = "desktop")]
mod location;
#[cfg(feature = "desktop")]
mod project;
#[cfg(feature = "desktop")]
mod texture;
mod viewport;

use host::{Display, Host, Project};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};
use viewport::Viewport;

const USAGE: &str = "usage: inkfacet-viewer [--headless] [INPUT.typ [--font-dir DIR] | INPUT --input-format markdown|chapter-html|chapter-json --font-dir DIR --body-font FAMILY [--assets-dir DIR] [--allow-content-newlines] | --measure]\nWindow mode requires --features desktop";
const VIEW_PIXELS: u64 = 512 * 512;

fn chapter() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../chapter")
}

#[derive(Default)]
struct Cli {
    headless: bool,
    timing: bool,
    input: Option<PathBuf>,
    font_dir: Option<PathBuf>,
    body_font: Option<String>,
    input_format: Option<String>,
    assets_dir: Option<PathBuf>,
    allow_content_newlines: bool,
}

fn required_value(
    args: &mut impl Iterator<Item = OsString>,
    flag: &str,
) -> Result<OsString, String> {
    args.next()
        .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
        .ok_or_else(|| format!("{flag} requires a value\n{USAGE}"))
}

fn parse_cli(args: impl Iterator<Item = OsString>) -> Result<Cli, String> {
    let mut rest = args.peekable();
    let cli = Cli {
        headless: rest.next_if(|arg| arg == "--headless").is_some(),
        ..Default::default()
    };
    let mut cli = cli;
    while let Some(arg) = rest.next() {
        match arg.to_string_lossy().as_ref() {
            "--measure" => {
                if cli.timing {
                    return Err(USAGE.into());
                }
                cli.timing = true;
            }
            "--font-dir" => {
                if cli.font_dir.is_some() {
                    return Err(USAGE.into());
                }
                cli.font_dir = Some(PathBuf::from(required_value(&mut rest, "--font-dir")?));
            }
            "--body-font" => {
                if cli.body_font.is_some() {
                    return Err(USAGE.into());
                }
                let value = required_value(&mut rest, "--body-font")?;
                cli.body_font = Some(
                    value
                        .into_string()
                        .map_err(|_| format!("--body-font must be UTF-8\n{USAGE}"))?,
                );
            }
            "--input-format" => {
                if cli.input_format.is_some() {
                    return Err(USAGE.into());
                }
                let value = required_value(&mut rest, "--input-format")?;
                cli.input_format = Some(
                    value
                        .into_string()
                        .map_err(|_| format!("--input-format must be UTF-8\n{USAGE}"))?,
                );
            }
            "--assets-dir" => {
                if cli.assets_dir.is_some() {
                    return Err(USAGE.into());
                }
                cli.assets_dir = Some(PathBuf::from(required_value(&mut rest, "--assets-dir")?));
            }
            "--allow-content-newlines" => {
                if cli.allow_content_newlines {
                    return Err(USAGE.into());
                }
                cli.allow_content_newlines = true;
            }
            value if value.starts_with('-') => return Err(USAGE.into()),
            _ => {
                if cli.input.is_some() {
                    return Err(USAGE.into());
                }
                cli.input = Some(PathBuf::from(arg));
            }
        }
    }
    if cli.timing
        && (cli.input.is_some()
            || cli.input_format.is_some()
            || cli.font_dir.is_some()
            || cli.body_font.is_some()
            || cli.assets_dir.is_some()
            || cli.allow_content_newlines)
    {
        return Err(USAGE.into());
    }
    Ok(cli)
}

enum ParsedInput {
    Typst {
        project: Project,
        local: bool,
    },
    #[cfg(feature = "desktop")]
    Local(crate::project::LocalEditionOptions),
}

fn prepare_input(cli: Cli) -> Result<(ParsedInput, bool, bool, bool), String> {
    let Cli {
        headless,
        timing,
        input,
        font_dir,
        body_font,
        input_format,
        assets_dir,
        allow_content_newlines,
    } = cli;
    let local = input.is_some() || font_dir.is_some();
    if let Some(value) = input_format {
        if input.is_none() {
            return Err(format!("--input-format requires INPUT\n{USAGE}"));
        }
        #[cfg(not(feature = "desktop"))]
        {
            let _ = (
                font_dir,
                body_font,
                assets_dir,
                allow_content_newlines,
                value,
            );
            return Err("local chapter and Markdown inputs require --features desktop".into());
        }
        #[cfg(feature = "desktop")]
        {
            use crate::project::{LocalEditionOptions, LocalInputFormat};
            let format = LocalInputFormat::parse(&value)?;
            let font_dir = font_dir.ok_or_else(|| {
                "local edition inputs require paired --font-dir DIR --body-font FAMILY".to_string()
            })?;
            let body_font = body_font.ok_or_else(|| {
                "local edition inputs require paired --font-dir DIR --body-font FAMILY".to_string()
            })?;
            if allow_content_newlines && format != LocalInputFormat::ChapterJson {
                return Err(
                    "--allow-content-newlines is only valid with --input-format chapter-json"
                        .into(),
                );
            }
            if assets_dir.is_some() && format == LocalInputFormat::Markdown {
                return Err(
                    "--assets-dir is only valid with --input-format chapter-html or chapter-json"
                        .into(),
                );
            }
            return Ok((
                ParsedInput::Local(LocalEditionOptions {
                    input: input.unwrap(),
                    format,
                    font_dir,
                    body_font,
                    assets_dir,
                    allow_content_newlines,
                }),
                headless,
                timing,
                true,
            ));
        }
    }
    if body_font.is_some() || assets_dir.is_some() || allow_content_newlines {
        return Err(USAGE.into());
    }
    let project = match input {
        Some(path) if path.extension().is_some_and(|ext| ext == "typ") => {
            Project::new(path, font_dir)
        }
        Some(_) => {
            return Err(format!(
                "non-Typst input requires explicit --input-format\n{USAGE}"
            ));
        }
        None => Project::new(
            chapter().join("chapter.typ"),
            Some(font_dir.unwrap_or_else(chapter)),
        ),
    };
    Ok((
        ParsedInput::Typst { project, local },
        headless,
        timing,
        local,
    ))
}

#[cfg(feature = "desktop")]
fn probe_local(options: crate::project::LocalEditionOptions) -> Result<(), String> {
    use crate::edition::WebScale;
    let mut edition = crate::project::LocalEdition::new(options)?;
    if let Some(warning) = edition.warning() {
        eprintln!("warning: {warning}");
    }
    println!(
        "Local {} edition: {} | {} pages, {}, {} source bytes, {} image snapshot(s)",
        edition.format().as_str(),
        edition.title(),
        edition.pages(),
        edition.columns().label(),
        edition.source().source_bytes(),
        edition.source().snapshot_count(),
    );
    println!("layout anchors: {}", edition.layout_nodes());
    for scale in WebScale::ALL {
        edition.set_web_scale(scale)?;
        println!(
            "Web {}: {} bytes (print compiles {})",
            scale.label(),
            edition.current_web_bytes(),
            edition.print_compiles()
        );
    }
    edition.set_web_scale(WebScale::Percent100)?;
    println!("memory: {}", edition.memory_report(0).summary());
    probe(edition.project())
}

fn probe(project: Project) -> Result<(), String> {
    let start = Instant::now();
    let mut host = Host::new();
    let mut index = 0;
    let mut count = 1;
    while index < count {
        for zoom in [1.25, 2.] {
            let view = Viewport::new(zoom, 1., [0., 0., 512., 512.]).map_err(|e| e.to_string())?;
            let request = host.submit(&project, index, view, VIEW_PIXELS)?;
            let frame = host.receive(&request)?;
            count = i64::try_from(frame.pages).map_err(|_| "page count overflow")?;
            let (w, h) = frame.raster.size();
            if view
                .request(frame.size, VIEW_PIXELS)
                .map_err(|e| e.to_string())?
                .region
                != Some(frame.region)
                || (w, h) != (frame.region.width, frame.region.height)
                || frame.raster.pixels().len() as u64 != u64::from(w) * u64::from(h) * 4
            {
                return Err("unexpected viewport buffer".into());
            }
            if index == 0 && frame.generation == 1 {
                println!("First frame ready in {:?}", start.elapsed());
                for warning in frame.warnings.iter() {
                    eprintln!("warning: {warning}");
                }
            }
            let center = view.to_page([f64::from(w) / 2., f64::from(h) / 2.], [0., 0.]);
            let ui = view.to_ui(center, [0., 0.]);
            println!(
                "page {}/{count} at {zoom} px/pt, {w}x{h}, center {center:.2?} pt -> {ui:.2?} logical, generation {}, retained {} B",
                index + 1,
                frame.generation,
                frame.retained
            );
        }
        index += 1;
    }
    println!("{:?}", host.shutdown());
    Ok(())
}

// Alternate adjacent device windows to force real updates even on a cache hit.
// Record only delivered results. Fingerprinting and printing are outside timings.
#[derive(Default)]
struct Measurement {
    samples: Vec<[Duration; 6]>,
    fingerprint: u64,
}

impl Measurement {
    fn finished(&self) -> bool {
        self.samples.len() >= 111
    }

    fn view(&self, dpr: f64) -> Result<Viewport, String> {
        let x = 112. + (self.samples.len() % 2) as f64;
        Viewport::new(
            2. / dpr,
            dpr,
            [x + 0.25, 152.25, x + 511.75, 663.75].map(|v| v / dpr),
        )
        .map_err(|e| e.to_string())
    }

    fn record(&mut self, frame: &Display, upload: Option<[Duration; 2]>) -> bool {
        let [input, start, draw, ready] = frame.marks;
        let [copy, submit] = upload.unwrap_or_default();
        let times = [
            start - input,
            draw - start,
            ready - draw,
            copy,
            submit,
            input.elapsed(),
        ];
        for &pixel in frame.raster.pixels().as_chunks::<4>().0 {
            self.fingerprint = (self.fingerprint ^ u64::from(u32::from_le_bytes(pixel)))
                .wrapping_mul(1099511628211);
        }
        if self.samples.is_empty() {
            println!("First request {times:?}, {:?} device px", frame.region);
        }
        self.samples.push(times);
        if !self.finished() {
            return false;
        }
        println!(
            "10 warm-ups, 100 measured, fingerprint {:016x}",
            self.fingerprint
        );
        for (i, name) in ["queue", "prepare", "draw", "convert", "submit", "total"]
            .into_iter()
            .enumerate()
        {
            if upload.is_none() && (3..=4).contains(&i) {
                continue;
            }
            let mut values: Vec<_> = self.samples[11..].iter().map(|row| row[i]).collect();
            values.sort_unstable();
            println!(
                "{name} median {:?}, P95 {:?}",
                (values[49] + values[50]) / 2,
                values[94]
            );
        }
        true
    }
}

fn measure(project: Project) -> Result<(), String> {
    let mut host = Host::new();
    let mut run = Measurement::default();
    loop {
        let key = host.submit(&project, 3, run.view(1.)?, VIEW_PIXELS)?;
        if run.record(&host.receive(&key)?, None) {
            break;
        }
    }
    println!("{:?}", host.shutdown());
    Ok(())
}

fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let cli = parse_cli(args)?;
    let (input, headless, timing, _local) = prepare_input(cli)?;
    match input {
        ParsedInput::Typst { project, local } => {
            if headless {
                return if timing {
                    measure(project)
                } else {
                    probe(project)
                };
            }
            #[cfg(feature = "desktop")]
            return app::open(app::OpenInput::Typst { project, local }, timing);
            #[cfg(not(feature = "desktop"))]
            {
                let _ = local;
                Err(USAGE.into())
            }
        }
        #[cfg(feature = "desktop")]
        ParsedInput::Local(options) => {
            if timing {
                return Err(
                    "--measure is only valid for the bundled or local Typst project".into(),
                );
            }
            if headless {
                probe_local(options)
            } else {
                app::open(app::OpenInput::Local(options), false)
            }
        }
    }
}

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurement_uses_identical_device_pixels_at_fractional_dpr() {
        let run = Measurement::default();
        for dpr in [1., 1.1, 1.25, 1.5, 2.] {
            let req = run
                .view(dpr)
                .unwrap()
                .request((416.6, 544.6), VIEW_PIXELS)
                .unwrap();
            assert_eq!(req.scale, 2.);
            let r = req.region.unwrap();
            assert_eq!((r.x, r.y, r.width, r.height), (112, 152, 512, 512));
        }
    }

    #[test]
    fn validates_cli_before_opening_a_window() {
        let parse = |s: &str| {
            let cli = parse_cli(s.split_whitespace().map(OsString::from))?;
            prepare_input(cli).map(|_| ())
        };
        assert!(parse("").is_ok());
        assert!(parse("input.typ --font-dir fonts").is_ok());
        #[cfg(not(feature = "desktop"))]
        assert!(run(std::iter::empty()).is_err());
        for bad in [
            "--desktop",
            "--measure input.typ",
            "--headless lesson.md",
            "--headless --font-dir",
            "--headless a.typ b.typ",
            "--headless --font-dir a --font-dir b",
            "--headless --oops",
        ] {
            assert!(
                run(bad.split_whitespace().map(OsString::from)).is_err(),
                "{bad}"
            );
        }
    }
}
