//! A small, owned display list. Points start at the top left and Y grows downwards.
//! The scene has no dependency on a layout engine, font parser or raster backend.

mod validate;
use std::fmt;

pub type Point = (f32, f32);
/// Straight RGBA in sRGB order.
pub type Color = [u8; 4];

/// [a,b,c,d,e,f] maps (x,y) to (a*x+c*y+e, b*x+d*y+f).
#[derive(Clone, Copy, Debug)]
pub struct Affine(pub [f32; 6]);

#[derive(Clone, Copy, Debug)]
pub enum Rule {
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Clone, Copy, Debug)]
pub enum Cap {
    Butt,
    Round,
    Square,
}
#[derive(Clone, Copy, Debug)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}
#[derive(Clone, Copy, Debug)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    pub miter_limit: f32,
}

/// A bounded, owned dash pattern in local page units. Zero on-intervals
/// are retained for round and square dot caps. An odd list repeats once.
#[derive(Clone, Debug)]
pub struct Dash {
    intervals: Vec<f32>,
    phase: f32,
    period: f32,
}

impl Dash {
    pub const MAX_INTERVALS: usize = 64;
    pub const MIN_INTERVAL: f32 = 1. / 1024.;
    pub const MIN_PERIOD: f32 = 1. / 64.;
    pub const MAX_PERIOD: f32 = 1_000_000.;

    pub fn new(intervals: &[f32], phase: f32) -> Result<Self, Error> {
        let len = intervals.len();
        let n = len
            .checked_mul(1 + len % 2)
            .ok_or(Error::Dash("invalid or excessive intervals or phase"))?;
        if len == 0
            || n > Self::MAX_INTERVALS
            || !phase.is_finite()
            || intervals
                .iter()
                .any(|&v| !v.is_finite() || v < 0. || (v > 0. && v < Self::MIN_INTERVAL))
        {
            return Err(Error::Dash("invalid or excessive intervals or phase"));
        }
        let intervals: Vec<_> = intervals.iter().copied().cycle().take(n).collect();
        // Use the backend's f32 sum so its interval boundaries agree.
        let period: f32 = intervals.iter().sum();
        let shortest = intervals
            .iter()
            .copied()
            .filter(|v| *v > 0.)
            .fold(f32::INFINITY, f32::min);
        if !(Self::MIN_PERIOD..=Self::MAX_PERIOD).contains(&period)
            || period > shortest * 1_048_576.
        {
            return Err(Error::Dash("invalid or excessive intervals or phase"));
        }
        let phase = phase.rem_euclid(period);
        let phase = if phase == period { 0. } else { phase };
        Ok(Self {
            intervals,
            phase,
            period,
        })
    }
    pub fn intervals(&self) -> &[f32] {
        &self.intervals
    }
    pub fn phase(&self) -> f32 {
        self.phase
    }
    pub fn period(&self) -> f32 {
        self.period
    }
}

