use super::*;

fn finite((x, y): Point) -> bool {
    x.is_finite() && y.is_finite()
}
fn positive(x: f32) -> bool {
    x.is_finite() && x > 0.
}
fn valid(ok: bool) -> Result<(), Error> {
    if ok { Ok(()) } else { Err(Error::Geometry) }
}

impl Path {
    fn validate(&self) -> Result<(), Error> {
        valid(match self {
            Path::Circle { center, radius } => finite(*center) && positive(*radius),
            Path::Polyline { points, .. } => {
                points.len() >= 2 && points.iter().copied().all(finite)
            }
        })
    }
}

impl PageScene {
    /// Structural preflight. Returns the maximum simultaneously active clip count.
    /// Font formats and backend coordinate limits are checked during CPU preparation.
    pub fn validate(&self) -> Result<u8, Error> {
        valid(positive(self.size.0) && positive(self.size.1))?;
        for (i, image) in self.images.iter().enumerate() {
            let bytes = (u64::from(image.width) * u64::from(image.height)).checked_mul(4);
            if image.width == 0
                || image.height == 0
                || bytes != Some(image.pixels.len() as u64)
                || image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[..3].iter().any(|&v| v > p[3]))
            {
                return Err(Error::Image(i));
            }
        }
        self.validate_items(&self.items, 0)
    }
    fn validate_items(&self, items: &[Item], depth: u8) -> Result<u8, Error> {
        let mut peak = depth;
        for item in items {
            match item {
                Item::Fill(shape, _) => shape.validate()?,
                Item::Stroke(shape, _, width) => {
                    valid(positive(*width))?;
                    shape.validate()?;
                }
                Item::Clip(shape, children) => {
                    if depth >= 8 {
                        return Err(Error::ClipDepth);
                    }
                    shape.validate()?;
                    peak = peak.max(self.validate_items(children, depth + 1)?);
                }
                Item::Glyphs {
                    font, size, glyphs, ..
                } => {
                    self.fonts.get(*font).ok_or(Error::Font(*font))?;
                    valid(positive(*size) && glyphs.iter().all(|g| finite(g.baseline)))?;
                }
                Item::Image {
                    image,
                    origin,
                    size,
                } => {
                    self.images.get(*image).ok_or(Error::Image(*image))?;
                    valid(finite(*origin) && positive(size.0) && positive(size.1))?;
                }
            }
        }
        Ok(peak)
    }
}
