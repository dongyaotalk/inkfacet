use inkfacet_render_cpu::{Raster, render};
use inkfacet_scene::*;
use skrifa::{FontRef, MetadataProvider};

const FONT: &[u8] = include_bytes!("../../../examples/fonts/InkFacetSample.otf");

fn page() -> PageScene {
    let line = |a, b| {
        Item::Stroke(
            Path::Polyline {
                points: vec![a, b],
                closed: false,
            },
            [25, 18, 55, 255],
            0.5,
        )
    };
    let clip = |x| Path::Circle {
        center: (x, 172.),
        radius: 98.,
    };
    PageScene {
        size: (411.5, 309.5),
        background: [0; 4],
        fonts: vec![Font {
            index: 0,
            bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        }],
        images: vec![Image {
            width: 2,
            height: 1,
            pixels: vec![120, 0, 0, 128, 0, 120, 0, 128],
        }],
        items: vec![
            Item::Clip(
                clip(193.),
                vec![Item::Clip(
                    clip(218.),
                    vec![Item::Image {
                        image: 0,
                        origin: (80., 62.),
                        size: (270., 225.),
                    }],
                )],
            ),
            line((2., 5.), (403., 273.)),
            line((24., 280.), (399., 32.)),
            Item::Glyphs {
                font: 0,
                size: 68.,
                glyphs: vec![Glyph {
                    id: 108,
                    baseline: (174., 174.),
                }],
                color: [0, 0, 0, 255],
            },
            line((0., 41.), (411., 41.)),
        ],
    }
}

#[test]
fn asymmetric_quarters_reassemble_exactly_across_ink() {
    for scale in [1.25, 2.] {
        let page = page();
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, req).unwrap();
        let (w, h) = full.size();
        let mut assembled = vec![0; full.pixels().len()];
        let (sx, sy) = ((205. * scale) as u32, (151. * scale) as u32);
        for (x, width) in [(0, sx), (sx, w - sx)] {
            for (y, height) in [(0, sy), (sy, h - sy)] {
                let view = render(
                    &page,
                    Request {
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..req
                    },
                )
                .unwrap();
                for (i, row) in view.pixels().chunks_exact(4 * width as usize).enumerate() {
                    let start = ((y as usize + i) * w as usize + x as usize) * 4;
                    assembled[start..start + row.len()].copy_from_slice(row);
                }
            }
        }
        let different = assembled
            .as_chunks::<4>()
            .0
            .iter()
            .zip(full.pixels().as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(different, 0, "scale={scale}");
        let row = (41. * scale) as u32;
        for x in 1..w - 2 {
            assert!(
                assembled[((row * w + x) * 4 + 3) as usize] > 0,
                "gap at {x}"
            );
        }
    }
}

fn glyph_page() -> PageScene {
    let black = [0, 0, 0, 255];
    let translucent = [20, 60, 180, 128];
    let make_run = |entries: &[(u16, f32, f32, Color)]| Item::Glyphs {
        font: 0,
        size: 30.,
        color: black,
        glyphs: entries
            .iter()
            .map(|&(id, x, y, _)| Glyph {
                id,
                baseline: (x, y),
            })
            .collect(),
    };
    let outer = Path::Polyline {
        points: vec![(60., 180.), (360., 110.), (390., 260.), (90., 300.)],
        closed: true,
    };
    let inner = Path::Polyline {
        points: vec![(160., 210.), (240., 135.), (310., 230.), (225., 295.)],
        closed: true,
    };
    let mut clipped = make_run(&[
        (108, 200.3, 170.7, black),
        (45, 236.25, 170.7, black),
        (108, 200.3, 246.4, black),
        (45, 236.25, 246.4, black),
    ]);
    if let Item::Glyphs { color, .. } = &mut clipped {
        *color = translucent;
    }
    let clipped_glyphs = clipped;
    let unclipped = Item::Glyphs {
        font: 0,
        size: 30.,
        color: black,
        glyphs: vec![
            Glyph {
                id: 108,
                baseline: (320.3, 170.7),
            },
            Glyph {
                id: 45,
                baseline: (330.25, 260.6),
            },
            Glyph {
                id: 108,
                baseline: (330.25, 260.6),
            },
        ],
    };
    PageScene {
        size: (420., 330.),
        background: [255; 4],
        fonts: vec![Font {
            index: 0,
            bytes: include_bytes!("../../../examples/fonts/InkFacetSample.otf").to_vec(),
        }],
        images: vec![],
        items: vec![
            Item::Clip(outer, vec![Item::Clip(inner, vec![clipped_glyphs])]),
            unclipped,
        ],
    }
}

