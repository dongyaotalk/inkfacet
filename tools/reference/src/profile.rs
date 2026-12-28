//! Read-only glyph fill profiling for the fixed reference fixtures.
use crate::m0c::document;
use inkfacet_import_typst::{Document, Options, compile};
use inkfacet_render_cpu::PreparedPage;
use inkfacet_scene::{Affine, Item, PageScene, Path, Region, Request, Segment};
use std::{
    collections::{HashMap, HashSet},
    fs,
    hint::black_box,
    path::Path as FsPath,
    time::Instant,
};
use tiny_skia::{Rect, Transform};
use typst::{
    foundations::Bytes,
    layout::{Abs, Em},
    syntax::Span,
    text::{
        Font as TypstFont, FontInstance, FontVariant, FontVariations, Glyph as TypstGlyph, Lang,
        TextItem,
    },
    visualize::{Color as TypstColor, Paint},
};

const SCALES: [f32; 4] = [1.0, 1.25, 2.0, 4.0];
const STEP: u32 = 256;
const MARGIN: u32 = 24;
const WARMUPS: usize = 5;
const SAMPLES: usize = 50;
const HEADER: &str = "case\tpage\tscale\twidth_px\theight_px\tcommands\tglyphs\tglyph_fills\ttiles\ttile_invocations\tunique_keys\tunique_q4\tunique_q8\thit_base_pct\thit_q4_pct\thit_q8_pct\tmask_bytes_base\tmask_bytes_q4\tmask_bytes_q8\tindex_med_ns\tindex_p95_ns\tglyph_med_ns\tglyph_p95_ns\tnonglyph_med_ns\tnonglyph_p95_ns\tcopy_med_ns\tcopy_p95_ns\ttotal_med_ns\ttotal_p95_ns\n";

pub fn run(out: &FsPath) {
    fs::create_dir(out).expect("new output directory required");
    let mut report = String::from(HEADER);
    for (case, physical) in [("chord", 1), ("chapter", 4), ("scroll", 1)] {
        let doc = match case {
            "chord" => document("chord.typ"),
            "chapter" => document("chapter/chapter.typ"),
            _ => scroll_document(),
        };
        for scale in SCALES {
            report.push_str(&profile_row(case, physical, &doc, scale));
        }
    }
    fs::write(out.join("glyph-profile.tsv"), report).unwrap();
}

