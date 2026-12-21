//! One workload per process so RSS cannot leak across routes.
use crate::{official, replay, viewport, world};
use inkfacet_render_cpu::{PreparedPage, render};
use inkfacet_scene::Request;
use std::{hint::black_box, time::Instant};

fn timed<T>(f: impl FnOnce() -> T) -> (T, u128) {
    let start = Instant::now();
    let result = black_box(f());
    (result, start.elapsed().as_nanos())
}

fn series(mut draw: impl FnMut(u32), zoom: bool) -> String {
    let step = |i: usize| if zoom { [1, 2, 4, 2][i % 4] } else { 2 };
    for i in 0..5 {
        draw(step(i));
    }
    (0..50)
        .map(|i| timed(|| draw(step(i))).1.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn record<T>(
    start: Instant,
    compile: u128,
    import: u128,
    drop_ns: u128,
    mut draw: impl FnMut(u32) -> T,
    encode: impl FnOnce(&T) -> Vec<u8>,
) {
    let (first, cold) = timed(|| draw(2));
    let (bytes, png) = timed(|| encode(&first));
    let total = start.elapsed().as_nanos();
    assert!(!bytes.is_empty());
    drop((bytes, first));
    let mut one = |scale| drop(black_box(draw(scale)));
    let fixed = series(&mut one, false);
    let zoom = series(one, true);
    println!("{compile}\t{import}\t{drop_ns}\t{cold}\t{png}\t{total}\t{fixed}\t{zoom}");
}

pub fn run(mode: &str) {
    let start = Instant::now();
    if matches!(mode, "large" | "pan") {
        let (scene, setup) = timed(|| PreparedPage::new(&viewport::fixture(true, "all")).unwrap());
        let mut view = scene.view(Default::default(), 4 << 20);
        record(
            start,
            0,
            setup,
            0,
            |step| {
                // Hold the scale at four. Switch origins on the zoom series.
                let region = Some(viewport::large_region(step != 2));
                let req = Request {
                    region,
                    ..viewport::LARGE
                };
                if mode == "pan" {
                    view.render(req)
                } else {
                    scene.render(req)
                }
                .unwrap()
            },
            |r| r.png().unwrap(),
        );
        return;
    }
    let (page, compile) = timed(|| world::compile(world::CHORD));
    match mode {
        "prepared" | "view" => {
            let (scene, setup) = timed(|| PreparedPage::new(&replay::extract(&page)).unwrap());
            let (_, release) = timed(|| {
                drop(page);
                typst::comemo::evict(0);
            });
            let mut view = scene.view(Default::default(), 4 << 20);
            record(
                start,
                compile,
                setup,
                release,
                |scale| {
                    let req = Request {
                        scale: scale as f32,
                        region: Some(replay::column(scale)),
                        ..Default::default()
                    };
                    if mode == "view" {
                        view.render(req)
                    } else {
                        scene.render(req)
                    }
                    .unwrap()
                },
                |r| r.png().unwrap(),
            );
        }
        "owned" => {
            let (scene, import) = timed(|| replay::extract(&page));
            let (_, release) = timed(|| {
                drop(page);
                typst::comemo::evict(0);
            });
            record(
                start,
                compile,
                import,
                release,
                |scale| {
                    render(
                        &scene,
                        Request {
                            scale: scale as f32,
                            region: Some(replay::column(scale)),
                            ..Default::default()
                        },
                    )
                    .unwrap()
                },
                |r| r.png().unwrap(),
            );
        }
        "full" | "window" => {
            record(
                start,
                compile,
                0,
                0,
                |s| {
                    let r = replay::column(s);
                    let scale = s.into();
                    if mode == "full" {
                        replay::crop(&official(&page, scale), r)
                    } else {
                        official(&viewport::window(&page, r, scale), scale)
                    }
                },
                |pix| pix.encode_png().unwrap(),
            );
        }
        _ => panic!("unknown measurement route"),
    }
}
