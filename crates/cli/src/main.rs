mod args;
mod book;
mod demo;
mod edition;
mod inspect;
mod output;

use args::{Job, Task};
use inkfacet_render_cpu::{PreparedPage, Raster};
use inkfacet_scene::PageScene;
use std::{env, fs, io, process::ExitCode};

fn load(job: &Job) -> Result<PageScene, String> {
    let Some(input) = &job.input else {
        return demo::circle_and_chord().map_err(|e| format!("demo: {e}"));
    };
    let document =
        inkfacet_import_typst::compile(input, &job.options).map_err(|e| e.to_string())?;
    for warning in &document.warnings {
        eprintln!("warning: {warning}")
    }
    let imported = document
        .import(job.page, job.import)
        .map_err(|e| e.to_string())?;
    Ok(imported.scene)
}

fn draw(job: &Job, scene: PageScene) -> Result<Raster, String> {
    let region = job.request.target(scene.size).map_err(|e| {
        format!(
            "{} × {} pt at {} px/pt: {e}",
            scene.size.0, scene.size.1, job.request.scale
        )
    })?;
    output::check_budget(region, job.limits)?;
    let prepared = PreparedPage::new(&scene).map_err(|e| e.to_string())?;
    drop(scene);
    prepared
        .render_with(job.request, job.limits, |_, _, _| {})
        .map_err(|e| e.to_string())
}

fn run_render(job: Job) -> Result<(), (u8, String)> {
    let path = job.output.display();
    match fs::symlink_metadata(&job.output) {
        Ok(_) => return Err((5, format!("output {path} already exists"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err((5, format!("output {path}: {e}"))),
    }
    let scene = load(&job).map_err(|e| (3, e))?;
    let raster = draw(&job, scene).map_err(|e| (4, format!("render page {}: {e}", job.page)))?;
    output::save(&job.output, &raster).map_err(|e| (5, format!("output {path}: {e}")))?;
    let (w, h) = raster.size();
    println!("{path} ({w} × {h} px)");
    Ok(())
}

fn run() -> Result<(), (u8, String)> {
    let Some(task) =
        args::parse(env::args_os().skip(1)).map_err(|e| (2, format!("arguments: {e}")))?
    else {
        return Ok(());
    };
    match task {
        Task::Render(job) => run_render(job),
        Task::Edition(job) => edition::run(&job),
        Task::Book(job) => book::run(&job),
        Task::Inspect(job) => inspect::run(&job),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, e)) => {
            eprintln!("inkfacet: {e}");
            ExitCode::from(code)
        }
    }
}
