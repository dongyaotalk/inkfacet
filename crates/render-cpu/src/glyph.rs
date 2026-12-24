//! Bounded single-channel coverage mask cache for upright, scale-translate glyphs.
//!
//! The cache stores rasterized coverage relative to an integer full-page origin
//! plus a quantized subpixel phase. Integer anchors are deliberately outside the
//! cache key: the same mask can be composited at any integer device position, and
//! tile origins are integer offsets, so full-page and tiled renders share pixels.
use super::*;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) const MAX_MASK_SIDE: u32 = 128;
pub(super) const MAX_CACHE_BYTES: u64 = 8 << 20;
/// Conservative per-entry charge for keys, pointers and hash-table metadata.
const ENTRY_OVERHEAD: u64 = 128;
/// Subpixel phases per axis (1/16 px). Full-page coordinates define the phase.
const PHASE_STEPS: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    font: usize,
    id: u16,
    sx: u32,
    sy: u32,
    px: u16,
    py: u16,
}

struct MaskData {
    width: u32,
    height: u32,
    /// Mask top-left relative to the integer quantized origin.
    left: i32,
    top: i32,
    data: Vec<u8>,
}

struct Entry {
    mask: Arc<MaskData>,
    cost: u64,
    last: u64,
}

pub(super) struct Cache {
    entries: HashMap<Key, Entry>,
    bytes: u64,
    capacity: u64,
    tick: u64,
}

impl Default for Cache {
    fn default() -> Self {
        Self::new()
    }
}