fn scroll_document() -> Document {
    let examples = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let chapter = fs::read_to_string(examples.join("chapter/chapter.typ")).unwrap();
    let (_, body) = chapter
        .split_once("\n#set text(")
        .expect("chapter text prefix");
    let source =
        format!("#set page(width:416.6pt,height:auto,margin:(x:32pt,y:36pt))\n#set text({body}");
    let path = std::env::temp_dir().join(format!(
        "inkfacet-scroll-profile-{}-{}.typ",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&path, source).unwrap();
    let options = Options {
        font_dir: Some(examples.join("chapter")),
        ..Default::default()
    };
    let result = compile(&path, &options);
    let _ = fs::remove_file(&path);
    let doc = result.expect("scroll compilation");
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    assert_eq!(doc.pages(), 1);
    doc
}

fn profile_row(case: &str, physical: usize, doc: &Document, scale: f32) -> String {
    let imported = doc.import(physical, Default::default()).unwrap();
    let imported_glyphs = imported.counts.glyphs;
    let mut scene = imported.scene;
    let size = scene.size;
    let background = scene.background;
    let ctx = FontCtx::new(&scene);
    let mut cache = HashMap::new();
    let mut counts = Counts::default();
    let mut glyphs = Vec::new();
    let index = walk(
        &scene.items,
        &ctx,
        &mut cache,
        Affine([1., 0., 0., 1., 0., 0.]),
        scale,
        &mut counts,
        &mut glyphs,
    );
    assert_eq!(counts.glyphs, imported_glyphs);
    let full_page = PreparedPage::new(&scene).unwrap();
    let items = std::mem::take(&mut scene.items);
    let no_scene = PageScene {
        items: strip_glyphs(items),
        ..scene
    };
    let no_page = PreparedPage::new(&no_scene).unwrap();
    let empty_scene = PageScene {
        size,
        background,
        items: Vec::new(),
        fonts: Vec::new(),
        images: Vec::new(),
    };
    let empty_page = PreparedPage::new(&empty_scene).unwrap();
    let request = Request {
        scale,
        ..Default::default()
    };
    let full = request.target(size).unwrap();
    let (width, height) = (full.width, full.height);
    let cells = grid_cells(width, height);
    let (tile_invocations, unique_base, unique_q4, unique_q8, bytes_base, bytes_q4, bytes_q8) =
        invocation_stats(&glyphs, &cells);
    let index_nog = strip_index(index.clone());
    let timings = time_stages(
        &full_page,
        &no_page,
        &empty_page,
        request,
        &index,
        &index_nog,
        scale,
        &cells,
        width,
        height,
    );
    let hit = |unique: usize| {
        if tile_invocations == 0 {
            0.0
        } else {
            (1.0 - unique as f64 / tile_invocations as f64) * 100.0
        }
    };
    format!(
        "{case}\t{physical}\t{scale}\t{width}\t{height}\t{}\t{}\t{}\t{}\t{tile_invocations}\t{unique_base}\t{unique_q4}\t{unique_q8}\t{:.3}\t{:.3}\t{:.3}\t{bytes_base}\t{bytes_q4}\t{bytes_q8}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        counts.commands,
        counts.glyphs,
        counts.glyph_fills,
        cells.len(),
        hit(unique_base),
        hit(unique_q4),
        hit(unique_q8),
        timings.index.0,
        timings.index.1,
        timings.glyph.0,
        timings.glyph.1,
        timings.nonglyph.0,
        timings.nonglyph.1,
        timings.copy.0,
        timings.copy.1,
        timings.total.0,
        timings.total.1,
    )
}

#[derive(Default)]
struct Counts {
    commands: usize,
    glyphs: usize,
    glyph_fills: usize,
}

struct GlyphInfo {
    key: (usize, u16, u32, u32),
    phase4: (u8, u8),
    phase8: (u8, u8),
    bbox: [f32; 4],
}

struct FontCtx {
    instances: Vec<FontInstance>,
    upems: Vec<f32>,
    slots: Vec<usize>,
}

impl FontCtx {
    fn new(scene: &PageScene) -> Self {
        let mut unique = HashMap::new();
        let mut slots = Vec::with_capacity(scene.fonts.len());
        for (i, font) in scene.fonts.iter().enumerate() {
            slots.push(*unique.entry(font).or_insert(i));
        }
        let mut instances = Vec::with_capacity(scene.fonts.len());
        let mut upems = Vec::with_capacity(scene.fonts.len());
        for font in &scene.fonts {
            let parsed = TypstFont::new(Bytes::new(font.bytes.clone()), font.index)
                .expect("scene font must parse");
            let instance = parsed.instantiate(
                FontVariant::default(),
                Abs::pt(1.0),
                &FontVariations::default(),
            );
            upems.push(instance.units_per_em() as f32);
            instances.push(instance);
        }
        Self {
            instances,
            upems,
            slots,
        }
    }

    fn glyph_box(
        &self,
        cache: &mut HashMap<(usize, u16, u32), Option<[f32; 4]>>,
        font: usize,
        id: u16,
        size: f32,
    ) -> Option<[f32; 4]> {
        let key = (font, id, size.to_bits());
        if let Some(&value) = cache.get(&key) {
            return value;
        }
        let value = glyph_box(&self.instances[font], id, size);
        cache.insert(key, value);
        value
    }
}

fn glyph_box(instance: &FontInstance, id: u16, size: f32) -> Option<[f32; 4]> {
    let glyph = TypstGlyph {
        id,
        x_advance: Em::zero(),
        x_offset: Em::zero(),
        y_advance: Em::zero(),
        y_offset: Em::zero(),
        range: 0..0,
        span: (Span::detached(), 0),
    };
    let item = TextItem {
        font: instance.clone(),
        size: Abs::pt(f64::from(size)),
        fill: Paint::Solid(TypstColor::BLACK),
        stroke: None,
        lang: Lang::ENGLISH,
        region: None,
        text: Default::default(),
        glyphs: vec![glyph],
    };
    let rect = item.bbox();
    let x0 = rect.min.x.to_pt() as f32;
    let x1 = rect.max.x.to_pt() as f32;
    let a = rect.min.y.to_pt() as f32;
    let b = rect.max.y.to_pt() as f32;
    if !x0.is_finite() || !x1.is_finite() || !a.is_finite() || !b.is_finite() {
        return None;
    }
    let (y0, y1) = if a < b { (a, b) } else { (b, a) };
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

#[derive(Clone)]
enum IndexCmd {
    Group {
        transform: Affine,
        children: Vec<IndexCmd>,
    },
    Leaf {
        bbox: [f32; 4],
        stroke: Option<f32>,
        glyph: bool,
    },
    Clip {
        bbox: [f32; 4],
        children: Vec<IndexCmd>,
    },
}

#[allow(clippy::too_many_arguments)]
fn walk(
    items: &[Item],
    ctx: &FontCtx,
    cache: &mut HashMap<(usize, u16, u32), Option<[f32; 4]>>,
    current: Affine,
    scale: f32,
    counts: &mut Counts,
    glyphs: &mut Vec<GlyphInfo>,
) -> Vec<IndexCmd> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Group {
                transform,
                items: children,
            } => {
                counts.commands += 1;
                let next = compose(current, *transform);
                out.push(IndexCmd::Group {
                    transform: *transform,
                    children: walk(children, ctx, cache, next, scale, counts, glyphs),
                });
            }
            Item::Clip(shape, children) => {
                counts.commands += 1;
                out.push(IndexCmd::Clip {
                    bbox: path_bounds(shape),
                    children: walk(children, ctx, cache, current, scale, counts, glyphs),
                });
            }
            Item::Fill(shape, _) | Item::GradientFill(shape, _) => {
                counts.commands += 1;
                out.push(IndexCmd::Leaf {
                    bbox: path_bounds(shape),
                    stroke: None,
                    glyph: false,
                });
            }
            Item::Stroke(shape, _, width) => {
                counts.commands += 1;
                out.push(IndexCmd::Leaf {
                    bbox: path_bounds(shape),
                    stroke: Some(width * 2.0),
                    glyph: false,
                });
            }
            Item::StyledStroke(shape, _, style) | Item::DashedStroke(shape, _, style, _) => {
                counts.commands += 1;
                out.push(IndexCmd::Leaf {
                    bbox: path_bounds(shape),
                    stroke: Some(style.width * style.miter_limit * 2.0),
                    glyph: false,
                });
            }
            Item::Image { origin, size, .. } | Item::SmoothImage { origin, size, .. } => {
                counts.commands += 1;
                out.push(IndexCmd::Leaf {
                    bbox: [origin.0, origin.1, origin.0 + size.0, origin.1 + size.1],
                    stroke: None,
                    glyph: false,
                });
            }
            Item::Glyphs {
                font,
                size,
                glyphs: list,
                ..
            } => {
                let slot = ctx.slots[*font];
                let upem = ctx.upems[*font];
                let s = *size / upem;
                let dev = Affine([
                    current.0[0] * scale,
                    current.0[1] * scale,
                    current.0[2] * scale,
                    current.0[3] * scale,
                    current.0[4] * scale,
                    current.0[5] * scale,
                ]);
                let [a, b, c, d, _, _] = current.0;
                let gx = if a == 1.0 && b == 0.0 {
                    1.0
                } else {
                    (a * a + b * b).sqrt()
                };
                let gy = if c == 0.0 && d == 1.0 {
                    1.0
                } else {
                    (c * c + d * d).sqrt()
                };
                let sx = (scale * s * gx).abs();
                let sy = (scale * s * gy).abs();
                for glyph in list {
                    counts.glyphs += 1;
                    let Some(local) = ctx.glyph_box(cache, *font, glyph.id, *size) else {
                        continue;
                    };
                    counts.glyph_fills += 1;
                    counts.commands += 1;
                    let bbox_pt = [
                        glyph.baseline.0 + local[0],
                        glyph.baseline.1 + local[1],
                        glyph.baseline.0 + local[2],
                        glyph.baseline.1 + local[3],
                    ];
                    out.push(IndexCmd::Leaf {
                        bbox: bbox_pt,
                        stroke: None,
                        glyph: true,
                    });
                    let device = transform_box(bbox_pt, dev);
                    let origin = apply(dev, glyph.baseline);
                    glyphs.push(GlyphInfo {
                        key: (slot, glyph.id, sx.to_bits(), sy.to_bits()),
                        phase4: phase(origin, 4),
                        phase8: phase(origin, 8),
                        bbox: device,
                    });
                }
            }
        }
    }
    out
}

