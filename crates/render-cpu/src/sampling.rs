//! Tile-local sampling in premultiplied sRGB. No scaled source texture.
use tiny_skia::{FilterQuality, Mask, Pixmap, PixmapPaint, Transform};

pub(super) enum Sampling {
    Nearest,
    Smooth,
}

impl Sampling {
    pub(super) fn draw(&self, dst: &mut Pixmap, src: &Pixmap, t: Transform, mask: Option<&Mask>) {
        let quality = match self {
            Self::Nearest => FilterQuality::Nearest,
            Self::Smooth if t.kx != 0. || t.ky != 0. => FilterQuality::Bilinear,
            Self::Smooth
                if t.sx == 1. && t.sy == 1. && t.tx.fract() == 0. && t.ty.fract() == 0. =>
            {
                FilterQuality::Nearest
            }
            Self::Smooth => return aligned(dst, src, t, mask),
        };
        dst.draw_pixmap(
            0,
            0,
            src.as_ref(),
            &PixmapPaint {
                quality,
                ..Default::default()
            },
            t,
            mask,
        );
    }
}

// Project the destination pixel onto a source axis. A unit footprint
// interpolates adjacent pixel centers. A wider one averages all covered
// samples. Clip to the texture and renormalize at the edges.
#[derive(Clone, Copy)]
struct Span {
    lo: f64,
    hi: f64,
}
impl Span {
    fn at(pixel: u32, translation: f32, scale: f32, count: u32) -> Option<Self> {
        let center = (f64::from(pixel) + 0.5 - f64::from(translation)) / f64::from(scale);
        if !(0.0..f64::from(count)).contains(&center) {
            return None;
        }
        let radius = 0.5 / f64::from(scale).abs().min(1.);
        Some(Self {
            lo: (center - radius).max(0.),
            hi: (center + radius).min(f64::from(count)),
        })
    }
    fn taps(self) -> impl Iterator<Item = (usize, f64)> {
        (self.lo.floor() as usize..self.hi.ceil() as usize).map(move |i| {
            let overlap = self.hi.min((i + 1) as f64) - self.lo.max(i as f64);
            (i, overlap / (self.hi - self.lo))
        })
    }
}

fn aligned(dst: &mut Pixmap, src: &Pixmap, t: Transform, mask: Option<&Mask>) {
    let (w, h) = (dst.width(), dst.height());
    let pixels = dst.data_mut().as_chunks_mut::<4>().0;
    let source = src.data().as_chunks::<4>().0;
    for y in 0..h {
        let Some(vertical) = Span::at(y, t.ty, t.sy, src.height()) else {
            continue;
        };
        for x in 0..w {
            let Some(horizontal) = Span::at(x, t.tx, t.sx, src.width()) else {
                continue;
            };
            let i = y as usize * w as usize + x as usize;
            let coverage = mask.map_or(255, |m| m.data()[i]);
            if coverage == 0 {
                continue;
            }
            let mut rgba = [0.; 4];
            for (row, wy) in vertical.taps() {
                for (col, wx) in horizontal.taps() {
                    let sample = source[row * src.width() as usize + col];
                    for (out, v) in rgba.iter_mut().zip(sample) {
                        *out += f64::from(v) * wx * wy;
                    }
                }
            }
            let alpha = f64::from(coverage) / 255.;
            let retain = 1. - rgba[3] * alpha / 255.;
            for (channel, v) in pixels[i].iter_mut().zip(rgba) {
                *channel = (v * alpha + f64::from(*channel) * retain).round() as u8;
            }
        }
    }
}
