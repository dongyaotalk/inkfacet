#[cfg(feature = "desktop")]
mod app;
#[cfg(feature = "desktop")]
mod edition;
mod host;
#[cfg(feature = "desktop")]
mod interaction;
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

const USAGE: &str = "usage: inkfacet-viewer [--headless] [INPUT.typ [--font-dir DIR] | --measure]\nWindow mode requires --features desktop";
const VIEW_PIXELS: u64 = 512 * 512;

fn chapter() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../chapter")
}

fn project(mut args: impl Iterator<Item = OsString>) -> Result<Project, String> {
    let mut file = None;
    let mut fonts = None;
    while let Some(arg) = args.next() {
        if arg == "--font-dir" && fonts.is_none() {
            let dir = args
                .next()
                .filter(|d| !d.is_empty() && !d.to_string_lossy().starts_with("--"))
                .ok_or(USAGE)?;
            fonts = Some(PathBuf::from(dir));
        } else if file.is_none()
            && !arg.to_string_lossy().starts_with('-')
            && Path::new(&arg).extension().is_some_and(|ext| ext == "typ")
        {
            file = Some(PathBuf::from(arg));
        } else {
            return Err(USAGE.into());
        }
    }
    Ok(match file {
        Some(path) => Project::new(path, fonts),
        None => Project::new(
            chapter().join("chapter.typ"),
            Some(fonts.unwrap_or_else(chapter)),
        ),
    })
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
    let mut args = args.peekable();
    let headless = args.next_if(|a| a == "--headless").is_some();
    let timing = args.next_if(|a| a == "--measure").is_some();
    if timing && args.peek().is_some() {
        return Err(USAGE.into());
    }
    let local = args.peek().is_some();
    let input = project(args)?;
    if headless {
        return if timing { measure(input) } else { probe(input) };
    }
    #[cfg(feature = "desktop")]
    return app::open(input, local, timing);
    #[cfg(not(feature = "desktop"))]
    {
        let _ = local;
        Err(USAGE.into())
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
        let parse = |s: &str| project(s.split_whitespace().map(OsString::from));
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
