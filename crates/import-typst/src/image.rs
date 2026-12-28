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
        let jpeg = match source.format() {
            RasterFormat::Exchange(ExchangeFormat::Png) => false,
            RasterFormat::Exchange(ExchangeFormat::Jpg) => true,
            _ => return Err(at.unsupported("raster format (expected PNG or JPEG)")),
        };
        if source.icc().is_some() {
            return Err(at.unsupported("image color profile"));
        }
        self.counts.images += 1;
        let id = if let Some(&id) = self.images.get(source.data()) {
            id
        } else {
            if jpeg {
                let (w, h) =
                    jpeg_dimensions(source.data().as_slice()).map_err(|e| at.unsupported(e))?;
                let oriented = if matches!(source.exif_rotation(), Some(5..=8)) {
                    (h, w)
                } else {
                    (w, h)
                };
                if oriented != (source.width(), source.height()) {
                    return Err(at.unsupported("inconsistent JPEG dimensions"));
                }
            } else if animated(source.data().as_slice()) {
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

/// Check the complete static JPEG marker envelope without allocating pixels.
/// Dimensions are encoded (before EXIF orientation). Entropy decoding is a
/// separate check: Typst owns it for imported frames, edition hosts must also
/// decode assets outside the selected page.
pub fn jpeg_dimensions(bytes: &[u8]) -> Result<(u32, u32), &'static str> {
    let mut rest = bytes
        .strip_prefix(&[0xff, 0xd8])
        .ok_or("invalid JPEG signature")?;
    let mut frame = None;
    let mut component_ids = [0; 3];
    let mut count = 0;
    let mut saw_scan = false;
    let mut scan_has_data = false;
    let mut progressive = false;
    let mut dc_components = 0u8;
    let mut entropy = false;
    let mut adobe_transform = None;
    let mut jfif = false;
    loop {
        if entropy {
            let i = rest
                .iter()
                .position(|&b| b == 0xff)
                .ok_or("truncated JPEG scan")?;
            scan_has_data |= i > 0;
            rest = &rest[i..];
        }
        if rest.first() != Some(&0xff) {
            return Err("missing JPEG marker");
        }
        while rest.first() == Some(&0xff) {
            rest = &rest[1..];
        }
        let (&tag, tail) = rest.split_first().ok_or("truncated JPEG marker")?;
        rest = tail;
        match tag {
            0 if entropy => {
                scan_has_data = true;
                continue;
            }
            0xd0..=0xd7 if entropy => continue,
            _ if entropy && !scan_has_data => return Err("empty JPEG entropy scan"),
            0xd9 if saw_scan && dc_components == (1 << count) - 1 && rest.is_empty() => {
                return frame.ok_or("missing JPEG frame");
            }
            // Standalone markers must not be interpreted as length fields.
            0 | 1 | 0xd0..=0xd9 => {
                return Err("unexpected standalone JPEG marker or trailing data");
            }
            _ => {}
        }
        entropy = false;
        let (len, tail) = rest
            .split_first_chunk::<2>()
            .ok_or("truncated JPEG segment")?;
        let n = usize::from(u16::from_be_bytes(*len))
            .checked_sub(2)
            .ok_or("invalid JPEG segment length")?;
        let (data, next) = tail.split_at_checked(n).ok_or("truncated JPEG segment")?;
        rest = next;
        match tag {
            0xc0 | 0xc2 => {
                let h = data.get(..6).ok_or("truncated JPEG frame")?;
                count = usize::from(h[5]);
                let height = u16::from_be_bytes([h[1], h[2]]);
                let width = u16::from_be_bytes([h[3], h[4]]);
                if frame.is_some()
                    || h[0] != 8
                    || width == 0
                    || height == 0
                    || !matches!(count, 1 | 3)
                    || data.len() != 6 + 3 * count
                {
                    return Err("unsupported JPEG frame or component count");
                }
                for (i, c) in data[6..].as_chunks::<3>().0.iter().enumerate() {
                    if component_ids[..i].contains(&c[0])
                        || !(1..=4).contains(&(c[1] >> 4))
                        || !(1..=4).contains(&(c[1] & 15))
                        || c[2] > 3
                    {
                        return Err("invalid JPEG frame component");
                    }
                    component_ids[i] = c[0];
                }
                progressive = tag == 0xc2;
                frame = Some((u32::from(width), u32::from(height)));
            }
            0xda => {
                let ns = usize::from(*data.first().ok_or("empty JPEG scan")?);
                if frame.is_none() || ns == 0 || ns > count || data.len() != 4 + 2 * ns {
                    return Err("invalid JPEG scan header");
                }
                let mut seen = 0u8;
                for c in data[1..1 + 2 * ns].as_chunks::<2>().0 {
                    let i = component_ids[..count]
                        .iter()
                        .position(|v| *v == c[0])
                        .ok_or("unknown JPEG scan component")?;
                    if seen & (1 << i) != 0 || c[1] >> 4 > 3 || c[1] & 15 > 3 {
                        return Err("invalid JPEG scan component");
                    }
                    seen |= 1 << i;
                }
                // Do not guess an unspecified three-channel color space from the
                // number of channels alone. JFIF/Adobe and the two common ID
                // conventions are affirmative evidence; reject conflicting tags.
                if count == 3 {
                    let rgb = component_ids == *b"RGB";
                    if (!jfif && adobe_transform.is_none() && !rgb && component_ids != [1, 2, 3])
                        || (rgb && (jfif || adobe_transform == Some(1)))
                        || (jfif && adobe_transform == Some(0))
                    {
                        return Err("unknown or conflicting JPEG color space");
                    }
                }
                if matches!(adobe_transform, Some(1)) && count != 3 {
                    return Err("unsupported JPEG color transform");
                }
                let ss = data[1 + ns * 2];
                let se = data[2 + ns * 2];
                let ah = data[3 + ns * 2] >> 4;
                let al = data[3 + ns * 2] & 15;
                if !progressive && (ss, se, ah, al) != (0, 63, 0, 0)
                    || progressive
                        && (ss > se
                            || se > 63
                            || (ss == 0 && se != 0)
                            || (ss > 0 && ns != 1)
                            || ah > 13
                            || al > 13
                            || (ah != 0 && ah != al + 1))
                {
                    return Err("invalid JPEG spectral selection");
                }
                if ss == 0 && ah == 0 {
                    if dc_components & seen != 0 {
                        return Err("duplicate JPEG DC scan");
                    }
                    dc_components |= seen;
                } else if dc_components & seen != seen {
                    return Err("JPEG scan before initial DC");
                }
                saw_scan = true;
                scan_has_data = false;
                entropy = true;
            }
            0xe0 if data.starts_with(b"JFIF\0") => {
                if saw_scan || data.len() < 14 {
                    return Err("invalid JFIF metadata");
                }
                jfif = true;
            }
            0xe1 if data.starts_with(b"G3FAX") => return Err("unsupported JPEG fax color space"),
            0xe8 if data.starts_with(b"SPIFF\0") => {
                return Err("unsupported SPIFF JPEG color space");
            }
            0xe2 if data.starts_with(b"ICC_PROFILE") => return Err("JPEG color profile"),
            0xe2 if data.starts_with(b"MPF\0") => return Err("multi-picture JPEG"),
            0xee if data.starts_with(b"Adobe") => {
                let t = *data.get(11).ok_or("truncated Adobe JPEG metadata")?;
                if t > 1 || adobe_transform.is_some() || saw_scan {
                    return Err("unsupported JPEG color transform");
                }
                adobe_transform = Some(t);
            }
            // Ordinary APP/COM metadata, Huffman and quantization tables, restart interval.
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return Err("unsupported JPEG frame or marker"),
        }
    }
}
