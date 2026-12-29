//! Compact decoded-to-raw byte mapping with explicit accounting.

use std::fmt;

/// A half-open byte range with `start <= end`.
///
/// Offsets are zero-based bytes in either the raw input or the decoded HTML
/// content, depending on which side of a [`SourceMap`] is queried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceSpan {
    start: usize,
    end: usize,
}

impl SourceSpan {
    /// Construct a half-open span when `start <= end`.
    pub const fn new(start: usize, end: usize) -> Option<Self> {
        if start <= end {
            Some(Self { start, end })
        } else {
            None
        }
    }

    /// Inclusive start byte offset.
    pub const fn start(&self) -> usize {
        self.start
    }

    /// Exclusive end byte offset.
    pub const fn end(&self) -> usize {
        self.end
    }

    /// Number of bytes in the half-open span.
    pub const fn len(&self) -> usize {
        self.end - self.start
    }

    /// Whether the span contains no bytes.
    pub const fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// How a [`MapSegment`] was produced while decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    /// Consecutive literal bytes copied one-to-one from the raw input.
    Literal,
    /// One JSON string escape decoded once to one or more UTF-8 bytes.
    Escape,
    /// One raw CRLF pair normalized to a single LF in compatibility mode.
    NormalizedCrlf,
}

/// One contiguous decoded-to-raw segment.
///
/// Long literal runs remain a single segment; each escape and each normalized
/// CRLF transition is its own segment. Every segment is charged
/// [`MapSegment::ACCOUNTED_BYTES`] bytes against `Limits::max_span_map_bytes`
/// regardless of how many decoded bytes it describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapSegment {
    decoded_start: usize,
    source_start: usize,
    decoded_len: u32,
    source_len: u32,
    kind: SegmentKind,
}

const _: () = assert!(std::mem::size_of::<MapSegment>() == 32);

impl MapSegment {
    /// Bytes charged against `Limits::max_span_map_bytes` for one segment.
    pub const ACCOUNTED_BYTES: usize = std::mem::size_of::<Self>();

    /// Decoded HTML byte range covered by this segment.
    pub const fn decoded(&self) -> SourceSpan {
        SourceSpan {
            start: self.decoded_start,
            end: self.decoded_start + self.decoded_len as usize,
        }
    }

    /// Raw input byte range covered by this segment.
    pub const fn source(&self) -> SourceSpan {
        SourceSpan {
            start: self.source_start,
            end: self.source_start + self.source_len as usize,
        }
    }

    /// How the decoded bytes were produced.
    pub const fn kind(&self) -> SegmentKind {
        self.kind
    }
}

/// Why a decoded byte range cannot be mapped back to the raw input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapRangeError {
    /// The requested decoded range is empty.
    EmptyRange,
    /// The requested range extends past the decoded content.
    OutOfBounds { offset: usize },
    /// The requested range starts or ends inside an escape or normalized CRLF segment.
    SplitsSegment { offset: usize },
}

impl fmt::Display for MapRangeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyRange => write!(formatter, "decoded range is empty"),
            Self::OutOfBounds { offset } => {
                write!(formatter, "decoded range is out of bounds at byte {offset}")
            }
            Self::SplitsSegment { offset } => {
                write!(formatter, "decoded range splits an escape at byte {offset}")
            }
        }
    }
}

impl std::error::Error for MapRangeError {}

/// Maps decoded HTML byte ranges back to raw input byte ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceMap {
    segments: Vec<MapSegment>,
    decoded_len: usize,
    source_len: usize,
}

impl SourceMap {
    /// Ordered, non-overlapping segments tiling the decoded content.
    pub fn segments(&self) -> &[MapSegment] {
        &self.segments
    }

    /// Total decoded HTML bytes covered by this map.
    pub const fn decoded_len(&self) -> usize {
        self.decoded_len
    }

    /// Total raw input bytes represented by the map's coordinate space.
    pub const fn source_len(&self) -> usize {
        self.source_len
    }

    /// Bytes charged for the stored segments.
    pub fn accounted_bytes(&self) -> usize {
        self.segments
            .len()
            .saturating_mul(MapSegment::ACCOUNTED_BYTES)
    }

    /// Map a decoded byte point (including the end of the map) to raw input.
    ///
    /// A point inside a literal segment maps one-to-one. Boundaries between
    /// segments map to the start of the following segment, and the end of the
    /// decoded content maps to the end of the last decoded segment. A point
    /// strictly inside an escape or normalized-CRLF segment returns
    /// [`MapRangeError::SplitsSegment`].
    pub fn source_point(&self, decoded_offset: usize) -> Result<usize, MapRangeError> {
        if decoded_offset > self.decoded_len {
            return Err(MapRangeError::OutOfBounds {
                offset: decoded_offset,
            });
        }
        let index = self
            .segments
            .partition_point(|segment| segment.decoded().end() <= decoded_offset);
        let Some(segment) = self.segments.get(index) else {
            return Ok(self
                .segments
                .last()
                .map_or(0, |segment| segment.source().end()));
        };
        let decoded = segment.decoded();
        if decoded_offset == decoded.start() {
            return Ok(segment.source().start());
        }
        match segment.kind {
            SegmentKind::Literal => {
                Ok(segment.source().start() + (decoded_offset - decoded.start()))
            }
            SegmentKind::Escape | SegmentKind::NormalizedCrlf => {
                Err(MapRangeError::SplitsSegment {
                    offset: decoded_offset,
                })
            }
        }
    }

