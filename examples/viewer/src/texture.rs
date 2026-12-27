//! The only copy from the renderer into a page texture.
use crate::host::Display;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::time::{Duration, Instant};

pub const MAX_PIXELS: u64 = 8 * 1024 * 1024;
const MAX_EDGE: usize = 4096;

fn convert(size: [usize; 2], rgba: &[u8], limit: usize) -> Result<ColorImage, String> {
    let [w, h] = size;
    if w == 0
        || h == 0
        || w.max(h) > limit.min(MAX_EDGE)
        || w.checked_mul(h)
            .is_none_or(|n| n > MAX_PIXELS as usize || n.checked_mul(4) != Some(rgba.len()))
    {
        return Err(format!(
            "Unsupported texture {w} x {h}. Reduce the window size or zoom."
        ));
    }
    Ok(ColorImage::from_rgba_premultiplied(size, rgba))
}

#[derive(Default)]
pub struct Texture {
    pub handle: Option<TextureHandle>,
    pub uploads: usize,
}

impl Texture {
    pub fn submit(&mut self, ctx: &Context, frame: &Display) -> Result<[Duration; 2], String> {
        let limit = ctx.input(|i| i.max_texture_side);
        let start = Instant::now();
        let (w, h) = frame.raster.size();
        if (w, h) != (frame.region.width, frame.region.height) {
            return Err("Viewport dimensions changed".into());
        }
        let size = [w as usize, h as usize];
        let image = convert(size, frame.raster.pixels(), limit)?;
        let converted = Instant::now();
        let options = TextureOptions::NEAREST;
        if let Some(tex) = &mut self.handle
            && tex.resolution() == size
        {
            tex.set(image, options);
        } else {
            self.handle = None;
            self.handle = Some(ctx.load_texture("page", image, options));
        }
        self.uploads += 1;
        Ok([converted - start, converted.elapsed()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    #[test]
    fn premultiplied_edges_reach_the_texture_unchanged() {
        let rgba = [
            128, 0, 0, 128, 0, 0, 0, 0, 1, 2, 3, 4, 0, 0, 0, 255, 255, 255, 255, 255,
        ];
        let image = convert([5, 1], &rgba, 64).unwrap();
        for (pixel, &bytes) in image.pixels().iter().zip(rgba.as_chunks::<4>().0) {
            assert_eq!(pixel.to_array(), bytes);
        }
        let red = image.pixels()[0];
        assert_eq!(Color32::BLACK.blend(red), Color32::from_rgb(128, 0, 0));
        assert_eq!(Color32::WHITE.blend(red), Color32::from_rgb(255, 127, 127));
        assert!(convert([5, 1], &rgba, 4).is_err());
        assert!(convert([1, 5], &rgba[..16], 5).is_err());
        assert!(convert([usize::MAX, 2], &[], usize::MAX).is_err());
    }
}