#[test]
fn glyph_cache_quarters_and_nested_rotated_clips_reassemble_exactly() {
    for scale in [1.25, 2.] {
        let page = glyph_page();
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, req).unwrap();
        assert!(
            full.pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| *p != [255, 255, 255, 255])
        );
        let (w, h) = full.size();
        let (sx, sy) = (w / 2 + 1, h / 2 - 3);
        let mut assembled = vec![0; full.pixels().len()];
        for (x, width) in [(0, sx), (sx, w - sx)] {
            for (y, height) in [(0, sy), (sy, h - sy)] {
                let view = render(
                    &page,
                    Request {
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..req
                    },
                )
                .unwrap();
                for (i, row) in view.pixels().chunks_exact(4 * width as usize).enumerate() {
                    let start = ((y as usize + i) * w as usize + x as usize) * 4;
                    assembled[start..start + row.len()].copy_from_slice(row);
                }
            }
        }
        let different = assembled
            .as_chunks::<4>()
            .0
            .iter()
            .zip(full.pixels().as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(different, 0, "scale={scale}");
    }
}

const LINE_START: Point = (2., 52.);
const LINE_END: Point = (52., 2.);
const WINDOW_LOCAL: (f32, f32, f32, f32) = (-6., -4., 70., 62.);

fn glyph_id(ch: char) -> u16 {
    FontRef::new(FONT)
        .unwrap()
        .charmap()
        .map(ch)
        .unwrap()
        .to_u32()
        .try_into()
        .unwrap()
}

fn translucent_image() -> Image {
    let mut pixels = Vec::with_capacity(4 * 3 * 4);
    for y in 0..3u32 {
        for x in 0..4u32 {
            let alpha = 64 + ((x * 37 + y * 53) % 160);
            let channel = |base: u32| ((base.min(255) * alpha) / 255) as u8;
            pixels.extend_from_slice(&[
                channel(40 + x * 35),
                channel(150 + y * 20),
                channel(100 + (x + y) * 15),
                alpha as u8,
            ]);
        }
    }
    Image {
        width: 4,
        height: 3,
        pixels,
    }
}

/// One translatable local scene with a 45-degree 0.5 pt hairline, two small
/// glyph runs, nested intersecting clips, a clipped 0.5 pt diagonal and a
/// translucent smooth image. Non-stroke ink stays away from the long diagonal
/// so its continuity can be measured directly; the image destination extends
/// beyond the clip so no sampled texel boundary enters the visible area.
fn local_items() -> Vec<Item> {
    let diagonal = |a: Point, b: Point, color: Color| {
        Item::Stroke(
            Path::Polyline {
                points: vec![a, b],
                closed: false,
            },
            color,
            0.5,
        )
    };
    let outer = Path::Polyline {
        points: vec![(30., 32.), (57., 34.), (56., 51.), (44., 54.), (30., 46.)],
        closed: true,
    };
    let inner = Path::Polyline {
        points: vec![(35., 29.), (57., 37.), (51., 53.), (37., 47.)],
        closed: true,
    };
    vec![
        Item::Clip(
            outer,
            vec![Item::Clip(
                inner,
                vec![
                    Item::SmoothImage {
                        image: 0,
                        origin: (22., 20.),
                        size: (40., 36.),
                    },
                    Item::Glyphs {
                        font: 0,
                        size: 9.,
                        color: [12, 24, 60, 255],
                        glyphs: vec![
                            Glyph {
                                id: glyph_id('圆'),
                                baseline: (39.2, 46.5),
                            },
                            Glyph {
                                id: glyph_id('L'),
                                baseline: (48.25, 47.2),
                            },
                        ],
                    },
                    diagonal((38., 49.), (54., 42.), [170, 50, 30, 220]),
                ],
            )],
        ),
        Item::Glyphs {
            font: 0,
            size: 8.,
            color: [40, 40, 120, 255],
            glyphs: vec![
                Glyph {
                    id: glyph_id('L'),
                    baseline: (3.25, 8.5),
                },
                Glyph {
                    id: glyph_id('2'),
                    baseline: (8.1, 9.25),
                },
            ],
        },
        diagonal(LINE_START, LINE_END, [20, 35, 70, 255]),
    ]
}

