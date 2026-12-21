use crate::{
    Error,
    geometry::{point, size},
    import::{Builder, Location, Problem},
};
use inkfacet_scene::{self as scene, Item};
use typst::{
    foundations::Smart,
    layout::{Point, Size},
    visualize::{ExchangeFormat, Image, ImageKind, ImageScaling, RasterFormat},
};

impl Builder {
    pub fn image(
        &mut self,
        image: &Image,
        origin: Point,
        dimensions: Size,
        at: &Location,
    ) -> Result<Item, Error> {
        let source = match image.kind() {
            ImageKind::Raster(r) => r,
            ImageKind::Svg(_) => return Err(at.unsupported("SVG image")),
            ImageKind::Pdf(_) => return Err(at.unsupported("PDF image")),
        };
        if source.format() != RasterFormat::Exchange(ExchangeFormat::Png) {
            return Err(at.unsupported("non-PNG image"));
        }
        if source.icc().is_some() {
            return Err(at.unsupported("image color profile"));
        }
        self.counts.images += 1;
        let id = if let Some(&id) = self.images.get(source.data()) {
            id
        } else {
            if animated(source.data().as_slice()) {
                return Err(at.unsupported("animated PNG"));
            }
            let (width, height) = (source.width(), source.height());
            let n = (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                .ok_or_else(|| at.error(Problem::Invalid("image size overflow".into())))?;
            at.charge(
                "resource bytes",
                &mut self.counts.resource_bytes,
                n,
                self.limits.resource_bytes,
            )?;
            // Typst has already decoded and oriented the image. Convert straight
            // channels once using integer rounding, preserving alpha.
            let mut pixels = source.dynamic().to_rgba8().into_raw();
            for [r, g, b, a] in pixels.as_chunks_mut::<4>().0 {
                for c in [r, g, b] {
                    *c = ((u16::from(*c) * u16::from(*a) + 127) / 255) as u8;
                }
            }
            let id = self.scene.images.len();
            self.scene.images.push(scene::Image {
                width,
                height,
                pixels,
            });
            self.images.insert(source.data().clone(), id);
            id
        };
        let origin = point(origin);
        let size = size(dimensions);
        Ok(match image.scaling() {
            Smart::Custom(ImageScaling::Pixelated) => Item::Image {
                image: id,
                origin,
                size,
            },
            Smart::Auto | Smart::Custom(ImageScaling::Smooth) => Item::SmoothImage {
                image: id,
                origin,
                size,
            },
        })
    }
}

// Typst decodes the default image. Do not silently flatten an animation.
// In a valid APNG the animation control chunk precedes the first IDAT.
fn animated(png: &[u8]) -> bool {
    let mut rest = png.get(8..).unwrap_or_default();
    while let Some((header, tail)) = rest.split_first_chunk::<8>() {
        match &header[4..] {
            b"acTL" => return true,
            b"IDAT" => break,
            _ => {}
        }
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let Some(next) = tail.get(length.saturating_add(4)..) else {
            break;
        };
        rest = next;
    }
    false
}

#[test]
fn animation_control_must_be_a_chunk_before_image_data() {
    assert!(animated(b"12345678\0\0\0\x04tEXtabcdABCD\0\0\0\x08acTL"));
    assert!(!animated(b"12345678\0\0\0\x04tEXtacTLABCD\0\0\0\x08IDAT"));
    assert!(!animated(b"12345678\0\0\0\x08IDAT\0\0\0\x08acTL"));
}