impl Cache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            capacity: 0,
            tick: 0,
        }
    }

    #[cfg(test)]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Set the hard cache byte ceiling. Shrinking evicts least-recently-used
    /// masks immediately; a zero ceiling leaves the cache empty.
    pub fn set_capacity(&mut self, capacity: u64) {
        self.capacity = capacity.min(MAX_CACHE_BYTES);
        if self.capacity == 0 {
            self.entries.clear();
            self.bytes = 0;
            return;
        }
        self.evict_to(self.capacity);
    }

    fn evict_to(&mut self, limit: u64) {
        while self.bytes > limit {
            if !self.evict_one() {
                break;
            }
        }
    }

    fn evict_one(&mut self) -> bool {
        let victim = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last)
            .map(|(&key, _)| key);
        if let Some(key) = victim
            && let Some(entry) = self.entries.remove(&key)
        {
            self.bytes -= entry.cost;
            return true;
        }
        false
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn hit(&mut self, key: &Key) -> Option<Arc<MaskData>> {
        let tick = self.next_tick();
        let entry = self.entries.get_mut(key)?;
        entry.last = tick;
        Some(Arc::clone(&entry.mask))
    }

    fn insert(&mut self, key: Key, mask: Arc<MaskData>, cost: u64) {
        if cost > self.capacity {
            return;
        }
        while self.bytes + cost > self.capacity {
            if !self.evict_one() {
                return;
            }
        }
        if let Some(entry) = self.entries.remove(&key) {
            self.bytes -= entry.cost;
        }
        let tick = self.next_tick();
        self.bytes += cost;
        self.entries.insert(
            key,
            Entry {
                mask,
                cost,
                last: tick,
            },
        );
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

fn quantize(value: f32) -> Option<(i32, u16)> {
    let base = value.floor();
    let anchor = anchor(base)?;
    let fraction = value - base;
    let mut step = (fraction * PHASE_STEPS).round() as i32;
    let mut anchor = anchor;
    if step >= PHASE_STEPS as i32 {
        step = 0;
        anchor = anchor.checked_add(1)?;
    }
    Some((anchor, step as u16))
}

fn fast_transform(full_ts: Transform, tf: Transform) -> bool {
    // The glyph's own placement flips the font y-axis, so an upright glyph has
    // positive sx and negative sy after composition. Verify the page/group
    // transform is positive scale+translate too, rejecting rotation, shear and
    // mirroring in page space.
    full_ts.kx == 0.0
        && full_ts.ky == 0.0
        && full_ts.sx > 0.0
        && full_ts.sy > 0.0
        && full_ts.sx.is_finite()
        && full_ts.sy.is_finite()
        && full_ts.tx.is_finite()
        && full_ts.ty.is_finite()
        && tf.kx == 0.0
        && tf.ky == 0.0
        && tf.sx > 0.0
        && tf.sy < 0.0
        && tf.sx.is_finite()
        && tf.sy.is_finite()
        && tf.tx.is_finite()
        && tf.ty.is_finite()
}

fn anchor(value: f32) -> Option<i32> {
    let floor = value.floor();
    (floor.is_finite() && floor >= i32::MIN as f32 + 1.0 && floor <= i32::MAX as f32 - 1.0)
        .then_some(floor as i32)
}

fn premultiply(color: Color) -> [u32; 4] {
    let [r, g, b, a] = color;
    let c = tiny_skia::Color::from_rgba8(r, g, b, a).premultiply();
    [
        (c.red() * 255.0 + 0.5) as u32,
        (c.green() * 255.0 + 0.5) as u32,
        (c.blue() * 255.0 + 0.5) as u32,
        (c.alpha() * 255.0 + 0.5) as u32,
    ]
}

fn div255(value: u32) -> u32 {
    (value + 255) >> 8
}

fn composite(
    canvas: &mut Pixmap,
    mask: &MaskData,
    color: Color,
    anchor_x: i32,
    anchor_y: i32,
    tile: (u32, u32),
    clip: Option<&Mask>,
) {
    let left = i64::from(anchor_x) - i64::from(tile.0) + i64::from(mask.left);
    let top = i64::from(anchor_y) - i64::from(tile.1) + i64::from(mask.top);
    let cw = i64::from(canvas.width());
    let ch = i64::from(canvas.height());
    let x_start = (-left).max(0);
    let x_end = i64::from(mask.width).min(cw - left);
    let y_start = (-top).max(0);
    let y_end = i64::from(mask.height).min(ch - top);
    if x_start >= x_end || y_start >= y_end {
        return;
    }
    let [sr, sg, sb, sa] = premultiply(color);
    let cw_usize = cw as usize;
    let clip_data = clip.map(Mask::data);
    let pixels = canvas.data_mut();
    let stride = mask.width as usize;
    for y in y_start as usize..y_end as usize {
        let dst_y = (top + y as i64) as usize;
        let src_row = y * stride;
        let dst_row = dst_y * cw_usize;
        let clip_row = dst_y * cw_usize;
        for x in x_start as usize..x_end as usize {
            let coverage = u32::from(mask.data[src_row + x]);
            if coverage == 0 {
                continue;
            }
            let dst_x = (left + x as i64) as usize;
            let mut r = sr;
            let mut g = sg;
            let mut b = sb;
            let mut a = sa;
            if let Some(data) = clip_data {
                let m = u32::from(data[clip_row + dst_x]);
                if m == 0 {
                    continue;
                }
                r = div255(r * m);
                g = div255(g * m);
                b = div255(b * m);
                a = div255(a * m);
            }
            // tiny-skia's lowp path scales premultiplied source by glyph
            // coverage before source-over, with the same div255 rounding.
            r = div255(r * coverage);
            g = div255(g * coverage);
            b = div255(b * coverage);
            a = div255(a * coverage);
            if a == 0 && r == 0 && g == 0 && b == 0 {
                continue;
            }
            let offset = (dst_row + dst_x) * 4;
            let pixel = &mut pixels[offset..offset + 4];
            let inv = 255 - a;
            pixel[0] = (r + div255(u32::from(pixel[0]) * inv)) as u8;
            pixel[1] = (g + div255(u32::from(pixel[1]) * inv)) as u8;
            pixel[2] = (b + div255(u32::from(pixel[2]) * inv)) as u8;
            pixel[3] = (a + div255(u32::from(pixel[3]) * inv)) as u8;
        }
    }
}

pub(super) struct Context<'a> {
    pub cache: &'a mut Cache,
    pub full_ts: Transform,
    pub tile: (u32, u32),
}