    /// Map a decoded range to raw input, preserving empty diagnostic points.
    ///
    /// Non-empty ranges follow [`SourceMap::source_span`]; an empty range
    /// maps to a corresponding empty raw span using [`SourceMap::source_point`].
    pub fn source_span_or_point(&self, decoded: SourceSpan) -> Result<SourceSpan, MapRangeError> {
        if !decoded.is_empty() {
            return self.source_span(decoded);
        }
        let point = self.source_point(decoded.start())?;
        SourceSpan::new(point, point).ok_or(MapRangeError::OutOfBounds {
            offset: decoded.start(),
        })
    }

    /// Map a non-empty decoded byte range to its exact raw input range.
    ///
    /// A range may cover several segments. Literal segments may be split at
    /// any byte, while escape and normalized-CRLF segments must be covered as
    /// a whole; partial coverage returns [`MapRangeError::SplitsSegment`].
    pub fn source_span(&self, decoded: SourceSpan) -> Result<SourceSpan, MapRangeError> {
        if decoded.is_empty() {
            return Err(MapRangeError::EmptyRange);
        }
        if decoded.end > self.decoded_len {
            return Err(MapRangeError::OutOfBounds {
                offset: decoded.end,
            });
        }
        let mut mapped_start = None;
        let mut mapped_end = 0;
        let mut index = self
            .segments
            .partition_point(|segment| segment.decoded().end() <= decoded.start);
        while index < self.segments.len() {
            let segment = &self.segments[index];
            let segment_decoded = segment.decoded();
            if segment_decoded.start() >= decoded.end {
                break;
            }
            let segment_source = segment.source();
            let overlap_start = decoded.start.max(segment_decoded.start());
            let overlap_end = decoded.end.min(segment_decoded.end());
            let (piece_start, piece_end) = match segment.kind {
                SegmentKind::Literal => {
                    let offset_start = overlap_start - segment_decoded.start();
                    let offset_end = overlap_end - segment_decoded.start();
                    (
                        segment_source.start() + offset_start,
                        segment_source.start() + offset_end,
                    )
                }
                SegmentKind::Escape | SegmentKind::NormalizedCrlf => {
                    if overlap_start == segment_decoded.start()
                        && overlap_end == segment_decoded.end()
                    {
                        (segment_source.start(), segment_source.end())
                    } else {
                        let offset = if overlap_start > segment_decoded.start() {
                            overlap_start
                        } else {
                            overlap_end
                        };
                        return Err(MapRangeError::SplitsSegment { offset });
                    }
                }
            };
            if mapped_start.is_some() {
                debug_assert_eq!(mapped_end, piece_start);
            } else {
                mapped_start = Some(piece_start);
            }
            mapped_end = piece_end;
            index += 1;
        }
        match mapped_start {
            Some(start) => SourceSpan::new(start, mapped_end).ok_or(MapRangeError::OutOfBounds {
                offset: decoded.start,
            }),
            None => Err(MapRangeError::OutOfBounds {
                offset: decoded.start,
            }),
        }
    }
}

pub(crate) struct MapBuilder {
    segments: Vec<MapSegment>,
    max_segments: usize,
    decoded_len: usize,
}

impl MapBuilder {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            segments: Vec::new(),
            max_segments: max_bytes / MapSegment::ACCOUNTED_BYTES,
            decoded_len: 0,
        }
    }

    fn narrow(decoded_len: usize, source_len: usize) -> Result<(u32, u32), ()> {
        Ok((
            u32::try_from(decoded_len).map_err(|_| ())?,
            u32::try_from(source_len).map_err(|_| ())?,
        ))
    }

    fn reserve_segment(&mut self) -> Result<(), ()> {
        if self.segments.len() >= self.max_segments {
            return Err(());
        }
        if self.segments.len() == self.segments.capacity() {
            let len = self.segments.len();
            let target = len
                .saturating_mul(2)
                .max(8)
                .max(len + 1)
                .min(self.max_segments);
            self.segments
                .try_reserve_exact(target - len)
                .map_err(|_| ())?;
        }
        Ok(())
    }

    pub(crate) fn push_segment(
        &mut self,
        source_start: usize,
        source_len: usize,
        decoded_len: usize,
        kind: SegmentKind,
    ) -> Result<(), ()> {
        if decoded_len == 0 || source_len == 0 {
            return Err(());
        }
        let (decoded_len_u32, source_len_u32) = Self::narrow(decoded_len, source_len)?;
        let next_decoded = self.decoded_len.checked_add(decoded_len).ok_or(())?;
        self.reserve_segment()?;
        self.segments.push(MapSegment {
            decoded_start: self.decoded_len,
            source_start,
            decoded_len: decoded_len_u32,
            source_len: source_len_u32,
            kind,
        });
        self.decoded_len = next_decoded;
        Ok(())
    }

    pub(crate) fn extend_literal(&mut self, source_start: usize, len: usize) -> Result<(), ()> {
        if len == 0 {
            return Ok(());
        }
        if let Some(last) = self.segments.last_mut() {
            let contiguous = last.kind == SegmentKind::Literal
                && last.decoded_start.checked_add(last.decoded_len as usize)
                    == Some(self.decoded_len)
                && last.source_start.checked_add(last.source_len as usize) == Some(source_start);
            if contiguous {
                let decoded_len = (last.decoded_len as usize).checked_add(len).ok_or(())?;
                let source_len = (last.source_len as usize).checked_add(len).ok_or(())?;
                let (decoded_len_u32, source_len_u32) = Self::narrow(decoded_len, source_len)?;
                last.decoded_len = decoded_len_u32;
                last.source_len = source_len_u32;
                self.decoded_len = self.decoded_len.checked_add(len).ok_or(())?;
                return Ok(());
            }
        }
        self.push_segment(source_start, len, len, SegmentKind::Literal)
    }

    pub(crate) fn finish(self, source_len: usize) -> SourceMap {
        SourceMap {
            segments: self.segments,
            decoded_len: self.decoded_len,
            source_len,
        }
    }
}
