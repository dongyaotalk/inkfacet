//! Rasterization boundaries depend only on the scaled page, never on the caller's crop.
use inkfacet_scene::Region;
use tiny_skia::Pixmap;

pub(crate) const STEP: u32 = 256;
const MARGIN: u32 = 24;

pub(crate) struct Cell {
    pub key: (u32, u32),
    pub surface: Region,
    core: Region,
}

pub(crate) fn cells(full: Region, r: Region) -> impl Iterator<Item = Cell> {
    let columns = (r.x / STEP * STEP..r.x + r.width).step_by(STEP as usize);
    let rows = (r.y / STEP * STEP..r.y + r.height).step_by(STEP as usize);
    rows.flat_map(move |y| {
        columns.clone().map(move |x| {
            let span = |start: u32, end: u32, limit: u32, at: u32| {
                let left = start.max(at);
                let right = end.min(at.saturating_add(STEP));
                let origin = at.saturating_sub(MARGIN);
                let extent = limit.min(at.saturating_add(STEP + MARGIN)) - origin;
                (left, right - left, origin, extent)
            };
            let (cx, cw, sx, sw) = span(r.x, r.x + r.width, full.width, x);
            let (cy, ch, sy, sh) = span(r.y, r.y + r.height, full.height, y);
            Cell {
                key: (x, y),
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
            }
        })
    })
}

impl Cell {
    pub fn copy(&self, tile: &Pixmap, target: &mut Pixmap, r: Region) {
        let c = self.core;
        let len = c.width as usize * 4;
        for y in c.y..c.y + c.height {
            let start =
                |b: Region| ((y - b.y) as usize * b.width as usize + (c.x - b.x) as usize) * 4;
            let (dst, src) = (start(r), start(self.surface));
            target.data_mut()[dst..dst + len].copy_from_slice(&tile.data()[src..src + len]);
        }
    }
}