fn compose(parent: Affine, child: Affine) -> Affine {
    let [a, b, c, d, e, f] = parent.0;
    let [g, h, i, j, k, l] = child.0;
    Affine([
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ])
}

fn apply(m: Affine, p: (f32, f32)) -> (f32, f32) {
    let [a, b, c, d, e, f] = m.0;
    (a * p.0 + c * p.1 + e, b * p.0 + d * p.1 + f)
}

fn transform_box(b: [f32; 4], m: Affine) -> [f32; 4] {
    let corners = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])];
    let mut out = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for corner in corners {
        let (x, y) = apply(m, corner);
        out[0] = out[0].min(x);
        out[1] = out[1].min(y);
        out[2] = out[2].max(x);
        out[3] = out[3].max(y);
    }
    out
}

fn path_bounds(path: &Path) -> [f32; 4] {
    let mut b = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let mut add = |x: f32, y: f32| {
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
    };
    match path {
        Path::Circle { center, radius } => {
            add(center.0 - radius, center.1 - radius);
            add(center.0 + radius, center.1 + radius);
        }
        Path::Polyline { points, .. } => {
            for &(x, y) in points {
                add(x, y);
            }
        }
        Path::Curve { segments, .. } => {
            for segment in segments {
                match *segment {
                    Segment::Move(p) | Segment::Line(p) => add(p.0, p.1),
                    Segment::Quad(a, b) => {
                        add(a.0, a.1);
                        add(b.0, b.1);
                    }
                    Segment::Cubic(a, b, c) => {
                        add(a.0, a.1);
                        add(b.0, b.1);
                        add(c.0, c.1);
                    }
                    Segment::Close => {}
                }
            }
        }
    }
    b
}

