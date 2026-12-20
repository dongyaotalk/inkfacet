use inkfacet_render_cpu::{Raster, render};
use inkfacet_scene::*;

const RED: Color = [208, 20, 6, 255];
const CLEAR: Color = [0; 4];

fn scene(items: Vec<Item>) -> PageScene {
    PageScene {
        size: (32., 24.),
        background: CLEAR,
        items,
        fonts: vec![],
        images: vec![],
    }
}

fn pixel(raster: &Raster, x: u32, y: u32) -> &[u8] {
    let start = (4 * (raster.size().0 * y + x)) as usize;
    &raster.pixels()[start..start + 4]
}

fn circle(x: f32, r: f32) -> Path {
    Path::Circle {
        center: (x, 12.),
        radius: r,
    }
}

#[test]
fn nested_clips_intersect_then_restore_state() {
    let page = scene(vec![
        Item::Clip(
            circle(12., 8.),
            vec![Item::Clip(
                circle(20., 8.),
                vec![Item::Fill(circle(16., 40.), RED)],
            )],
        ),
        Item::Fill(circle(29., 2.), RED),
    ]);
    let out = render(&page, Request::default()).unwrap();
    assert_eq!(pixel(&out, 16, 12), RED);
    assert_eq!(pixel(&out, 8, 12), CLEAR);
    assert_eq!(pixel(&out, 24, 12), CLEAR);
    assert_eq!(pixel(&out, 29, 12), RED);
}

#[test]
fn premultiplies_once_and_preserves_paint_order() {
    let page = scene(vec![
        Item::Fill(circle(12., 8.), RED),
        Item::Fill(circle(20., 8.), [0, 0, 255, 128]),
    ]);
    let out = render(&page, Request::default()).unwrap();
    assert_eq!(pixel(&out, 23, 12), [0, 0, 128, 128]);
    assert_eq!(pixel(&out, 16, 12), [104, 10, 131, 255]);
    let png = tiny_skia::Pixmap::decode_png(&out.png().unwrap()).unwrap();
    assert_eq!(png.pixel(23, 12).unwrap().blue(), 128);
}

#[test]
fn oversized_page_supports_a_bounded_viewport() {
    let mut page = scene(vec![Item::Fill(circle(2048., 4.), RED)]);
    page.size = (4096., 4096.);
    let mut request = Request {
        scale: 4.,
        region: None,
        max_pixels: 8 * 1024 * 1024,
    };
    assert!(matches!(
        render(&page, request),
        Err(Error::PixelBudget {
            requested: 268435456,
            ..
        })
    ));
    request.region = Some(Region {
        x: 8000,
        y: 0,
        width: 512,
        height: 512,
    });
    let out = render(&page, request).unwrap();
    assert_eq!(out.pixels().len(), 1024 * 1024);
    assert_eq!(pixel(&out, 192, 48), RED);
    assert_eq!(pixel(&out, 0, 0), CLEAR);
}

#[test]
fn missing_and_corrupt_resources_fail() {
    let mut page = scene(vec![Item::Image {
        image: 0,
        origin: (0., 0.),
        size: (10., 10.),
    }]);
    assert!(matches!(
        render(&page, Request::default()),
        Err(Error::Image(0))
    ));
    page.images.push(Image {
        width: 1,
        height: 1,
        pixels: vec![255, 0, 0, 0],
    });
    assert!(matches!(
        render(&page, Request::default()),
        Err(Error::Image(0))
    ));
    page.images[0].pixels = RED.to_vec();
    let out = render(&page, Request::default()).unwrap();
    assert_eq!(pixel(&out, 6, 6), RED);
    assert_eq!(pixel(&out, 11, 6), CLEAR);
    page.items = vec![Item::Glyphs {
        font: 0,
        size: 16.,
        color: RED,
        glyphs: vec![Glyph {
            id: 0,
            baseline: (2., 18.),
        }],
    }];
    assert!(matches!(
        render(&page, Request::default()),
        Err(Error::Font(0))
    ));
    page.fonts.push(Font {
        bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        index: 0,
    });
    assert!(matches!(
        render(&page, Request::default()),
        Err(Error::Glyph { font: 0, id: 0 })
    ));
}

#[test]
fn viewport_uses_the_same_fractional_pixel_grid_as_the_page() {
    let page = scene(vec![Item::Fill(
        Path::Polyline {
            points: vec![(5., 4.), (21., 4.), (21., 19.), (5., 19.)],
            closed: true,
        },
        RED,
    )]);
    let mut request = Request {
        scale: 1.25,
        ..Request::default()
    };
    let full = render(&page, request).unwrap();
    request.region = Some(Region {
        x: 3,
        y: 2,
        width: 31,
        height: 25,
    });
    let crop = render(&page, request).unwrap();
    for y in 0..25 {
        for x in 0..31 {
            assert_eq!(pixel(&crop, x, y), pixel(&full, x + 3, y + 2));
        }
    }
}

#[test]
fn invalid_font_index_and_out_of_range_glyph_are_reported() {
    let mut page = scene(vec![Item::Glyphs {
        font: 0,
        size: 14.0,
        color: RED,
        glyphs: vec![Glyph {
            id: u16::MAX,
            baseline: (0., 20.),
        }],
    }]);
    page.fonts.push(Font {
        bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        index: 7,
    });
    assert!(matches!(
        render(&page, Request::default()),
        Err(Error::Font(0))
    ));
    page.fonts[0].index = 0;
    assert!(matches!(
        render(&page, Request::default()),
        Err(Error::Glyph {
            font: 0,
            id: u16::MAX
        })
    ));
}
