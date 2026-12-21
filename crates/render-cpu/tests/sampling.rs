use inkfacet_render_cpu::{PreparedPage, Surface, render};
use inkfacet_scene::{Affine, Image, Item, PageScene, Path, Region, Request};

fn strip(width: f32, x: f32) -> PageScene {
    PageScene {
        size: (520., 12.),
        background: [0; 4],
        fonts: vec![],
        images: vec![Image {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 0, 0],
        }],
        items: vec![Item::SmoothImage {
            image: 0,
            origin: (x, 0.),
            size: (width, 12.),
        }],
    }
}

#[test]
fn fractional_translation_clip_and_source_over() {
    let mut page = strip(2., 0.5);
    // The second pixel samples exactly between the two texel centers.
    let r = render(&page, Request::default()).unwrap();
    assert_eq!(&r.pixels()[4..8], &[128, 0, 0, 128]);
    page.background = [0, 0, 255, 255];
    page.items = vec![Item::Clip(
        Path::Polyline {
            points: vec![(1., 0.), (2., 0.), (2., 2.), (1., 2.)],
            closed: true,
        },
        page.items,
    )];
    let r = render(&page, Request::default()).unwrap();
    assert_eq!(&r.pixels()[..4], &[0, 0, 255, 255]);
    assert_eq!(&r.pixels()[4..8], &[128, 0, 128, 255]);
    assert_eq!(&r.pixels()[8..12], &[0, 0, 255, 255]);
}

#[test]
fn fractional_shrink_weights_and_reflected_axes() {
    let mut page = strip(1.5, 0.);
    // First footprint is [0, 4/3), three quarters red.
    let r = render(&page, Request::default()).unwrap();
    assert_eq!(&r.pixels()[..4], &[191, 0, 0, 191]);
    page.items = vec![Item::Group {
        transform: Affine([-1., 0., 0., 1., 10., 0.]),
        items: page.items,
    }];
    let r = render(&page, Request::default()).unwrap();
    assert_eq!(&r.pixels()[36..40], &[191, 0, 0, 191]);
}

#[test]
fn subpixel_origin_has_one_continuous_ramp_across_grid() {
    let scene = strip(512., 0.25);
    let page = PreparedPage::new(&scene).unwrap();
    let full = page.render(Request::default()).unwrap();
    for x in [0, 255, 256, 257, 510] {
        let local = page
            .render(Request {
                region: Some(Region {
                    x,
                    y: 3,
                    width: 9,
                    height: 1,
                }),
                ..Default::default()
            })
            .unwrap();
        let start = (3 * 520 + x) as usize * 4;
        assert_eq!(local.pixels(), &full.pixels()[start..start + 36]);
    }
    for x in 128..384 {
        let red = (255. * (384.25 - (x as f64 + 0.5)) / 256.).round() as u8;
        assert_eq!(&full.pixels()[4 * x..4 * x + 4], &[red, 0, 0, red], "x={x}");
    }
}

#[test]
fn large_magnification_never_requests_a_scaled_texture() {
    let mut scene = strip(16384., 0.);
    scene.size = (16384., 16384.);
    if let Item::SmoothImage { size, .. } = &mut scene.items[0] {
        size.1 = 16384.;
    }
    let r = PreparedPage::new(&scene)
        .unwrap()
        .render_with(
            Request {
                region: Some(Region {
                    x: 8064,
                    y: 8064,
                    width: 256,
                    height: 256,
                }),
                max_pixels: 65536,
                ..Default::default()
            },
            Default::default(),
            |kind, w, h| {
                assert_ne!(kind, Surface::Mask);
                assert!(w <= 304 && h <= 304);
            },
        )
        .unwrap();
    assert_eq!(r.size(), (256, 256));
    assert!(r.pixels()[0] > r.pixels()[255 * 4]);
}

#[test]
fn rotated_strip_interpolates_along_its_local_axis() {
    let mut page = strip(4., 0.);
    page.items = vec![Item::Group {
        transform: Affine([0., 1., -1., 0., 12., 0.]),
        items: page.items,
    }];
    let r = render(&page, Request::default()).unwrap();
    let alpha = |y: usize| r.pixels()[(y * 520 + 5) * 4 + 3];
    assert!(alpha(1).abs_diff(191) <= 1 && alpha(2).abs_diff(64) <= 1);
}