fn phase((x, y): (f32, f32), levels: u32) -> (u8, u8) {
    let q = |v: f32| -> u8 {
        let frac = v - v.floor();
        ((frac * levels as f32).floor() as i32).clamp(0, levels as i32 - 1) as u8
    };
    (q(x), q(y))
}

#[derive(Clone, Copy)]
struct GridCell {
    surface: Region,
    core: Region,
}

fn grid_cells(width: u32, height: u32) -> Vec<GridCell> {
    let mut out = Vec::new();
    let span = |start: u32, end: u32, limit: u32, at: u32| {
        let left = start.max(at);
        let right = end.min(at.saturating_add(STEP));
        let origin = at.saturating_sub(MARGIN);
        let extent = limit.min(at.saturating_add(STEP + MARGIN)) - origin;
        (left, right - left, origin, extent)
    };
    for y in (0..height).step_by(STEP as usize) {
        for x in (0..width).step_by(STEP as usize) {
            let (cx, cw, sx, sw) = span(0, width, width, x);
            let (cy, ch, sy, sh) = span(0, height, height, y);
            out.push(GridCell {
                surface: Region {
                    x: sx,
                    y: sy,
                    width: sw,
                    height: sh,
                },
                core: Region {
                    x: cx,
                    y: cy,
                    width: cw,
                    height: ch,
                },
            });
        }
    }
    out
}

