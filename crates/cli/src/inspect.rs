use crate::args::InspectJob;
use inkfacet_edition_input::{
    AssetLimits, AssetLoader, FontCoverageLimits, MAX_DIAGNOSTICS, MAX_HTML_BYTES,
    check_font_coverage, collect_visible_nodes, load_chapter_file,
};
use std::{
    collections::HashSet,
    io::{self, Write},
    path::{Path, PathBuf},
};

enum Problem {
    Missing {
        group: String,
        part: usize,
        path: String,
    },
    Other {
        group: String,
        part: usize,
        path: String,
        error: String,
    },
}

impl Problem {
    fn render(&self) -> String {
        match self {
            Self::Missing { group, part, path } => {
                format!("missing: group={group:?} part={part} path={path:?}")
            }
            Self::Other {
                group,
                part,
                path,
                error,
            } => format!("problem: group={group:?} part={part} path={path:?}: {error}"),
        }
    }
}

fn print_structure(job: &InspectJob, loaded: &inkfacet_edition_input::LoadedChapter) {
    let document = &loaded.document;
    let mut nodes = 0_usize;
    let mut paragraphs = 0_usize;
    let mut groups = 0_usize;
    let mut levels = 0_u8;
    let mut unique = HashSet::new();
    for node in document.walk() {
        nodes += 1;
        match node.kind() {
            inkfacet_content::ChapterNodeKind::Section => {}
            inkfacet_content::ChapterNodeKind::Paragraph => paragraphs += 1,
            inkfacet_content::ChapterNodeKind::ImageTable => groups += 1,
        }
    }
    for section in document.sections() {
        levels = levels.max(section.level());
    }
    let mut references = 0_usize;
    for reference in document.image_references() {
        references += 1;
        unique.insert(reference.path().as_str().to_owned());
    }
    println!("structure: ok");
    println!("input_format: {}", job.format.as_str());
    println!("allow_content_newlines: {}", job.allow_content_newlines);
    match loaded.warning {
        Some(warning) => println!(
            "newline-warning: count={} first=bytes {}..{}",
            warning.count,
            warning.first.start(),
            warning.first.end()
        ),
        None => println!("newline-warning: none"),
    }
    println!("levels: {levels}");
    println!("sections: {}", document.sections().len());
    println!("nodes: {nodes}");
    println!("paragraphs: {paragraphs}");
    println!("groups: {groups}");
    println!("references: {references}");
    println!("unique_resources: {}", unique.len());
    println!("outline:");
    for section in document.sections() {
        let indent = "  ".repeat(usize::from(section.level().saturating_sub(1)));
        println!(
            "{indent}- level={} key={:?} blocks={}",
            section.level(),
            section.key(),
            section.blocks().len()
        );
    }
    let _ = io::stdout().flush();
}

fn asset_root(job: &InspectJob) -> PathBuf {
    job.assets_dir.clone().unwrap_or_else(|| {
        job.input
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    })
}

pub fn run(job: &InspectJob) -> Result<(), (u8, String)> {
    let loaded = load_chapter_file(
        &job.input,
        job.format,
        job.allow_content_newlines,
        job.max_input_bytes,
    )
    .map_err(|error| (3, error))?;
    print_structure(job, &loaded);
    if job.structure_only {
        println!("assets=unchecked");
        println!("fonts=unchecked");
        return Ok(());
    }

    let root = asset_root(job);
    let limits = AssetLimits {
        max_input_bytes: loaded.remaining_input_bytes,
        max_resource_bytes: job.max_resource_bytes,
        max_html_bytes: MAX_HTML_BYTES,
    };
    let mut loader = match AssetLoader::new(&root, limits) {
        Ok(loader) => loader,
        Err(error) => {
            println!("assets=failed");
            println!("fonts=unchecked");
            return Err((3, format!("asset check: {error}")));
        }
    };
    let mut problems = Vec::new();
    for reference in loaded.document.image_references() {
        match loader.resolve_reference(reference.path()) {
            Ok(_) => {}
            Err(error) => {
                let group = reference.table_key().to_owned();
                let part = reference.ordinal();
                let path = reference.path().as_str().to_owned();
                if error.is_missing() {
                    problems.push(Problem::Missing { group, part, path });
                } else {
                    problems.push(Problem::Other {
                        group,
                        part,
                        path,
                        error: error.to_string(),
                    });
                }
            }
        }
    }
    if !problems.is_empty() {
        println!("assets=failed");
        let total = problems.len();
        let shown = total.min(MAX_DIAGNOSTICS);
        for problem in &problems[..shown] {
            println!("{}", problem.render());
        }
        let missing = problems
            .iter()
            .filter(|problem| matches!(problem, Problem::Missing { .. }))
            .count();
        println!(
            "diagnostics: total={total} missing={missing} shown={shown} omitted={}",
            total - shown
        );
        println!("fonts=unchecked");
        let first = problems
            .first()
            .map(Problem::render)
            .unwrap_or_else(|| "image problem".into());
        return Err((
            3,
            format!("inspect found {total} image problem(s); first: {first}"),
        ));
    }
    println!("assets=checked");
    println!(
        "assets-summary: unique={} references={}",
        loader.snapshots().len(),
        loaded.document.image_references().count()
    );

    match (&job.font_dir, &job.body_font) {
        (Some(font_dir), Some(family)) => {
            let nodes = collect_visible_nodes(&loaded.document);
            let font_limits = FontCoverageLimits {
                max_input_bytes: loader.remaining_input_bytes(),
                max_resource_bytes: loader.remaining_resource_bytes(),
                ..FontCoverageLimits::default()
            };
            let report = match check_font_coverage(font_dir, family, &nodes, font_limits) {
                Ok(report) => report,
                Err(error) => {
                    println!("fonts=failed");
                    return Err((3, format!("font preflight: {error}")));
                }
            };
            println!("fonts=checked");
            println!(
                "font-preflight: cmap coverage only; shaping, layout and system fallback are not checked"
            );
            println!(
                "font: family={:?} file={:?} face={} loaded_faces={} unique_chars={} missing_chars={}",
                report.family,
                report.font_file,
                report.face_index,
                report.loaded_faces,
                report.unique_chars,
                report.missing_chars
            );
            if report.missing_chars > 0 {
                for missing in &report.missing {
                    println!(
                        "missing-char: U+{:04X} {:?} node={:?} kind={} key={:?}",
                        missing.codepoint,
                        missing.character,
                        missing.node_id,
                        missing.node_kind,
                        missing.node_key
                    );
                }
                println!(
                    "font-summary: unique_chars={} missing_chars={} shown={} omitted={}",
                    report.unique_chars,
                    report.missing_chars,
                    report.missing.len(),
                    report.missing_omitted
                );
                let first = report
                    .missing
                    .first()
                    .map(|missing| format!("U+{:04X}", missing.codepoint))
                    .unwrap_or_else(|| "unknown".into());
                return Err((
                    3,
                    format!(
                        "font preflight: {} missing character(s) in family {:?} (first: {first})",
                        report.missing_chars, report.family
                    ),
                ));
            }
            println!(
                "font-summary: unique_chars={} missing_chars=0 shown=0 omitted=0",
                report.unique_chars
            );
        }
        (None, None) => println!("fonts=unchecked"),
        _ => {
            return Err((
                2,
                "arguments: --font-dir and --body-font must be supplied together".into(),
            ));
        }
    }
    Ok(())
}
