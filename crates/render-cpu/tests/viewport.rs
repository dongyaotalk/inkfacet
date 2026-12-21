use inkfacet_render_cpu::{Surface, render_observed};
use inkfacet_scene::{Error, Item, PageScene, Path, Region, Request};

#[test]
fn allocation_events_follow_target_validation_and_local_clip_sizes() {
    let clip = Path::Circle {
        center: (2050., 2050.),
        radius: 20.,
    };
    let page = PageScene {
        size: (4096., 4096.),
        background: [255; 4],
        items: vec![Item::Clip(clip.clone(), vec![Item::Clip(clip, vec![])])],
        fonts: vec![],
        images: vec![],
    };
    let mut request = Request {
        scale: 4.,
        region: None,
        max_pixels: 8 * 1024 * 1024,
    };
    let mut events = vec![];
    let mut record = |kind, w, h| events.push((kind, w, h));
    assert!(matches!(
        render_observed(&page, request, &mut record),
        Err(Error::PixelBudget {
            requested: 268435456,
            ..
        })
    ));
    assert!(events.is_empty());
    request.region = Some(Region {
        x: 8000,
        y: 8000,
        width: 512,
        height: 256,
    });
    let raster = render_observed(&page, request, |kind, w, h| events.push((kind, w, h))).unwrap();
    assert_eq!(raster.size(), (512, 256));
    assert_eq!(events[0], (Surface::Target, 512, 256));
    assert_eq!(events.len(), 1 + 6 * 3);
    for cell in events[1..].as_chunks::<3>().0 {
        assert_eq!(
            cell,
            &[
                (Surface::Tile, 304, 304),
                (Surface::Mask, 304, 304),
                (Surface::Mask, 304, 304)
            ]
        );
    }
}