fn hits_glyph(tile: &Region, b: [f32; 4]) -> bool {
    let sx = tile.x as f32;
    let sy = tile.y as f32;
    let sw = tile.width as f32;
    let sh = tile.height as f32;
    !(b[2] < sx - 1.0 || b[3] < sy - 1.0 || b[0] > sx + sw + 1.0 || b[1] > sy + sh + 1.0)
}

type InvocationStats = (usize, usize, usize, usize, u64, u64, u64);

fn invocation_stats(glyphs: &[GlyphInfo], cells: &[GridCell]) -> InvocationStats {
    let mut invocations = 0usize;
    let mut base_keys = HashSet::new();
    let mut q4_keys = HashSet::new();
    let mut q8_keys = HashSet::new();
    let mut base_bytes = HashMap::new();
    let mut q4_bytes = HashMap::new();
    let mut q8_bytes = HashMap::new();
    for glyph in glyphs {
        let mut used = false;
        for cell in cells {
            if hits_glyph(&cell.surface, glyph.bbox) {
                invocations += 1;
                used = true;
            }
        }
        if !used {
            continue;
        }
        let width = (glyph.bbox[2].ceil() - glyph.bbox[0].floor()).max(0.0) as u64;
        let height = (glyph.bbox[3].ceil() - glyph.bbox[1].floor()).max(0.0) as u64;
        let bytes = width * height;
        base_keys.insert(glyph.key);
        base_bytes.entry(glyph.key).or_insert(bytes);
        let k4 = (glyph.key, glyph.phase4.0, glyph.phase4.1);
        q4_keys.insert(k4);
        q4_bytes.entry(k4).or_insert(bytes);
        let k8 = (glyph.key, glyph.phase8.0, glyph.phase8.1);
        q8_keys.insert(k8);
        q8_bytes.entry(k8).or_insert(bytes);
    }
    (
        invocations,
        base_keys.len(),
        q4_keys.len(),
        q8_keys.len(),
        base_bytes.values().sum(),
        q4_bytes.values().sum(),
        q8_bytes.values().sum(),
    )
}

fn strip_glyphs(items: Vec<Item>) -> Vec<Item> {
    items
        .into_iter()
        .filter_map(|item| match item {
            Item::Glyphs { .. } => None,
            Item::Group {
                transform,
                items: children,
            } => Some(Item::Group {
                transform,
                items: strip_glyphs(children),
            }),
            Item::Clip(shape, children) => Some(Item::Clip(shape, strip_glyphs(children))),
            other => Some(other),
        })
        .collect()
}

