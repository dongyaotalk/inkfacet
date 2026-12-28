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
            Path::Curve { segments, .. } => {
                let mut open = false;
                let mut ink = false;
                for &seg in segments {
                    match seg {
                        Segment::Move(p) => {
                            valid(finite(p) && (!open || ink))?;
                            open = true;
                            ink = false;
                        }
                        Segment::Close => {
                            valid(open && ink)?;
                            open = false;
                        }
                        command => {
                            valid(
                                open && match command {
                                    Segment::Line(p) => finite(p),
                                    Segment::Quad(a, b) => finite(a) && finite(b),
                                    Segment::Cubic(a, b, c) => finite(a) && finite(b) && finite(c),
                                    _ => false,
                                },
                            )?;
                            ink = true;
                        }
                    }
                }
                ink
            }
            Path::Circle { center, radius } => finite(*center) && positive(*radius),
            Path::Polyline { points, .. } => {
                points.len() >= 2 && points.iter().copied().all(finite)
            }
        })
    }
}

impl Gradient {
    /// Validate the independent shader data before any backend allocation.
    pub fn validate(&self) -> Result<(), Error> {
        let invalid = || Error::Gradient("invalid or excessive shader geometry or stops");
        let within = |v: f32| v.is_finite() && v.abs() <= Self::MAX_COORD;
        let point = |(x, y): Point| within(x) && within(y);
        let unit = |v: f32| (0. ..=1.).contains(&v);
        let n = self.stops.len();
        if !(2..=Self::MAX_STOPS).contains(&n)
            || self
                .stops
                .iter()
                .any(|s| !unit(s.offset) || !s.rgba.iter().copied().all(unit))
            || self
                .stops
                .windows(2)
                .any(|w| w[1].offset - w[0].offset < Self::MIN_INTERVAL)
        {
            return Err(invalid());
        }
        // Pad can add two implicit stops; count them against the same cap
        // and avoid ill-conditioned tiny intervals in the backend.
        let first = self.stops[0].offset;
        let last = self.stops[n - 1].offset;
        if n + usize::from(first != 0.) + usize::from(last != 1.) > Self::MAX_STOPS
            || (first != 0. && first < Self::MIN_INTERVAL)
            || (last != 1. && 1. - last < Self::MIN_INTERVAL)
        {
            return Err(invalid());
        }
        let [a, b, c, d, e, f] = self.transform.0;
        if ![a, b, c, d, e, f].into_iter().all(within) {
            return Err(invalid());
        }
        let [a, b, c, d, e, f] = [a, b, c, d, e, f].map(f64::from);
        let determinant = a * d - b * c;
        if determinant == 0.
            || !determinant.is_finite()
            || [
                d / determinant,
                -b / determinant,
                -c / determinant,
                a / determinant,
                (c * f - d * e) / determinant,
                (b * e - a * f) / determinant,
            ]
            .iter()
            .any(|v| !v.is_finite() || v.abs() > f64::from(Self::MAX_COORD))
        {
            return Err(invalid());
        }
        let distance = |a: Point, b: Point| {
            (f64::from(a.0) - f64::from(b.0)).hypot(f64::from(a.1) - f64::from(b.1))
        };
        let magnitude = |(x, y): Point| f64::from(x.abs().max(y.abs()));
        // Bound cancellation in the backend's additional unit-axis mapping.
        let relative_ok =
            |a: Point, b: Point, length: f64| magnitude(a).max(magnitude(b)) <= length * 1_048_576.;
        let good = match self.kind {
            GradientKind::Linear { start, end } => {
                let length = distance(start, end);
                point(start)
                    && point(end)
                    && length >= f64::from(Self::MIN_GEOMETRY)
                    && relative_ok(start, end, length)
            }
            GradientKind::Radial {
                focus,
                focal_radius,
                center,
                radius,
            } => {
                let center_distance = distance(focus, center);
                let clearance = f64::from(radius) - f64::from(focal_radius) - center_distance;
                point(focus) && point(center)
                    && within(focal_radius) && within(radius) && focal_radius>=0. && radius>0.
                    && clearance>=f64::from(Self::MIN_GEOMETRY)
                    // Reject near-degenerate radii instead of letting the
                    // backend round a nonzero focal radius to a point.
                    && (focal_radius==0. || focal_radius>=Self::MIN_GEOMETRY)
                    && (focus==center || center_distance>=f64::from(Self::MIN_GEOMETRY))
                    && f64::from(radius) <= clearance * 1_048_576.
                    && relative_ok(focus,center,clearance)
            }
        };
        if good { Ok(()) } else { Err(invalid()) }
    }

    pub fn stop_count(&self) -> usize {
        self.stops.len()
            + usize::from(self.stops.first().is_some_and(|s| s.offset != 0.))
            + usize::from(self.stops.last().is_some_and(|s| s.offset != 1.))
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
        self.validate_items(&self.items, 0, 0, &mut 0)
    }
    fn validate_items(
        &self,
        items: &[Item],
        depth: u8,
        groups: u8,
        stops: &mut usize,
    ) -> Result<u8, Error> {
        let mut peak = depth;
        for item in items {
            match item {
                Item::Group {
                    transform: Affine(m),
                    items,
                } => {
                    if groups >= 32 {
                        return Err(Error::GroupDepth);
                    }
                    let determinant = m[0] * m[3] - m[1] * m[2];
                    valid(
                        m.iter().all(|x| x.is_finite())
                            && determinant.is_finite()
                            && determinant != 0.,
                    )?;
                    peak = peak.max(self.validate_items(items, depth, groups + 1, stops)?);
                }
                Item::StyledStroke(shape, _, s) | Item::DashedStroke(shape, _, s, _) => {
                    valid(positive(s.width) && positive(s.miter_limit) && s.miter_limit >= 1.)?;
                    shape.validate()?;
                }
                Item::Fill(shape, _) => shape.validate()?,
                Item::GradientFill(shape, gradient) => {
                    shape.validate()?;
                    gradient.validate()?;
                    *stops = stops
                        .checked_add(gradient.stop_count())
                        .filter(|&v| v <= Gradient::MAX_PAGE_STOPS)
                        .ok_or(Error::Gradient("page stop budget exceeded"))?;
                }
                Item::Stroke(shape, _, width) => {
                    valid(positive(*width))?;
                    shape.validate()?;
                }
                Item::Clip(shape, children) => {
                    if depth >= 8 {
                        return Err(Error::ClipDepth);
                    }
                    shape.validate()?;
                    peak = peak.max(self.validate_items(children, depth + 1, groups, stops)?);
                }
                Item::Glyphs {
                    font, size, glyphs, ..
                } => {
                    self.fonts.get(*font).ok_or(Error::Font(*font))?;
                    valid(positive(*size) && glyphs.iter().all(|g| finite(g.baseline)))?;
                }
                Item::SmoothImage {
                    image,
                    origin,
                    size,
                }
                | Item::Image {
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
