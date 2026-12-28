//! Small public example for emitting a deterministic EPUB 3.3 edition.
//!
//! Only the repository's public restricted Markdown subset and controlled
//! static PNG resources are accepted. Publication metadata is required from the
//! command line; the example never substitutes the current clock.

use inkfacet_content::{Block, EpubMetadata, EpubResource, ImagePath, Theme, emit_epub, parse};
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "\
Usage: cargo run --locked -p inkfacet-content --example epub -- INPUT.md OUTPUT.epub \\
  --identifier ID --title TITLE --language LANG --modified TIMESTAMP

Emit a deterministic reflowable EPUB 3.3 package from restricted Chinese Markdown.

Arguments:
  INPUT.md             Restricted Markdown source with explicit content IDs
  OUTPUT.epub          New output package path; existing files are never overwritten
  --identifier ID      Non-empty unique publication identifier
  --title TITLE        Non-empty publication title
  --language LANG      BCP 47 language tag, for example zh-CN or en
  --modified TIMESTAMP Valid UTC publication modification time, e.g. 2026-12-28T00:00:00Z
  -h, --help           Show this help

Referenced static PNGs are read relative to INPUT.md and validated as image/png.
Animated PNG, ICC profiles, JPEG, remote paths and path traversal are rejected.
";

struct Options {
    input: PathBuf,
    output: PathBuf,
    metadata: EpubMetadata,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            eprintln!("epub example: {message}");
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), (u8, String)> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{USAGE}");
        return Ok(());
    }
    let options = parse_args(&args)?;
    let source = fs::read_to_string(&options.input).map_err(|error| {
        (
            1,
            format!("cannot read {}: {error}", options.input.display()),
        )
    })?;
    let document = parse(&source).map_err(|error| (1, format!("parse error: {error}")))?;

    let base = options.input.parent().unwrap_or_else(|| Path::new("."));
    let mut paths: Vec<ImagePath> = Vec::new();
    for section in &document.sections {
        for block in &section.blocks {
            if let Block::Figure(figure) = block
                && !paths.contains(&figure.path)
            {
                paths.push(figure.path.clone());
            }
        }
    }
    let mut resources = Vec::with_capacity(paths.len());
    for path in paths {
        let source_path = base.join(path.as_str());
        let bytes = fs::read(&source_path)
            .map_err(|error| (1, format!("cannot read {}: {error}", source_path.display())))?;
        let resource = EpubResource::png(path.clone(), bytes)
            .map_err(|error| (1, format!("invalid resource {}: {error}", path.as_str())))?;
        resources.push(resource);
    }

    let edition = emit_epub(&document, &options.metadata, &Theme::default(), &resources)
        .map_err(|error| (1, format!("emit error: {error}")))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&options.output)
        .map_err(|error| {
            (
                1,
                format!("cannot create {}: {error}", options.output.display()),
            )
        })?;
    if let Err(error) = output
        .write_all(&edition.bytes)
        .and_then(|()| output.sync_all())
    {
        let _ = fs::remove_file(&options.output);
        return Err((
            1,
            format!("cannot write {}: {error}", options.output.display()),
        ));
    }
    println!(
        "wrote {} ({} bytes, {} layout nodes)",
        options.output.display(),
        edition.bytes.len(),
        edition.layout.nodes.len()
    );
    Ok(())
}

fn parse_args(args: &[String]) -> Result<Options, (u8, String)> {
    let mut positionals = Vec::new();
    let mut identifier = None;
    let mut title = None;
    let mut language = None;
    let mut modified = None;
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        match argument.as_str() {
            "--identifier" => {
                identifier = Some(take_value(args, &mut index, "--identifier")?);
            }
            "--title" => {
                title = Some(take_value(args, &mut index, "--title")?);
            }
            "--language" => {
                language = Some(take_value(args, &mut index, "--language")?);
            }
            "--modified" => {
                modified = Some(take_value(args, &mut index, "--modified")?);
            }
            value if value.starts_with('-') => {
                return Err((2, format!("unknown option {value}; use --help")));
            }
            value => positionals.push(value.to_string()),
        }
        index += 1;
    }
    if positionals.len() != 2 {
        return Err((
            2,
            "expected INPUT.md and OUTPUT.epub; use --help".to_string(),
        ));
    }
    let missing = |flag: &str| (2, format!("missing required option {flag}; use --help"));
    let metadata = EpubMetadata {
        identifier: identifier.ok_or_else(|| missing("--identifier"))?,
        title: title.ok_or_else(|| missing("--title"))?,
        language: language.ok_or_else(|| missing("--language"))?,
        modified: modified.ok_or_else(|| missing("--modified"))?,
    };
    Ok(Options {
        input: PathBuf::from(&positionals[0]),
        output: PathBuf::from(&positionals[1]),
        metadata,
    })
}

fn take_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, (u8, String)> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| (2, format!("option {flag} requires a value; use --help")))
}