fn strip_index(items: Vec<IndexCmd>) -> Vec<IndexCmd> {
    items
        .into_iter()
        .filter_map(|item| match item {
            IndexCmd::Leaf { glyph: true, .. } => None,
            IndexCmd::Group {
                transform,
                children,
            } => Some(IndexCmd::Group {
                transform,
                children: strip_index(children),
            }),
            IndexCmd::Clip { bbox, children } => Some(IndexCmd::Clip {
                bbox,
                children: strip_index(children),
            }),
            other => Some(other),
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Entry {
    rect: Rect,
}

fn build_index(items: &[IndexCmd], scale: f32) -> Vec<Entry> {
    let mut entries = Vec::with_capacity(items.len() * 2);
    let ts = Transform::from_scale(scale, scale);
    visit_index(items, ts, 0.0, false, &mut entries);
    entries
}

fn enabled(items: &[IndexCmd], parent_indexed: bool) -> bool {
    parent_indexed || items.len() >= 32
}

fn slack(t: Transform) -> f32 {
    4.0 * f32::EPSILON * (t.tx.abs().max(t.ty.abs()) + 16_777_216.0)
}

fn visit_index(
    items: &[IndexCmd],
    ts: Transform,
    error: f32,
    parent_indexed: bool,
    entries: &mut Vec<Entry>,
) -> Option<Rect> {
    let indexed = enabled(items, parent_indexed);
    let mut combined: Option<Rect> = None;
    for item in items {
        let start = entries.len();
        if indexed {
            entries.push(Entry {
                rect: Rect::from_xywh(0., 0., 0., 0.).unwrap(),
            });
        }
        let mut pad = 0.0;
        let mut rounding = error;
        let rect = match item {
            IndexCmd::Group {
                transform,
                children,
            } => {
                let local = Transform::from_row(
                    transform.0[0],
                    transform.0[1],
                    transform.0[2],
                    transform.0[3],
                    transform.0[4],
                    transform.0[5],
                );
                let t = ts.pre_concat(local);
                let det = t.sx * t.sy - t.kx * t.ky;
                assert!(t.is_valid() && det.is_finite() && det != 0.0);
                let child = visit_index(children, t, error + slack(t), indexed, entries);
                if !indexed {
                    continue;
                }
                child.unwrap_or(entries[start].rect)
            }
            IndexCmd::Leaf { bbox, stroke, .. } => {
                if let Some(coeff) = stroke {
                    let (sx, sy) = ts.get_scale();
                    let extent = coeff * sx.max(sy);
                    assert!(extent.is_finite() && extent <= 16_777_216.0);
                    pad = extent;
                }
                rounding += slack(ts);
                let base = Rect::from_ltrb(bbox[0], bbox[1], bbox[2], bbox[3]).unwrap();
                base.transform(ts).unwrap()
            }
            IndexCmd::Clip { bbox, children } => {
                visit_index(children, ts, error, indexed, entries);
                let base = Rect::from_ltrb(bbox[0], bbox[1], bbox[2], bbox[3]).unwrap();
                base.transform(ts).unwrap()
            }
        };
        let group = matches!(item, IndexCmd::Group { .. });
        if !group
            && [rect.left(), rect.right(), rect.top(), rect.bottom()]
                .iter()
                .any(|x| x.abs() > 16_777_216.0)
        {
            panic!("index bounds overflow");
        }
        if indexed {
            let r = if group {
                rect
            } else {
                let d = (pad + rounding + 3.0).min(33_554_432.0);
                Rect::from_ltrb(
                    rect.left() - d,
                    rect.top() - d,
                    rect.right() + d,
                    rect.bottom() + d,
                )
                .unwrap()
            };
            entries[start] = Entry { rect: r };
            combined = Some(if let Some(b) = combined {
                b.join(&r).unwrap()
            } else {
                r
            });
        }
    }
    combined
}

struct Timings {
    index: (u128, u128),
    glyph: (u128, u128),
    nonglyph: (u128, u128),
    copy: (u128, u128),
    total: (u128, u128),
}

fn time_once<T>(f: impl FnOnce() -> T) -> (T, u128) {
    let start = Instant::now();
    let value = f();
    (value, start.elapsed().as_nanos())
}

#[allow(clippy::too_many_arguments)]
fn time_stages(
    full_page: &PreparedPage,
    no_page: &PreparedPage,
    empty_page: &PreparedPage,
    request: Request,
    index_full: &[IndexCmd],
    index_nog: &[IndexCmd],
    scale: f32,
    cells: &[GridCell],
    width: u32,
    height: u32,
) -> Timings {
    let render = |page: &PreparedPage| -> u128 {
        time_once(|| drop(black_box(page.render(request).unwrap()))).1
    };
    let tile = vec![0u8; max_surface_bytes(cells)];
    let mut target = vec![0u8; width as usize * height as usize * 4];
    let copy_once = |tile: &[u8], target: &mut [u8]| -> u128 {
        time_once(|| {
            for cell in cells {
                let c = cell.core;
                let b = cell.surface;
                let len = c.width as usize * 4;
                for y in c.y..c.y + c.height {
                    let start = |r: Region| {
                        ((y - r.y) as usize * r.width as usize + (c.x - r.x) as usize) * 4
                    };
                    let (dst, src) = (start(c), start(b));
                    target[dst..dst + len].copy_from_slice(&tile[src..src + len]);
                }
            }
            black_box(target[0]);
        })
        .1
    };
    for _ in 0..WARMUPS {
        let _ = render(full_page);
        let _ = render(no_page);
        let _ = render(empty_page);
        black_box(build_index(index_full, scale).len());
        black_box(build_index(index_nog, scale).len());
        let _ = copy_once(&tile, &mut target);
    }
    let mut index_values = Vec::with_capacity(SAMPLES);
    let mut glyph_values = Vec::with_capacity(SAMPLES);
    let mut nonglyph_values = Vec::with_capacity(SAMPLES);
    let mut copy_values = Vec::with_capacity(SAMPLES);
    let mut total_values = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let full_ns = render(full_page);
        let no_ns = render(no_page);
        let empty_ns = render(empty_page);
        let index_full_ns = time_once(|| black_box(build_index(index_full, scale).len())).1;
        let index_nog_ns = time_once(|| black_box(build_index(index_nog, scale).len())).1;
        let copy_ns = copy_once(&tile, &mut target);
        let index_delta = index_full_ns.saturating_sub(index_nog_ns);
        glyph_values.push(
            full_ns
                .saturating_sub(no_ns)
                .saturating_sub(index_delta)
                .max(0),
        );
        nonglyph_values.push(
            no_ns
                .saturating_sub(empty_ns)
                .saturating_sub(index_nog_ns)
                .max(0),
        );
        index_values.push(index_full_ns);
        copy_values.push(copy_ns);
        total_values.push(full_ns);
    }
    timings(
        &index_values,
        &glyph_values,
        &nonglyph_values,
        &copy_values,
        &total_values,
    )
}

fn max_surface_bytes(cells: &[GridCell]) -> usize {
    cells
        .iter()
        .map(|c| c.surface.width as usize * c.surface.height as usize * 4)
        .max()
        .unwrap_or(0)
}

fn median_p95(mut values: Vec<u128>) -> (u128, u128) {
    assert_eq!(values.len(), SAMPLES);
    values.sort_unstable();
    let median = (values[24] + values[25]) / 2;
    let p95 = values[47];
    (median, p95)
}

fn timings(
    index: &[u128],
    glyph: &[u128],
    nonglyph: &[u128],
    copy: &[u128],
    total: &[u128],
) -> Timings {
    Timings {
        index: median_p95(index.to_vec()),
        glyph: median_p95(glyph.to_vec()),
        nonglyph: median_p95(nonglyph.to_vec()),
        copy: median_p95(copy.to_vec()),
        total: median_p95(total.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_and_eighth_phases_are_stable() {
        assert_eq!(phase((12.0, 12.99), 4), (0, 3));
        assert_eq!(phase((12.25, 12.5), 4), (1, 2));
        assert_eq!(phase((12.125, 12.875), 8), (1, 7));
        assert_eq!(phase((-0.25, -0.5), 4), (3, 2));
    }

    #[test]
    fn grid_matches_margin_and_edges() {
        let cells = grid_cells(833, 1089);
        assert_eq!(cells.len(), 4 * 5);
        assert_eq!(
            (
                cells[0].surface.x,
                cells[0].surface.y,
                cells[0].surface.width,
                cells[0].surface.height
            ),
            (0, 0, 280, 280)
        );
        assert_eq!(
            (
                cells[5].surface.x,
                cells[5].surface.y,
                cells[5].surface.width,
                cells[5].surface.height
            ),
            (232, 232, 304, 304)
        );
        assert_eq!(
            (
                cells[3].surface.x,
                cells[3].surface.width,
                cells[3].core.width
            ),
            (744, 89, 65)
        );
        assert_eq!(
            (
                cells[4].surface.x,
                cells[4].surface.width,
                cells[4].core.width
            ),
            (0, 280, 256)
        );
    }
}

#[test]
fn dashed_typst_fixture_matches_independent_raster_reference() {
    // Original fixture; no saved pixels regenerated. The standalone tool is
    // the only crate linking typst-render; the production path never calls it.
    const SOURCE: &str = r#"
#set page(width: 420pt, height: 320pt, margin: 0pt)
#place(top+left,dx:20pt,dy:30pt,line(length:380pt,stroke:(thickness:4pt,dash:(array:(12pt,8pt),phase:5pt))))
#place(top+left,dx:20pt,dy:60pt,line(length:380pt,stroke:(thickness:4pt,dash:(array:(0pt,13pt),phase:0pt),cap:"round")))
#place(top+left,dx:20pt,dy:90pt,line(length:380pt,stroke:(thickness:4pt,dash:(array:(8pt,4pt,12pt),phase:-3pt),cap:"square")))
#place(top+left,dx:25pt,dy:130pt,rect(width:115pt,height:100pt,stroke:(thickness:4pt,dash:(array:(12pt,7pt),phase:2pt),join:"round")))
#place(top+left,dx:160pt,dy:140pt,circle(radius:55pt,stroke:(thickness:4pt,dash:(array:(12pt,7pt),phase:6pt),cap:"round")))
#place(top+left,dx:285pt,dy:150pt,rotate(25deg,origin:top+left,rect(width:80pt,height:70pt,stroke:(thickness:3pt,dash:(array:(9pt,5pt),phase:3pt)))))
#place(top+left,dx:15pt,dy:280pt,line(length:380pt,stroke:(thickness:0.5pt,dash:(array:(12pt,8pt),phase:5pt))))
"#;
    let dir: std::path::PathBuf = std::env::temp_dir().join(format!(
        "inkfacet-dash-reference-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("page.typ");
    fs::write(&input, SOURCE).unwrap();
    let doc = compile(&input, &Options::default()).unwrap();
    fs::remove_file(&input).unwrap();
    fs::remove_dir(&dir).unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    let p = doc.import(1, Default::default()).unwrap();
    let prepared = PreparedPage::new(&p.scene).unwrap();
    for scale in [1.25, 2.] {
        let actual = prepared
            .render(Request {
                scale,
                ..Default::default()
            })
            .unwrap();
        let reference = crate::official(doc.page(1).unwrap(), scale.into());
        assert_eq!(actual.size(), (reference.width(), reference.height()));
        let (w, h) = actual.size();
        let a = actual.pixels().as_chunks::<4>().0;
        let b = reference.data().as_chunks::<4>().0;
        let mut changed = 0;
        let mut hairline = 0;
        let mut hard = 0;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if a[i] != b[i] {
                    changed += 1;
                    if y as f32 / scale > 270. {
                        hairline += 1;
                    } else if a[i][0].abs_diff(b[i][0]) > 64 {
                        hard += 1;
                    }
                }
            }
        }
        // Independent samples in interior and negative space. Include
        // a line after the tile boundary where phase must not restart.
        for (x, y, ink) in [
            (22., 30., true),
            (29., 30., false),
            (37., 30., true),
            (220., 30., true),
            (229., 30., false),
            (20., 60., true),
            (26., 60., false),
            (33., 60., true),
        ] {
            let i = ((y * scale) as u32 * w + (x * scale) as u32) as usize;
            let want = if ink { 0 } else { 255 };
            assert_eq!(a[i][0], want, "candidate scale={scale} ({x},{y})");
            assert_eq!(b[i][0], want, "reference scale={scale} ({x},{y})");
        }
        eprintln!(
            "dash reference {scale}x {w}x{h}: {changed} changed pixels ({hairline} in thin row), {hard} differences >64 outside thin row"
        );
        assert!(hard <= 16, "unexpected visible stroke disagreement: {hard}");
        assert!(changed <= 320, "too many changed pixels: {changed}");
    }
}