fn shifted_scene(translation: Point) -> PageScene {
    PageScene {
        size: (420., 330.),
        background: [0; 4],
        fonts: vec![Font {
            index: 0,
            bytes: FONT.to_vec(),
        }],
        images: vec![translucent_image()],
        items: vec![Item::Group {
            transform: Affine([1., 0., 0., 1., translation.0, translation.1]),
            items: local_items(),
        }],
    }
}

fn render_full(page: &PageScene, scale: f32) -> Raster {
    render(
        page,
        Request {
            scale,
            ..Default::default()
        },
    )
    .unwrap()
}

fn quarter_reassembly(page: &PageScene, scale: f32, split: (u32, u32)) -> (Vec<u8>, (u32, u32)) {
    let full = render_full(page, scale);
    let (w, h) = full.size();
    let (sx, sy) = split;
    assert!(sx > 0 && sx < w && sy > 0 && sy < h);
    let mut assembled = vec![0; full.pixels().len()];
    for (x, width) in [(0, sx), (sx, w - sx)] {
        for (y, height) in [(0, sy), (sy, h - sy)] {
            let view = render(
                page,
                Request {
                    scale,
                    region: Some(Region {
                        x,
                        y,
                        width,
                        height,
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(view.size(), (width, height));
            let row_bytes = width as usize * 4;
            for (row_index, row) in view.pixels().chunks_exact(row_bytes).enumerate() {
                let start = ((y as usize + row_index) * w as usize + x as usize) * 4;
                assembled[start..start + row_bytes].copy_from_slice(row);
            }
        }
    }
    (assembled, (w, h))
}

fn extract_window(
    pixels: &[u8],
    raster_width: u32,
    origin: (u32, u32),
    size: (u32, u32),
) -> Vec<u8> {
    let row_bytes = size.0 as usize * 4;
    let mut window = Vec::with_capacity(row_bytes * size.1 as usize);
    for y in origin.1..origin.1 + size.1 {
        let start = (y as usize * raster_width as usize + origin.0 as usize) * 4;
        window.extend_from_slice(&pixels[start..start + row_bytes]);
    }
    window
}

fn assert_same_pixels(left: &[u8], right: &[u8], context: &str) {
    assert_eq!(left.len(), right.len(), "{context}: different lengths");
    let different = left
        .as_chunks::<4>()
        .0
        .iter()
        .zip(right.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        different, 0,
        "{context}: {different} differing premultiplied RGBA pixels"
    );
}

fn device_window(scale: f32, translation: Point, extra_pt: f32) -> ((u32, u32), (u32, u32)) {
    let (x, y, w, h) = WINDOW_LOCAL;
    let x0 = ((translation.0 + x) * scale).floor() as i32 - 2;
    let y0 = ((translation.1 + y) * scale).floor() as i32 - 2;
    let x1 = ((translation.0 + x + w + extra_pt) * scale).ceil() as i32 + 2;
    let y1 = ((translation.1 + y + h + extra_pt) * scale).ceil() as i32 + 2;
    assert!(x0 >= 0 && y0 >= 0 && x1 > x0 && y1 > y0);
    ((x0 as u32, y0 as u32), ((x1 - x0) as u32, (y1 - y0) as u32))
}

fn has_ink(pixels: &[u8]) -> bool {
    pixels.iter().any(|&value| value != 0)
}

fn border_is_clear(window: &[u8], width: u32, height: u32) -> bool {
    let width = width as usize;
    let height = height as usize;
    let row = width * 4;
    (0..width).all(|x| {
        let top = x * 4;
        let bottom = ((height - 1) * row) + top;
        window[top..top + 4] == [0; 4] && window[bottom..bottom + 4] == [0; 4]
    }) && (0..height).all(|y| {
        let left = y * row;
        let right = left + (width - 1) * 4;
        window[left..left + 4] == [0; 4] && window[right..right + 4] == [0; 4]
    })
}

fn quadrant_has_ink(raster: &Raster, x: (u32, u32), y: (u32, u32)) -> bool {
    let width = raster.size().0 as usize;
    let pixels = raster.pixels();
    (y.0..y.1).any(|py| {
        (x.0..x.1).any(|px| {
            let start = (py as usize * width + px as usize) * 4;
            pixels[start..start + 4].iter().any(|&value| value != 0)
        })
    })
}

fn line_continuity(raster: &Raster, scale: f32, translation: Point) -> (u32, u8) {
    let width = raster.size().0;
    let height = raster.size().1;
    let ax = (translation.0 + LINE_START.0) * scale;
    let ay = (translation.1 + LINE_START.1) * scale;
    let bx = (translation.0 + LINE_END.0) * scale;
    let by = (translation.1 + LINE_END.1) * scale;
    assert!(
        ax.min(bx) < 256. && ax.max(bx) > 256. && ay.min(by) < 256. && ay.max(by) > 256.,
        "line should cross both seams at scale={scale}, translation={translation:?}"
    );
    let first = ax.min(bx).ceil() as i32 + 2;
    let last = ax.max(bx).floor() as i32 - 2;
    let mut columns = 0;
    let mut minimum_peak = u8::MAX;
    for x in first..=last {
        let x_px = x as u32;
        assert!(x_px < width);
        let t = (x as f32 + 0.5 - ax) / (bx - ax);
        let center = ay + t * (by - ay);
        let center_row = center.floor() as i32;
        let mut peak = 0;
        for y in center_row - 2..=center_row + 2 {
            if (0..height as i32).contains(&y) {
                let alpha = ((y as u32 * width + x_px) * 4 + 3) as usize;
                peak = peak.max(raster.pixels()[alpha]);
            }
        }
        assert!(
            peak > 0,
            "broken diagonal at x={x_px}, scale={scale}, translation={translation:?}"
        );
        columns += 1;
        minimum_peak = minimum_peak.min(peak);
    }
    assert!(columns > 2);
    (columns, minimum_peak)
}

fn ink_sum(window: &[u8]) -> u64 {
    window.iter().map(|&value| u64::from(value)).sum()
}

fn differing_pixels(left: &[u8], right: &[u8]) -> usize {
    left.as_chunks::<4>()
        .0
        .iter()
        .zip(right.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count()
}

fn max_channel_change(left: &[u8], right: &[u8]) -> u8 {
    left.iter()
        .zip(right)
        .map(|(&a, &b)| a.abs_diff(b))
        .max()
        .unwrap_or(0)
}

#[test]
fn integer_device_pixel_translations_respect_fixed_grid() {
    let cases: [(f32, Point, &[Point]); 2] = [
        (1.25, (20., 20.), &[(0., 0.), (80., 80.), (160., 160.)]),
        (2., (8., 8.), &[(0., 0.), (64., 64.), (110., 110.)]),
    ];
    let mut placements = 0;
    for (scale, origin, shifts) in cases {
        let (base_window_origin, window_size) = device_window(scale, origin, 0.);
        let base_scene = shifted_scene(origin);
        let base_full = render_full(&base_scene, scale);
        let (base_assembled, _) = quarter_reassembly(&base_scene, scale, (256, 256));
        let context = format!("base reassembly at {scale}x");
        assert_same_pixels(base_full.pixels(), &base_assembled, &context);
        let base_window = extract_window(
            base_full.pixels(),
            base_full.size().0,
            base_window_origin,
            window_size,
        );
        assert!(has_ink(&base_window), "empty base window at {scale}x");
        assert!(border_is_clear(&base_window, window_size.0, window_size.1));
        assert!(
            base_window_origin.0 + window_size.0 <= 256
                && base_window_origin.1 + window_size.1 <= 256,
            "base window should lie in one cell at {scale}x"
        );
        for (index, &shift) in shifts.iter().enumerate() {
            let dx = shift.0 * scale;
            let dy = shift.1 * scale;
            let dx_px = dx as u32;
            let dy_px = dy as u32;
            assert_eq!(dx, dx_px as f32, "shift must be whole device pixels");
            assert_eq!(dy, dy_px as f32, "shift must be whole device pixels");
            let scene = shifted_scene((origin.0 + shift.0, origin.1 + shift.1));
            let full = render_full(&scene, scale);
            let (assembled, _) = quarter_reassembly(&scene, scale, (256, 256));
            let shift_context =
                format!("scale={scale}, shift={shift:?}, full versus four quarters");
            assert_same_pixels(full.pixels(), &assembled, &shift_context);
            let window_origin = (base_window_origin.0 + dx_px, base_window_origin.1 + dy_px);
            let full_window =
                extract_window(full.pixels(), full.size().0, window_origin, window_size);
            let quarter_window =
                extract_window(&assembled, full.size().0, window_origin, window_size);
            assert_same_pixels(
                &base_window,
                &full_window,
                &format!("scale={scale}, shift={shift:?}, full-page object window"),
            );
            assert_same_pixels(
                &full_window,
                &quarter_window,
                &format!("scale={scale}, shift={shift:?}, full versus reassembled window"),
            );
            assert_same_pixels(
                &base_window,
                &quarter_window,
                &format!("scale={scale}, shift={shift:?}, base versus reassembled window"),
            );
            assert!(border_is_clear(&full_window, window_size.0, window_size.1));
            if index + 1 == shifts.len() {
                assert!(
                    window_origin.0 < 256
                        && window_origin.0 + window_size.0 > 256
                        && window_origin.1 < 256
                        && window_origin.1 + window_size.1 > 256,
                    "final window should straddle the four-cell junction at {scale}x"
                );
                let (w, h) = full.size();
                for x in [(0, 256), (256, w)] {
                    for y in [(0, 256), (256, h)] {
                        assert!(
                            quadrant_has_ink(&full, x, y),
                            "final junction lacked ink at scale={scale}, x={x:?}, y={y:?}"
                        );
                    }
                }
            }
            placements += 1;
        }
    }
    assert_eq!(placements, 6);
}

#[test]
fn fractional_shifts_reassemble_and_change_coverage_smoothly() {
    let cases = [(1.25, (177.8, 177.8)), (2., (101., 101.))];
    let steps = 10;
    let step_pt = 0.1;
    for (scale, start) in cases {
        let (window_origin, window_size) = device_window(scale, start, steps as f32 * step_pt);
        let mut previous: Option<Vec<u8>> = None;
        let mut maximum_ink_step = 0u64;
        let mut maximum_changed_pixels = 0usize;
        let mut maximum_channel_step = 0u8;
        let mut minimum_line_peak = u8::MAX;
        let mut minimum_columns = u32::MAX;
        for step in 0..=steps {
            let delta = step as f32 * step_pt;
            let translation = (start.0 + delta, start.1 + delta);
            let scene = shifted_scene(translation);
            let full = render_full(&scene, scale);
            let (assembled, (w, h)) = quarter_reassembly(&scene, scale, (256, 256));
            let context = format!("scale={scale}, step={step}, full versus four quarters");
            assert_same_pixels(full.pixels(), &assembled, &context);
            let (line_columns, line_peak) = line_continuity(&full, scale, translation);
            minimum_columns = minimum_columns.min(line_columns);
            minimum_line_peak = minimum_line_peak.min(line_peak);
            let pixel_width = full.size().0;
            for x in [(0, 256), (256, w)] {
                for y in [(0, 256), (256, h)] {
                    assert!(
                        quadrant_has_ink(&full, x, y),
                        "empty quadrant at scale={scale}, step={step}, x={x:?}, y={y:?}"
                    );
                }
            }
            let window = extract_window(full.pixels(), pixel_width, window_origin, window_size);
            assert!(has_ink(&window));
            assert!(
                border_is_clear(&window, window_size.0, window_size.1),
                "clipped object at window border, scale={scale}, step={step}"
            );
            if let Some(previous) = previous.as_deref() {
                maximum_ink_step =
                    maximum_ink_step.max(ink_sum(&window).abs_diff(ink_sum(previous)));
                maximum_changed_pixels =
                    maximum_changed_pixels.max(differing_pixels(&window, previous));
                maximum_channel_step =
                    maximum_channel_step.max(max_channel_change(&window, previous));
            }
            previous = Some(window);
        }
        // A 0.1 pt phase step changes at most a thin band of edge pixels.
        // Keep the aggregate premultiplied RGBA sum within half an 8-bit level
        // per window pixel (0.125 per channel), changed pixels below a quarter
        // of the window, and every channel step below 3/4 of full scale.
        let window_pixels = window_size.0 as usize * window_size.1 as usize;
        assert!(minimum_columns >= 32, "line too short: {minimum_columns}");
        assert!(
            minimum_line_peak >= 32,
            "faded diagonal coverage: {minimum_line_peak}"
        );
        assert!(
            maximum_ink_step <= (window_pixels / 2) as u64,
            "scale={scale}: aggregate ink step {maximum_ink_step} exceeds half a level per pixel"
        );
        assert!(
            maximum_changed_pixels * 4 <= window_pixels,
            "scale={scale}: {maximum_changed_pixels} edge pixels changed in a {window_pixels}-pixel window"
        );
        assert!(
            maximum_channel_step <= 192,
            "scale={scale}: channel step {maximum_channel_step} exceeds 192"
        );
    }
}

#[test]
fn dashed_diagonal_curves_and_closed_paths_reassemble_at_two_scales() {
    let style = StrokeStyle {
        width: 3.2,
        cap: Cap::Round,
        join: Join::Miter,
        miter_limit: 4.,
    };
    let ink = [32, 72, 140, 255];
    let blank = [255; 4];
    let dash = |path, values: &[f32], phase| {
        Item::DashedStroke(path, ink, style, Dash::new(values, phase).unwrap())
    };
    let rect = |x, y, w, h| Path::Polyline {
        points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
        closed: true,
    };
    // Make the root list indexed; include a diagonal that crosses both
    // 256 px grid axes and a nested rotated and clipped curve and circle.
    let mut items = (0..32)
        .map(|i| Item::Fill(rect(i as f32, 300., 0.5, 0.5), blank))
        .collect::<Vec<_>>();
    items.extend([
        dash(
            Path::Polyline {
                points: vec![(0., 0.), (400., 300.)],
                closed: false,
            },
            &[13., 7.],
            3.,
        ),
        Item::Clip(
            rect(140., 70., 250., 220.),
            vec![Item::Group {
                transform: Affine([0.8, 0.6, -0.6, 0.8, 240., 45.]),
                items: vec![Item::Clip(
                    rect(0., 0., 240., 180.),
                    vec![
                        dash(
                            Path::Curve {
                                rule: Rule::NonZero,
                                segments: vec![
                                    Segment::Move((-20., 40.)),
                                    Segment::Cubic((20., -40.), (80., 150.), (160., 100.)),
                                    Segment::Quad((300., 20.), (220., 150.)),
                                ],
                            },
                            &[12., 5., 3.],
                            -6.,
                        ),
                        dash(
                            Path::Circle {
                                center: (110., 95.),
                                radius: 60.,
                            },
                            &[0., 9.],
                            2.,
                        ),
                        dash(rect(90., 30., 140., 130.), &[11., 6.], 1.),
                    ],
                )],
            }],
        ),
    ]);
    let page = PageScene {
        size: (420., 320.),
        background: blank,
        items,
        fonts: vec![],
        images: vec![],
    };
    for scale in [1.25, 2.] {
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, req).unwrap();
        let (w, h) = full.size();
        let (sx, sy) = (w / 2 + 9, h / 2 - 7);
        for (x, width) in [(0, sx), (sx, w - sx)] {
            for (y, height) in [(0, sy), (sy, h - sy)] {
                let viewport = render(
                    &page,
                    Request {
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..req
                    },
                )
                .unwrap();
                for (offset, row) in viewport
                    .pixels()
                    .chunks_exact(width as usize * 4)
                    .enumerate()
                {
                    let start = ((y as usize + offset) * w as usize + x as usize) * 4;
                    assert_eq!(
                        row,
                        &full.pixels()[start..start + row.len()],
                        "scale {scale}, cell {x},{y}"
                    );
                }
            }
        }
        let at = |x: f32, y: f32| {
            let (x, y) = ((x * scale) as u32, (y * scale) as u32);
            full.pixels().as_chunks::<4>().0[(y * w + x) as usize]
        };
        // Diagonal arc length = 1.25*x. On [0,10), off [10,17),
        // on [17,30) and so on; x=200 crosses a 256 px cell at 1.25x.
        assert_eq!(at(4., 3.), ink);
        assert_eq!(at(11., 8.25), blank);
        assert_eq!(at(20., 15.), ink);
        assert_eq!(at(208., 156.), ink);
        assert_eq!(at(219., 164.25), blank);
    }
}

#[test]
fn analytic_gradients_reassemble_exactly_under_nested_clips_and_rotation() {
    let rect = |x, y, w, h| Path::Polyline {
        points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
        closed: true,
    };
    let gradient = |kind, transform| Gradient {
        kind,
        transform: Affine(transform),
        stops: vec![
            GradientStop {
                offset: 0.,
                rgba: [0.9, 0.1, 0.2, 0.3],
            },
            GradientStop {
                offset: 0.3,
                rgba: [0.1, 0.3, 0.8, 0.7],
            },
            GradientStop {
                offset: 1.,
                rgba: [0.7, 0.9, 0.3, 1.],
            },
        ],
    };
    let mut items = (0..32)
        .map(|i| Item::Fill(rect(i as f32, 315., 1., 1.), [255; 4]))
        .collect::<Vec<_>>();
    items.extend([
        Item::GradientFill(
            rect(0., 0., 420., 320.),
            gradient(
                GradientKind::Linear {
                    start: (0., 0.),
                    end: (1., 1.),
                },
                [420., 0., 0., 320., 0., 0.],
            ),
        ),
        Item::Clip(
            rect(90., 30., 320., 270.),
            vec![Item::Group {
                transform: Affine([0.8, 0.6, -0.6, 0.8, 145., 0.]),
                items: vec![Item::Clip(
                    rect(0., 30., 400., 240.),
                    vec![
                        Item::GradientFill(
                            Path::Circle {
                                center: (170., 130.),
                                radius: 130.,
                            },
                            gradient(
                                GradientKind::Radial {
                                    focus: (0.3, 0.4),
                                    focal_radius: 0.,
                                    center: (0.5, 0.5),
                                    radius: 0.5,
                                },
                                [260., 0., 0., 260., 40., 0.],
                            ),
                        ),
                        Item::GradientFill(
                            rect(180., 140., 100., 100.),
                            gradient(
                                GradientKind::Linear {
                                    start: (0., 1.),
                                    end: (1., 0.),
                                },
                                [100., 0., 0., 100., 180., 140.],
                            ),
                        ),
                    ],
                )],
            }],
        ),
    ]);
    let page = PageScene {
        size: (420., 320.),
        background: [255; 4],
        items,
        fonts: vec![],
        images: vec![],
    };
    for scale in [1.25, 2.] {
        let req = Request {
            scale,
            ..Default::default()
        };
        let full = render(&page, req).unwrap();
        let (w, h) = full.size();
        let (sx, sy) = (w / 2 + 9, h / 2 - 7);
        for (x, width) in [(0, sx), (sx, w - sx)] {
            for (y, height) in [(0, sy), (sy, h - sy)] {
                let viewport = render(
                    &page,
                    Request {
                        region: Some(Region {
                            x,
                            y,
                            width,
                            height,
                        }),
                        ..req
                    },
                )
                .unwrap();
                for (offset, row) in viewport
                    .pixels()
                    .chunks_exact(width as usize * 4)
                    .enumerate()
                {
                    let start = ((y as usize + offset) * w as usize + x as usize) * 4;
                    assert_eq!(
                        row,
                        &full.pixels()[start..start + row.len()],
                        "scale {scale}, cell {x},{y}"
                    );
                }
            }
        }
        assert_ne!(
            &full.pixels()[0..4],
            &full.pixels()[full.pixels().len() - 4..]
        );
    }
}