/// A straight (not premultiplied) sRGB color stop in [0, 1].
#[derive(Clone, Copy, Debug)]
pub struct GradientStop {
    pub offset: f32,
    pub rgba: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
pub enum GradientKind {
    Linear {
        start: Point,
        end: Point,
    },
    /// Nested circles in gradient space. A zero focal radius specifies a
    /// focus point. The shader transform can turn the circles into ellipses.
    Radial {
        focus: Point,
        focal_radius: f32,
        center: Point,
        radius: f32,
    },
}

/// Owned analytic fill. The transform maps gradient-space coordinates to
/// the same local coordinate system as the filled shape.
#[derive(Clone, Debug)]
pub struct Gradient {
    pub kind: GradientKind,
    pub transform: Affine,
    pub stops: Vec<GradientStop>,
}

impl Gradient {
    pub const MAX_STOPS: usize = 512;
    pub const MAX_PAGE_STOPS: usize = 65_536;
    pub const MIN_INTERVAL: f32 = 1. / 65_536.;
    pub const MIN_GEOMETRY: f32 = 1. / 1024.;
    pub const MAX_COORD: f32 = 16_777_216.;
}

#[derive(Clone, Debug)]
pub enum Path {
    Curve { segments: Vec<Segment>, rule: Rule },
    Circle { center: Point, radius: f32 },
    Polyline { points: Vec<Point>, closed: bool },
}

#[derive(Debug)]
pub struct Glyph {
    pub id: u16,
    pub baseline: Point,
}

#[derive(Debug)]
pub enum Item {
    Group {
        transform: Affine,
        items: Vec<Item>,
    },
    StyledStroke(Path, Color, StrokeStyle),
    DashedStroke(Path, Color, StrokeStyle, Dash),
    Fill(Path, Color),
    GradientFill(Path, Gradient),
    Stroke(Path, Color, f32),
    Clip(Path, Vec<Item>),
    Glyphs {
        font: usize,
        size: f32,
        color: Color,
        glyphs: Vec<Glyph>,
    },
    /// Filter premultiplied pixels when rescaling a continuous-tone image.
    SmoothImage {
        image: usize,
        origin: Point,
        size: Point,
    },
    /// Preserve hard pixel edges with nearest-neighbor sampling.
    Image {
        image: usize,
        origin: Point,
        size: Point,
    },
}

/// Premultiplied RGBA8, tightly packed in row-major order.
#[derive(Debug, Hash, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Hash, PartialEq, Eq)]
pub struct Font {
    pub bytes: Vec<u8>,
    pub index: u32,
}

#[derive(Debug)]
pub struct PageScene {
    pub size: Point,
    pub background: Color,
    pub items: Vec<Item>,
    pub fonts: Vec<Font>,
    pub images: Vec<Image>,
}

/// A rectangle on the scaled page's integer pixel grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub scale: f32,
    pub region: Option<Region>,
    /// Bounds the target only. Source images, masks and encoding have separate costs.
    pub max_pixels: u64,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            scale: 1.0,
            region: None,
            max_pixels: 16_777_216,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Geometry,
    Dash(&'static str),
    Gradient(&'static str),
    InvalidRegion,
    PixelBudget { requested: u64, limit: u64 },
    SurfaceBudget { requested: u64, limit: u64 },
    WorkBudget { requested: u64, limit: u64 },
    Font(usize),
    UnsupportedFont(usize),
    Glyph { font: usize, id: u16 },
    Image(usize),
    ClipDepth,
    GroupDepth,
    Encoding,
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Geometry => write!(f, "invalid geometry, page dimensions or scale"),
            Self::Dash(reason) => write!(f, "dashed stroke: {reason}"),
            Self::Gradient(reason) => write!(f, "shape gradient: {reason}"),
            Self::InvalidRegion => write!(f, "empty or out-of-bounds region"),
            Self::PixelBudget { requested, limit } => {
                write!(f, "target needs {requested} pixels, limit is {limit}")
            }
            Self::SurfaceBudget { requested, limit } => {
                write!(f, "surface needs {requested} bytes, limit is {limit}")
            }
            Self::WorkBudget { requested, limit } => write!(
                f,
                "active surfaces need {requested} bytes, limit is {limit}"
            ),
            Self::Font(id) => write!(f, "missing or invalid font {id}"),
            Self::UnsupportedFont(id) => write!(f, "unsupported font format at index {id}"),
            Self::Glyph { font, id } => write!(f, "missing outline for glyph {id} in font {font}"),
            Self::Image(id) => write!(f, "missing or invalid image {id}"),
            Self::GroupDepth => write!(f, "more than 32 transform groups"),
            Self::ClipDepth => write!(f, "more than eight nested clips"),
            Self::Encoding => write!(f, "failed to encode PNG"),
            Self::Cancelled => write!(f, "render cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl Request {
    /// Validate before allocating. A small viewport can fit even when the full page cannot.
    pub fn target(self, page: Point) -> Result<Region, Error> {
        let dimension = |pt: f32| {
            let px = (f64::from(pt) * f64::from(self.scale)).round();
            if !(pt > 0.0 && self.scale > 0.0 && px <= f64::from(u32::MAX)) {
                return Err(Error::Geometry);
            }
            Ok(px.max(1.0) as u32)
        };
        let (width, height) = (dimension(page.0)?, dimension(page.1)?);
        let r = self.region.unwrap_or(Region {
            x: 0,
            y: 0,
            width,
            height,
        });
        if r.width == 0
            || r.height == 0
            || r.x.checked_add(r.width).is_none_or(|end| end > width)
            || r.y.checked_add(r.height).is_none_or(|end| end > height)
        {
            return Err(Error::InvalidRegion);
        }
        let requested = u64::from(r.width) * u64::from(r.height);
        if requested > self.max_pixels {
            return Err(Error::PixelBudget {
                requested,
                limit: self.max_pixels,
            });
        }
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_once_and_accepts_the_exact_limit() {
        let mut request = Request {
            max_pixels: 15,
            ..Request::default()
        };
        assert_eq!(request.target((2.5, 5.0)).unwrap().width, 3);
        request.max_pixels -= 1;
        assert_eq!(
            request.target((2.5, 5.0)),
            Err(Error::PixelBudget {
                requested: 15,
                limit: 14
            })
        );
    }

    #[test]
    fn rejects_nonfinite_dimensions_and_invalid_rectangles() {
        for n in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::MAX] {
            let request = Request {
                scale: n,
                ..Request::default()
            };
            assert_eq!(request.target((5.0, 4.0)), Err(Error::Geometry));
            assert_eq!(Request::default().target((n, 1.0)), Err(Error::Geometry));
        }
        for (x, width) in [(0, 0), (9, 2), (u32::MAX, 1)] {
            let request = Request {
                region: Some(Region {
                    x,
                    y: 0,
                    width,
                    height: 1,
                }),
                ..Request::default()
            };
            assert_eq!(request.target((10.0, 10.0)), Err(Error::InvalidRegion));
        }
    }
}

#[cfg(test)]
mod dash_tests {
    use super::*;

    #[test]
    fn normalization_keeps_zero_dots_and_wraps_phase() {
        let dash = Dash::new(&[0., 4., 8.], -3.).unwrap();
        assert_eq!(dash.intervals(), &[0., 4., 8., 0., 4., 8.]);
        assert_eq!(dash.period(), 24.);
        assert_eq!(dash.phase(), 21.);
        let dash = Dash::new(&[5.], 1_000_000.).unwrap();
        assert_eq!(dash.intervals(), &[5., 5.]);
        assert_eq!(dash.phase(), 0.);
        assert_eq!(Dash::new(&[1.; 64], 0.).unwrap().intervals().len(), 64);
    }

    #[test]
    fn rejects_invalid_or_unrepresentable_dash_intervals() {
        for values in [
            &[][..],
            &[0., 0.],
            &[1., -1.],
            &[f32::NAN, 2.],
            &[1., f32::INFINITY],
            &[0.00001, 0.00001],
            &[1., 1e30],
            &[0.001, 10_000.],
            &[1.; 33],
            &[1.; 65],
        ] {
            assert!(
                matches!(Dash::new(values, 0.), Err(Error::Dash(_))),
                "{values:?}"
            );
        }
        for phase in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(Dash::new(&[2., 3.], phase).is_err());
        }
    }
}

#[cfg(test)]
mod gradient_tests {
    use super::*;
    fn gradient() -> Gradient {
        Gradient {
            kind: GradientKind::Linear {
                start: (0., 0.),
                end: (1., 0.),
            },
            transform: Affine([100., 0., 0., 80., 10., 20.]),
            stops: vec![
                GradientStop {
                    offset: 0.,
                    rgba: [1., 0., 0., 0.],
                },
                GradientStop {
                    offset: 1.,
                    rgba: [0., 0., 1., 1.],
                },
            ],
        }
    }

    #[test]
    fn validates_gradient_data_without_a_backend() {
        let g = gradient();
        assert_eq!(g.validate(), Ok(()));
        for transform in [
            [0., 0., 0., 1., 0., 0.],
            [1., 1., 1., 1., 0., 0.],
            [f32::NAN, 0., 0., 1., 0., 0.],
            [1e-10, 0., 0., 1., 0., 0.],
            [1., 0., 0., 1., f32::MAX, 0.],
        ] {
            let mut g = g.clone();
            g.transform = Affine(transform);
            assert!(matches!(g.validate(), Err(Error::Gradient(_))));
        }
        for kind in [
            GradientKind::Linear {
                start: (0., 0.),
                end: (0., 0.),
            },
            GradientKind::Linear {
                start: (0., 0.),
                end: (f32::INFINITY, 0.),
            },
            GradientKind::Radial {
                focus: (0., 0.),
                focal_radius: -0.2,
                center: (0., 0.),
                radius: 1.,
            },
            GradientKind::Radial {
                focus: (1., 0.),
                focal_radius: 0.,
                center: (0., 0.),
                radius: 1.,
            },
            GradientKind::Radial {
                focus: (0., 0.),
                focal_radius: 1.,
                center: (0., 0.),
                radius: 1.,
            },
        ] {
            let mut g = g.clone();
            g.kind = kind;
            assert!(matches!(g.validate(), Err(Error::Gradient(_))));
        }
        let mut radial = g.clone();
        radial.kind = GradientKind::Radial {
            focus: (0.2, 0.5),
            focal_radius: 0.,
            center: (0.5, 0.5),
            radius: 0.5,
        };
        assert_eq!(radial.validate(), Ok(()));
    }

    #[test]
    fn rejects_invalid_or_excessive_gradient_stops() {
        let g = gradient();
        for stops in [
            vec![],
            vec![g.stops[0]],
            vec![g.stops[0]; 513],
            vec![g.stops[1], g.stops[0]],
            vec![g.stops[0], g.stops[0]],
            vec![
                GradientStop {
                    offset: -0.1,
                    ..g.stops[0]
                },
                g.stops[1],
            ],
            vec![
                GradientStop {
                    offset: f32::NAN,
                    ..g.stops[0]
                },
                g.stops[1],
            ],
            vec![
                GradientStop {
                    offset: 0.,
                    rgba: [1.1, 0., 0., 1.],
                },
                g.stops[1],
            ],
            vec![
                GradientStop {
                    offset: 0.,
                    rgba: [0., 0., 0., f32::NAN],
                },
                g.stops[1],
            ],
            vec![
                g.stops[0],
                GradientStop {
                    offset: 1e-8,
                    ..g.stops[1]
                },
            ],
        ] {
            let mut g = g.clone();
            g.stops = stops;
            assert!(matches!(g.validate(), Err(Error::Gradient(_))));
        }
        let mut padded = g.clone();
        padded.stops[0].offset = 0.25;
        padded.stops[1].offset = 0.75;
        assert_eq!(padded.stop_count(), 4);
        assert_eq!(padded.validate(), Ok(()));
        let mut max = g;
        max.stops = (0..512)
            .map(|i| GradientStop {
                offset: i as f32 / 511.,
                rgba: [0., 0., 0., 1.],
            })
            .collect();
        assert_eq!(max.validate(), Ok(()));
        max.stops.last_mut().unwrap().offset = 0.999;
        assert!(max.validate().is_err());
    }
}
