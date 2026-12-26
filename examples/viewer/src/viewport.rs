//! Views are requested in logical units relative to the page, before clipping.
use inkfacet_scene::{Error, Point, Region, Request};

pub fn physical(index: i64) -> Result<usize, String> {
    usize::try_from(index)
        .ok()
        .and_then(|i| i.checked_add(1))
        .ok_or_else(|| format!("invalid page index {index}"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    scale: f32,
    dpr: f64,
    region: Region,
}

impl Viewport {
    pub fn new(zoom: f64, dpr: f64, bounds: [f64; 4]) -> Result<Self, Error> {
        let scale = (zoom * dpr) as f32;
        if !scale.is_finite() || scale <= 0. || zoom <= 0. || dpr <= 0. {
            return Err(Error::Geometry);
        }
        let edge = |lo: f64, hi: f64| {
            if !lo.is_finite() || !hi.is_finite() || lo >= hi {
                return Err(Error::InvalidRegion);
            }
            let start = (lo * dpr).floor().max(0.);
            let end = (hi * dpr).ceil();
            if start >= end || end > u32::MAX as f64 {
                return Err(Error::InvalidRegion);
            }
            Ok((start as u32, (end - start) as u32))
        };
        let [left, top, right, bottom] = bounds;
        let (x, width) = edge(left, right)?;
        let (y, height) = edge(top, bottom)?;
        Ok(Self {
            scale,
            dpr,
            region: Region {
                x,
                y,
                width,
                height,
            },
        })
    }

    pub fn request(self, page: Point, max_pixels: u64) -> Result<Request, Error> {
        // Ask the engine for its rounded dimensions without allocating a surface.
        let full = Request {
            scale: self.scale,
            region: None,
            max_pixels: u64::MAX,
        }
        .target(page)?;
        let mut r = self.region;
        r.width = r.width.min(full.width.saturating_sub(r.x));
        r.height = r.height.min(full.height.saturating_sub(r.y));
        let req = Request {
            scale: self.scale,
            region: Some(r),
            max_pixels,
        };
        req.target(page)?;
        Ok(req)
    }

    // The texture's logical origin already accounts for scroll and margins.
    pub fn to_ui(self, pt: [f64; 2], origin: [f64; 2]) -> [f64; 2] {
        let s = f64::from(self.scale);
        [
            origin[0] + (pt[0] * s - f64::from(self.region.x)) / self.dpr,
            origin[1] + (pt[1] * s - f64::from(self.region.y)) / self.dpr,
        ]
    }

    pub fn to_page(self, ui: [f64; 2], origin: [f64; 2]) -> [f64; 2] {
        let s = f64::from(self.scale);
        [
            ((ui[0] - origin[0]) * self.dpr + f64::from(self.region.x)) / s,
            ((ui[1] - origin[1]) * self.dpr + f64::from(self.region.y)) / s,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_edges_round_out_then_clip_to_rounded_page() {
        let view = Viewport::new(1.25, 2., [50.1, 25.49, 90.2, 200.]).unwrap();
        let r = view.request((100., 80.1), 81 * 150).unwrap();
        assert_eq!(
            r.region,
            Some(Region {
                x: 100,
                y: 50,
                width: 81,
                height: 150
            })
        );
        assert_eq!(r.scale, 2.5);
        assert!(matches!(
            view.request((100., 80.1), 81 * 150 - 1),
            Err(Error::PixelBudget { .. })
        ));
        assert!(matches!(
            view.request((40., 80.), 99999),
            Err(Error::InvalidRegion)
        ));
        let tiny = Viewport::new(1., 1., [-2., -1., 8., 4.]).unwrap();
        assert_eq!(
            tiny.request((16384., 16384.), 32)
                .unwrap()
                .region
                .unwrap()
                .width,
            8
        );
    }

    #[test]
    fn anchored_points_round_trip() {
        let origin = [12., 8.];
        for dpr in [1., 1.25, 2.] {
            let view = Viewport::new(1.25, dpr, [50., 25., 150., 130.]).unwrap();
            let pt = [80., 40.];
            let ui = view.to_ui(pt, origin);
            if dpr == 2. {
                assert_eq!(ui, [62., 33.]);
            }
            let restored = view.to_page(ui, origin);
            for axis in 0..2 {
                assert!((pt[axis] - restored[axis]).abs() * f64::from(view.scale) < 1e-8);
            }
        }
    }

    #[test]
    fn rejects_bad_indices_extents_and_scales() {
        assert_eq!(physical(0), Ok(1));
        assert_eq!(physical(4), Ok(5));
        assert!(physical(-1).is_err());
        for bad in [0., -1., f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(Viewport::new(bad, 1., [0., 0., 1., 1.]).is_err());
            assert!(Viewport::new(1., bad, [0., 0., 1., 1.]).is_err());
            assert!(Viewport::new(1., 1., [0., 0., bad, 1.]).is_err());
        }
        assert!(Viewport::new(1., 2., [0., 0., u32::MAX as f64, 1.]).is_err());
        assert!(Viewport::new(1., 1., [3., 0., 2., 1.]).is_err());
    }
}