/// Draw one positioned glyph through the coverage-mask cache. Returns false
/// when the caller must use exact tiny-skia outline filling instead (rotated,
/// sheared, mirrored, oversized, unbudgeted or degenerate glyphs).
pub(super) fn try_draw(
    ctx: &mut Context<'_>,
    canvas: &mut Pixmap,
    glyph: &prepare::GlyphCommand,
    clip: Option<&Mask>,
) -> bool {
    if glyph.color[3] == 0 || ctx.cache.capacity == 0 {
        return glyph.color[3] == 0;
    }
    let tf = ctx.full_ts.pre_concat(glyph.placement);
    if !fast_transform(ctx.full_ts, tf) {
        return false;
    }
    let (Some((anchor_x, px)), Some((anchor_y, py))) = (quantize(tf.tx), quantize(tf.ty)) else {
        return false;
    };
    let key = Key {
        font: glyph.font,
        id: glyph.id,
        sx: tf.sx.to_bits(),
        sy: (-tf.sy).to_bits(),
        px,
        py,
    };
    if let Some(mask) = ctx.cache.hit(&key) {
        composite(
            canvas,
            &mask,
            glyph.color,
            anchor_x,
            anchor_y,
            ctx.tile,
            clip,
        );
        return true;
    }
    let origin_x = anchor_x as f32 + f32::from(px) / PHASE_STEPS;
    let origin_y = anchor_y as f32 + f32::from(py) / PHASE_STEPS;
    let qtf = Transform::from_row(tf.sx, 0.0, 0.0, tf.sy, origin_x, origin_y);
    let Some(bounds) = glyph.shape.bounds().transform(qtf) else {
        return false;
    };
    let left = bounds.left().floor();
    let top = bounds.top().floor();
    let right = bounds.right().ceil();
    let bottom = bounds.bottom().ceil();
    if !left.is_finite() || !top.is_finite() || !right.is_finite() || !bottom.is_finite() {
        return false;
    }
    let width_f = right - left;
    let height_f = bottom - top;
    if width_f <= 0.0
        || height_f <= 0.0
        || width_f > MAX_MASK_SIDE as f32
        || height_f > MAX_MASK_SIDE as f32
    {
        return false;
    }
    let width = width_f as u32;
    let height = height_f as u32;
    let cost = u64::from(width) * u64::from(height) + ENTRY_OVERHEAD;
    if cost > ctx.cache.capacity {
        return false;
    }
    let Some(mut mask) = Mask::new(width, height) else {
        return false;
    };
    let local = qtf.post_translate(-left, -top);
    mask.fill_path(&glyph.shape, FillRule::Winding, true, local);
    let data = mask.take();
    let Ok(left_i) = i32::try_from(left as i64 - i64::from(anchor_x)) else {
        return false;
    };
    let Ok(top_i) = i32::try_from(top as i64 - i64::from(anchor_y)) else {
        return false;
    };
    let mask = Arc::new(MaskData {
        width,
        height,
        left: left_i,
        top: top_i,
        data,
    });
    ctx.cache.insert(key, Arc::clone(&mask), cost);
    composite(
        canvas,
        &mask,
        glyph.color,
        anchor_x,
        anchor_y,
        ctx.tile,
        clip,
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepare::GlyphCommand;
    use inkfacet_scene::Color;
    use tiny_skia::{PathBuilder, Transform};

    fn rect_path(width: f32, height: f32) -> tiny_skia::Path {
        let mut builder = PathBuilder::new();
        builder.move_to(0.0, 0.0);
        builder.line_to(width, 0.0);
        builder.line_to(width, height);
        builder.line_to(0.0, height);
        builder.close();
        builder.finish().unwrap()
    }

    fn glyph(id: u16, color: Color, placement: Transform) -> GlyphCommand {
        GlyphCommand {
            shape: Arc::new(rect_path(8.0, 10.0)),
            color,
            placement,
            font: 0,
            id,
        }
    }

    fn placement() -> Transform {
        Transform::from_translate(2.3, 4.7).pre_scale(1.0, -1.0)
    }

    #[test]
    fn cache_hits_reuse_one_mask_and_clear_at_zero_capacity() {
        let mut cache = Cache::new();
        cache.set_capacity(1024);
        let command = glyph(7, [10, 20, 30, 200], placement());
        let mut canvas = Pixmap::new(64, 64).unwrap();
        {
            let mut ctx = Context {
                cache: &mut cache,
                full_ts: Transform::identity(),
                tile: (0, 0),
            };
            assert!(try_draw(&mut ctx, &mut canvas, &command, None));
            let bytes = ctx.cache.bytes();
            assert!(bytes > 0 && bytes <= 1024);
            assert_eq!(ctx.cache.len(), 1);
            assert!(try_draw(&mut ctx, &mut canvas, &command, None));
            assert_eq!(ctx.cache.bytes(), bytes);
            assert_eq!(ctx.cache.len(), 1);
        }
        let twice = canvas.data().to_vec();
        let mut single = Pixmap::new(64, 64).unwrap();
        {
            let mut fresh = Cache::new();
            fresh.set_capacity(1024);
            let mut ctx = Context {
                cache: &mut fresh,
                full_ts: Transform::identity(),
                tile: (0, 0),
            };
            assert!(try_draw(&mut ctx, &mut single, &command, None));
        }
        let first_draw = single.data().to_vec();
        assert_ne!(twice, first_draw);
        assert!(twice.iter().zip(&first_draw).any(|(a, b)| a != b));

        cache.set_capacity(0);
        assert_eq!(cache.bytes(), 0);
        assert_eq!(cache.len(), 0);
        let mut ctx = Context {
            cache: &mut cache,
            full_ts: Transform::identity(),
            tile: (0, 0),
        };
        assert!(!try_draw(&mut ctx, &mut canvas, &command, None));
    }

    #[test]
    fn capacity_ceiling_evicts_within_bound_and_rejects_masks_too_large() {
        let mut cache = Cache::new();
        cache.set_capacity(450);
        let mut canvas = Pixmap::new(64, 64).unwrap();
        for id in 0..40 {
            let command = glyph(id, [0, 0, 0, 255], placement());
            {
                let mut ctx = Context {
                    cache: &mut cache,
                    full_ts: Transform::identity(),
                    tile: (0, 0),
                };
                assert!(try_draw(&mut ctx, &mut canvas, &command, None));
                assert!(ctx.cache.bytes() <= 450);
            }
        }
        assert!(cache.len() <= 2);

        let oversized = GlyphCommand {
            shape: Arc::new(rect_path(200.0, 200.0)),
            color: [0, 0, 0, 255],
            placement: placement(),
            font: 0,
            id: 99,
        };
        let before = cache.bytes();
        let mut ctx = Context {
            cache: &mut cache,
            full_ts: Transform::identity(),
            tile: (0, 0),
        };
        assert!(!try_draw(&mut ctx, &mut canvas, &oversized, None));
        assert_eq!(ctx.cache.bytes(), before);
    }

    #[test]
    fn rotated_sheared_mirrored_and_tiny_budget_glyphs_fall_back() {
        for full_ts in [
            Transform::from_row(1.0, 0.2, -0.2, 1.0, 0.0, 0.0),
            Transform::from_row(1.0, 0.0, 0.3, 1.0, 0.0, 0.0),
            Transform::from_scale(-1.0, 1.0),
        ] {
            let mut cache = Cache::new();
            cache.set_capacity(1024);
            let command = glyph(8, [0, 0, 0, 255], placement());
            let mut canvas = Pixmap::new(64, 64).unwrap();
            let mut ctx = Context {
                cache: &mut cache,
                full_ts,
                tile: (0, 0),
            };
            assert!(!try_draw(&mut ctx, &mut canvas, &command, None));
            assert_eq!(ctx.cache.bytes(), 0);
        }
        let mut cache = Cache::new();
        cache.set_capacity(1);
        let command = glyph(8, [0, 0, 0, 255], placement());
        let mut canvas = Pixmap::new(64, 64).unwrap();
        let mut ctx = Context {
            cache: &mut cache,
            full_ts: Transform::identity(),
            tile: (0, 0),
        };
        assert!(!try_draw(&mut ctx, &mut canvas, &command, None));
        assert_eq!(ctx.cache.bytes(), 0);
    }
}
