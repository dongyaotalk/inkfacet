use inkfacet_render_cpu::{CancelToken, Generation, Limits, PreparedPage, Session, Surface};
use inkfacet_scene::{Error, Font, Glyph, Item, PageScene, Path, Region, Request};

fn scene() -> PageScene {
    PageScene {
        size: (1024., 1024.),
        background: [255; 4],
        items: vec![
            Item::Fill(
                Path::Circle {
                    center: (260., 260.),
                    radius: 180.,
                },
                [30, 90, 160, 220],
            ),
            Item::Fill(
                Path::Circle {
                    center: (760., 600.),
                    radius: 120.,
                },
                [190, 50, 70, 180],
            ),
        ],
        fonts: vec![],
        images: vec![],
    }
}

fn request(scale: f32, x: u32, y: u32, width: u32, height: u32) -> Request {
    Request {
        scale,
        region: Some(Region {
            x,
            y,
            width,
            height,
        }),
        max_pixels: u64::from(width) * u64::from(height),
    }
}

#[test]
fn pre_cancelled_request_emits_no_events_and_leaves_the_view_untouched() {
    assert_eq!(Error::Cancelled.to_string(), "render cancelled");
    let token = CancelToken::new();
    let clone = token.clone();
    assert!(!clone.is_cancelled());
    token.cancel();
    assert!(clone.is_cancelled());

    let page = PreparedPage::new(&scene()).unwrap();
    let mut view = page.view(Limits::default(), 2 << 20);
    let warm = request(1., 0, 0, 256, 256);
    view.render(warm).unwrap();
    let retained = view.retained_bytes();
    assert_eq!(retained, 280 * 280 * 4);

    let mut events = 0;
    let err = view
        .render_observed_with_cancel(request(1., 256, 256, 512, 512), &token, |_, _, _| {
            events += 1
        })
        .err()
        .unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(events, 0);
    assert_eq!(view.retained_bytes(), retained);

    let mut events = 0;
    let err = page
        .render_with_cancel(
            request(1., 0, 0, 512, 512),
            Limits::default(),
            &token,
            |_, _, _| events += 1,
        )
        .err()
        .unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(events, 0);
}

