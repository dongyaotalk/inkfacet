mod demo;

use inkfacet_render_cpu::render;
use inkfacet_scene::Request;
use std::{env, error::Error, fs, io::Write, path::PathBuf, process::ExitCode};

const HELP: &str = "InkFacet — draw a built-in, hand-positioned geometry page

Usage: inkfacet demo OUTPUT.png [--scale PIXELS_PER_POINT]
       inkfacet --help
       inkfacet --version

Default scale: 1 (960 × 540). Existing files are never overwritten.
This prototype does not read Typst or PDF documents.";

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let command = args.next();
    match command.as_deref().and_then(|s| s.to_str()) {
        Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(());
        }
        Some("--version" | "-V") => {
            println!("inkfacet {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("demo") => {}
        _ => return Err(HELP.into()),
    }
    let path = PathBuf::from(args.next().ok_or(HELP)?);
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err("output must have a .png extension".into());
    }
    let mut request = Request::default();
    if let Some(flag) = args.next() {
        if flag != "--scale" {
            return Err(HELP.into());
        }
        request.scale = args.next().ok_or(HELP)?.to_str().ok_or(HELP)?.parse()?;
        if args.next().is_some() {
            return Err(HELP.into());
        }
    }
    let page = demo::circle_and_chord()?;
    let raster = render(&page, request)?;
    let bytes = raster.png()?;
    let mut file = fs::File::create_new(&path)?;
    if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(error.into());
    }
    let (w, h) = raster.size();
    println!("{} ({w} × {h} px)", path.display());
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("inkfacet: {e}");
            ExitCode::FAILURE
        }
    }
}
