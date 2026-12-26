mod host;
mod viewport;

use host::{Host, Project};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};
use viewport::Viewport;

const USAGE: &str = "usage: inkfacet-viewer --headless [INPUT.typ] [--font-dir DIR]";
const VIEW_PIXELS: u64 = 512 * 512;

fn chapter() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../chapter")
}

fn project(mut args: impl Iterator<Item = OsString>) -> Result<Project, String> {
    if args.next().as_deref() != Some("--headless".as_ref()) {
        return Err(USAGE.into());
    }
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
            if (w, h) != (frame.region.width, frame.region.height)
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

fn main() -> ExitCode {
    match project(std::env::args_os().skip(1)).and_then(probe) {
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
    fn requires_explicit_headless_mode_and_valid_single_paths() {
        let parse = |s: &str| project(s.split_whitespace().map(OsString::from));
        assert!(parse("--headless").is_ok());
        assert!(parse("--headless input.typ --font-dir fonts").is_ok());
        for bad in [
            "",
            "--desktop",
            "--headless lesson.md",
            "--headless --font-dir",
            "--headless a.typ b.typ",
            "--headless --font-dir a --font-dir b",
            "--headless --oops",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