#[test]
fn cancellation_during_the_first_tile_stops_before_rasterizing_remaining_tiles() {
    let page = PreparedPage::new(&scene()).unwrap();
    let mut view = page.view(Limits::default(), 2 << 20);
    let req = request(1., 0, 0, 1024, 768);
    let token = CancelToken::new();

    let mut events = Vec::new();
    let mut tile_events = 0;
    let err = view
        .render_observed_with_cancel(req, &token, |kind, width, height| {
            events.push((kind, width, height));
            if kind == Surface::Tile {
                tile_events += 1;
                if tile_events == 1 {
                    token.cancel();
                }
            }
        })
        .err()
        .unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(tile_events, 1);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], (Surface::Target, 1024, 768));
    assert_eq!(events[1], (Surface::Tile, 280, 280));
    assert_eq!(view.retained_bytes(), 0);

    let fresh = CancelToken::new();
    let mut retry_tiles = 0;
    let raster = view
        .render_observed_with_cancel(req, &fresh, |kind, _, _| {
            if kind == Surface::Tile {
                retry_tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(retry_tiles, 12);
    assert_eq!(raster.pixels(), page.render(req).unwrap().pixels());
    assert!(view.retained_bytes() <= 2 << 20);
}

#[test]
fn cancellation_after_preflight_keeps_completed_same_scale_tiles_consistent() {
    let page = PreparedPage::new(&scene()).unwrap();
    let mut view = page.view(Limits::default(), 2 << 20);
    let warm = request(1., 0, 0, 512, 512);
    let first = view.render(warm).unwrap();
    let retained = view.retained_bytes();
    assert_eq!(retained, 1_364_224);
    assert_eq!(first.pixels(), page.render(warm).unwrap().pixels());

    let token = CancelToken::new();
    let mut events = 0;
    let err = view
        .render_observed_with_cancel(request(1., 0, 0, 768, 768), &token, |kind, _, _| {
            events += 1;
            if kind == Surface::Target {
                token.cancel();
            }
        })
        .err()
        .unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(events, 1);
    assert_eq!(view.retained_bytes(), retained);
    assert!(view.retained_bytes() <= 2 << 20);

    let fresh = CancelToken::new();
    let mut tiles = 0;
    let raster = view
        .render_observed_with_cancel(request(1., 0, 0, 768, 768), &fresh, |kind, _, _| {
            if kind == Surface::Tile {
                tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(tiles, 5);
    assert_eq!(
        raster.pixels(),
        page.render(request(1., 0, 0, 768, 768)).unwrap().pixels()
    );
    assert!(view.retained_bytes() <= 2 << 20);
}

#[test]
fn generations_invalidate_stale_tickets_and_guard_commits() {
    let mut page = scene();
    page.fonts.push(Font {
        index: 0,
        bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
    });
    page.items.push(Item::Glyphs {
        font: 0,
        size: 18.,
        color: [0, 0, 0, 255],
        glyphs: vec![
            Glyph {
                id: 108,
                baseline: (36., 180.),
            },
            Glyph {
                id: 108,
                baseline: (300., 320.),
            },
        ],
    });
    let prepared = PreparedPage::new(&page).unwrap();
    let limits = Limits::default();
    let capacity = 2 << 20;
    let mut session = Session::new(&prepared, limits, capacity);

    let t1 = session.next_ticket();
    assert_eq!(t1.generation(), Generation(1));
    let req1 = request(1., 0, 0, 512, 512);
    let mut tiles = 0;
    let frame1 = session
        .render_observed(&t1, req1, |kind, _, _| {
            if kind == Surface::Tile {
                tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(tiles, 4);
    let frame1 = session.commit(&t1, frame1).unwrap();
    assert_eq!(frame1.generation(), Generation(1));
    assert_eq!(
        frame1.raster().pixels(),
        prepared.render(req1).unwrap().pixels()
    );
    assert_eq!(session.active().unwrap().generation(), Generation(1));
    let retained_scale1 = session.retained_bytes();
    assert!(retained_scale1 > 0 && retained_scale1 <= capacity);

    let t2 = session.next_ticket();
    assert_eq!(t2.generation(), Generation(2));
    assert!(t1.is_cancelled());
    assert!(!t2.is_cancelled());
    let mut stale_events = 0;
    let err = session
        .render_observed(&t1, req1, |_, _, _| stale_events += 1)
        .err()
        .unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(stale_events, 0);
    assert_eq!(session.retained_bytes(), retained_scale1);
    assert_eq!(session.active().unwrap().generation(), Generation(1));

    let req2 = request(2., 0, 0, 512, 512);
    let mut tiles = 0;
    let frame2 = session
        .render_observed(&t2, req2, |kind, _, _| {
            if kind == Surface::Tile {
                tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(tiles, 4);
    let frame2 = session.commit(&t2, frame2).unwrap();
    assert_eq!(
        frame2.raster().pixels(),
        prepared.render(req2).unwrap().pixels()
    );
    assert_eq!(session.active().unwrap().generation(), Generation(2));
    assert_eq!(session.active().unwrap().request().scale, 2.);
    let retained_scale2 = session.retained_bytes();
    assert!(retained_scale2 > 0 && retained_scale2 <= capacity);

    let t3 = session.next_ticket();
    assert_eq!(t3.generation(), Generation(3));
    assert!(t2.is_cancelled());
    let req4 = request(4., 0, 0, 512, 512);
    let frame3 = session.render(&t3, req4).unwrap();
    let frame3 = session.commit(&t3, frame3).unwrap();
    assert_eq!(
        frame3.raster().pixels(),
        prepared.render(req4).unwrap().pixels()
    );
    assert_eq!(session.active().unwrap().generation(), Generation(3));
    assert_eq!(session.active().unwrap().request().scale, 4.);
    let retained_scale4 = session.retained_bytes();
    assert!(retained_scale4 > 0 && retained_scale4 <= capacity);

    let mut stale_events = 0;
    let err = session
        .render_observed(&t2, req2, |_, _, _| stale_events += 1)
        .err()
        .unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(stale_events, 0);
    assert_eq!(session.retained_bytes(), retained_scale4);
    assert_eq!(session.active().unwrap().request().scale, 4.);

    let t4 = session.next_ticket();
    let mut hit_tiles = 0;
    let frame4 = session
        .render_observed(&t4, req4, |kind, _, _| {
            if kind == Surface::Tile {
                hit_tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(hit_tiles, 0);
    let t5 = session.next_ticket();
    assert!(t4.is_cancelled());
    let err = session.commit(&t4, frame4).err().unwrap();
    assert_eq!(err, Error::Cancelled);
    assert_eq!(session.active().unwrap().generation(), Generation(3));
    assert_eq!(session.retained_bytes(), retained_scale4);

    let mut hit_tiles = 0;
    let frame5 = session
        .render_observed(&t5, req4, |kind, _, _| {
            if kind == Surface::Tile {
                hit_tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(hit_tiles, 0);
    session.commit(&t5, frame5).unwrap();
    assert_eq!(session.active().unwrap().generation(), Generation(5));

    let t6 = session.next_ticket();
    let pan = request(4., 256, 0, 512, 512);
    let mut pan_tiles = 0;
    let frame6 = session
        .render_observed(&t6, pan, |kind, _, _| {
            if kind == Surface::Tile {
                pan_tiles += 1;
            }
        })
        .unwrap();
    assert_eq!(pan_tiles, 2);
    assert_eq!(
        frame6.raster().pixels(),
        prepared.render(pan).unwrap().pixels()
    );
    session.commit(&t6, frame6).unwrap();
    assert_eq!(session.active().unwrap().generation(), Generation(6));
    assert!(session.retained_bytes() <= capacity);
    assert!(session.retained_bytes() <= limits.max_work_bytes);
}

#[test]
fn same_generation_does_not_make_tickets_or_frames_interchangeable() {
    let page = PreparedPage::new(&scene()).unwrap();
    let mut other = scene();
    other.background = [0, 0, 0, 255];
    let other = PreparedPage::new(&other).unwrap();

    for source in [&page, &other] {
        for scale in [1.25, 2.] {
            let mut a = Session::new(source, Limits::default(), 2 << 20);
            let mut b = Session::new(&page, Limits::default(), 2 << 20);
            let a1 = a.next_ticket();
            let b1 = b.next_ticket();
            assert_eq!(a1.generation(), Generation(1));
            assert_eq!(a1.generation(), b1.generation());

            // Keep a distinct committed region so a mistaken commit is observable.
            let warm = request(scale, 256, 256, 128, 128);
            let initial = b.render(&b1, warm).unwrap();
            b.commit(&b1, initial).unwrap();
            let req = request(scale, 256, 256, 256, 256);
            let frame_a = a.render(&a1, req).unwrap();
            let frame_b = b.render(&b1, req).unwrap();
            let retained = b.retained_bytes();
            assert!(retained > 0);

            let render = b.render(&a1, req).map(|_| ());
            let foreign_frame = b.commit(&b1, frame_a).map(|_| ());
            let foreign_ticket = b.commit(&a1, frame_b).map(|_| ());
            assert_eq!(
                [render, foreign_frame, foreign_ticket],
                [
                    Err(Error::Cancelled),
                    Err(Error::Cancelled),
                    Err(Error::Cancelled)
                ]
            );

            // Entering the view at a different scale would evict the warm tile.
            let mut events = 0;
            let zoom = request(3., 0, 0, 256, 256);
            let rejected = b.render_observed(&a1, zoom, |_, _, _| events += 1);
            assert_eq!(rejected.err(), Some(Error::Cancelled));
            assert_eq!(events, 0);
            assert_eq!(b.retained_bytes(), retained);
            let active = b.active().unwrap();
            assert_eq!(active.generation(), b1.generation());
            assert_eq!(active.request().scale, warm.scale);
            assert_eq!(active.request().region, warm.region);
            assert_eq!(active.request().max_pixels, warm.max_pixels);

            let clone = b1.clone();
            let mut tiles = 0;
            let frame = b
                .render_observed(&clone, req, |kind, _, _| {
                    if kind == Surface::Tile {
                        tiles += 1;
                    }
                })
                .unwrap();
            assert_eq!(tiles, 0);
            let frame = b.commit(&b1, frame).unwrap();
            assert_eq!(frame.raster().pixels(), page.render(req).unwrap().pixels());
            assert_eq!(b.active().unwrap().request().region, req.region);
        }
    }
}

#[test]
fn cancelling_a_cloned_ticket_invalidates_its_frame_but_not_another_session() {
    let page = PreparedPage::new(&scene()).unwrap();
    let mut a = Session::new(&page, Limits::default(), 0);
    let mut b = Session::new(&page, Limits::default(), 0);
    let a1 = a.begin();
    let b1 = b.begin();
    let req = request(1.25, 256, 256, 256, 256);
    let frame = a.render(&a1, req).unwrap();
    a1.clone().cancel();
    assert_eq!(a.commit(&a1, frame).err(), Some(Error::Cancelled));
    assert_eq!(a.render(&a1, req).err(), Some(Error::Cancelled));
    assert!(a.active().is_none());
    let frame = b.render(&b1, req).unwrap();
    b.commit(&b1.clone(), frame).unwrap();
}

#[test]
fn session_budgets_remain_strict_and_do_not_emit_surface_events_on_rejection() {
    let page = PreparedPage::new(&scene()).unwrap();
    let req = request(1., 256, 256, 256, 256);
    let cell = 304 * 304;
    let target = 256 * 256 * 4;
    let peak = target + 4 * cell;

    let exact = Limits {
        max_surface_bytes: 4 * cell,
        max_work_bytes: peak,
    };
    let mut session = Session::new(&page, exact, 1 << 20);
    let ticket = session.next_ticket();
    let frame = session.render(&ticket, req).unwrap();
    assert_eq!(frame.raster().size(), (256, 256));
    session.commit(&ticket, frame).unwrap();

    let surface = Limits {
        max_surface_bytes: 4 * cell - 1,
        max_work_bytes: peak,
    };
    let mut session = Session::new(&page, surface, 1 << 20);
    let ticket = session.next_ticket();
    let mut events = 0;
    let err = session
        .render_observed(&ticket, req, |_, _, _| events += 1)
        .err()
        .unwrap();
    assert_eq!(
        err,
        Error::SurfaceBudget {
            requested: 4 * cell,
            limit: 4 * cell - 1
        }
    );
    assert_eq!(events, 0);
    assert_eq!(session.retained_bytes(), 0);

    let work = Limits {
        max_surface_bytes: 4 * cell,
        max_work_bytes: peak - 1,
    };
    let mut session = Session::new(&page, work, 1 << 20);
    let ticket = session.next_ticket();
    let mut events = 0;
    let err = session
        .render_observed(&ticket, req, |_, _, _| events += 1)
        .err()
        .unwrap();
    assert_eq!(
        err,
        Error::WorkBudget {
            requested: peak,
            limit: peak - 1
        }
    );
    assert_eq!(events, 0);
    assert_eq!(session.retained_bytes(), 0);
}
