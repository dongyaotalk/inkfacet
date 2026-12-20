//! Original, explicitly positioned fixture. No general shaping or layout is implied.
use inkfacet_scene::{Color, Error, Font, Glyph, Image, Item, PageScene, Path, Point};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
};

const FONT: &[u8] = include_bytes!("../../../examples/fonts/InkFacetSample.otf");
const INK: Color = [21, 45, 60, 255];
const TEAL: Color = [12, 104, 103, 255];
const RED: Color = [195, 61, 34, 255];
const PAPER: Color = [251, 249, 240, 255];
const RULE: Color = [163, 178, 170, 255];

fn text(
    content: &str,
    (mut x, y): Point,
    size: f32,
    color: Color,
    tracking: f32,
) -> Result<Item, Error> {
    let face = FontRef::new(FONT).map_err(|_| Error::Font(0))?;
    let map = face.charmap();
    let location = LocationRef::default();
    let metrics = face.glyph_metrics(Size::unscaled(), location);
    let units = f32::from(face.metrics(Size::unscaled(), location).units_per_em);
    if units == 0.0 {
        return Err(Error::Font(0));
    }
    let mut glyphs = Vec::new();
    for ch in content.chars() {
        let gid = map.map(ch).ok_or(Error::Glyph { font: 0, id: 0 })?;
        let id = u16::try_from(gid.to_u32()).map_err(|_| Error::Font(0))?;
        if ch != ' ' {
            glyphs.push(Glyph {
                id,
                baseline: (x, y),
            });
        }
        let advance = metrics
            .advance_width(gid)
            .ok_or(Error::Glyph { font: 0, id })?;
        x += advance * size / units + tracking;
    }
    Ok(Item::Glyphs {
        font: 0,
        size,
        color,
        glyphs,
    })
}

fn line(points: &[Point], color: Color, width: f32) -> Item {
    Item::Stroke(
        Path::Polyline {
            points: points.to_vec(),
            closed: false,
        },
        color,
        width,
    )
}

fn circle(center: Point, radius: f32) -> Path {
    Path::Circle { center, radius }
}

pub fn circle_and_chord() -> Result<PageScene, Error> {
    // A radius of 160 and perpendicular of 96 form a scaled 3-4-5 triangle.
    let o = (702., 285.);
    let a = (574., 189.);
    let b = (830., 189.);
    let foot = (702., 189.);
    let disk = circle(o, 160.);
    let mut cap = vec![Item::Image {
        image: 0,
        origin: (542., 125.),
        size: (320., 64.),
    }];
    for x in (530..870).step_by(9) {
        cap.push(line(
            &[(x as f32, 189.), (x as f32 + 64., 125.)],
            [12, 104, 103, 85],
            0.9,
        ));
    }
    let mut items = vec![
        text("InkFacet", (56., 54.), 24., INK, 0.4)?,
        text("墨棱", (177., 53.), 17., TEAL, 3.)?,
        text("GEOMETRY   /   01", (711., 52.), 14., TEAL, 2.)?,
        line(&[(56., 75.), (904., 75.)], RULE, 1.),
        line(&[(56., 75.), (102., 75.)], RED, 3.),
        text("CIRCLE AND CHORD", (58., 148.), 14., TEAL, 2.5)?,
        text("圆与弦", (52., 239.), 75., INK, 4.)?,
        text("圆心到弦的距离越短，弦越长。", (56., 300.), 22., INK, 0.2)?,
        text("L = 2", (56., 398.), 37., RED, 1.5)?,
        line(
            &[
                (161., 380.),
                (169., 377.),
                (178., 401.),
                (190., 358.),
                (314., 358.),
            ],
            INK,
            2.2,
        ),
        text("r² − d²", (197., 398.), 36., INK, 1.5)?,
        Item::Fill(disk.clone(), [232, 241, 233, 255]),
        Item::Clip(disk.clone(), cap),
        Item::Fill(
            Path::Polyline {
                points: vec![o, a, b],
                closed: true,
            },
            [12, 104, 103, 32],
        ),
        Item::Stroke(disk, TEAL, 2.3),
        line(&[a, o, b], TEAL, 1.8),
        line(&[o, foot], INK, 1.5),
        line(&[(690., 189.), (690., 201.), (702., 201.)], INK, 1.5),
        line(&[a, b], RED, 3.6),
        text("A", (547., 183.), 20., INK, 0.)?,
        text("B", (841., 183.), 20., INK, 0.)?,
        text("L", (693., 174.), 22., RED, 0.)?,
        text("r", (621., 263.), 22., TEAL, 0.)?,
        text("d", (714., 242.), 22., INK, 0.)?,
        text("O", (693., 315.), 21., INK, 0.)?,
        line(&[(56., 477.), (904., 477.)], RULE, 1.),
        text("半径  r = 5", (56., 512.), 16., INK, 0.8)?,
        text("距离  d = 3", (225., 512.), 16., INK, 0.8)?,
        text("弦长  L = 8", (394., 512.), 16., RED, 0.8)?,
        text("AB", (720., 512.), 16., INK, 1.)?,
        text("⊥", (760., 512.), 16., INK, 0.)?,
        text("OM", (788., 512.), 16., INK, 1.)?,
        text("M", (668., 220.), 15., INK, 0.)?,
    ];
    for (point, color) in [(a, RED), (b, RED), (o, INK), (foot, INK)] {
        items.push(Item::Fill(circle(point, 4.3), color));
    }
    let pixels = (0..64u8)
        .flat_map(|row| [185 - row, 219 - row / 2, 206 - row / 3, 255])
        .collect();
    Ok(PageScene {
        size: (960., 540.),
        background: PAPER,
        items,
        fonts: vec![Font {
            bytes: FONT.to_vec(),
            index: 0,
        }],
        images: vec![Image {
            width: 1,
            height: 64,
            pixels,
        }],
    })
}
