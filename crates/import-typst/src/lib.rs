//! Controlled project compilation for trusted local Typst documents.
mod geometry;
mod image;
pub use image::jpeg_dimensions;
mod import;
pub mod text_index;
pub mod text_query;
pub use import::{Counts, ImportLimits, Imported, Problem};
pub use text_index::{PageText, TextIndexError, TextLimits};
use typst::introspection::Introspector;
use typst_layout::{Page, PagedDocument};

/// A labelled element's physical page and top-left page-space position.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelPosition {
    pub label: String,
    pub page: usize,
    pub point: (f32, f32),
}

pub struct Document {
    inner: PagedDocument,
    revision: Option<(u64, u64)>,
    // Only indexed documents allocate a shared layout identity.
    layout: std::sync::OnceLock<std::sync::Arc<()>>,
    pub warnings: Vec<String>,
}

impl Document {
    pub fn pages(&self) -> usize {
        self.inner.pages().len()
    }
    pub fn page(&self, physical: usize) -> Result<&Page, Error> {
        physical
            .checked_sub(1)
            .and_then(|i| self.inner.pages().get(i))
            .ok_or(Error::Page {
                physical,
                count: self.pages(),
            })
    }
    /// One-based physical page extent in points. No scene or text traversal.
    pub fn page_size_pt(&self, physical: usize) -> Result<(f32, f32), Error> {
        Ok(geometry::size(self.page(physical)?.frame.size()))
    }
    /// Physical page and top-left point for every labelled element, in document order.
    pub fn label_positions(&self) -> Vec<LabelPosition> {
        let introspector = self.inner.introspector();
        introspector
            .query_labelled()
            .into_iter()
            .filter_map(|content| {
                let label = content.label()?;
                let location = content.location()?;
                let position = introspector.position(location)?;
                Some(LabelPosition {
                    label: label.resolve().as_str().to_string(),
                    page: position.page.get(),
                    point: (
                        position.point.x.to_pt() as f32,
                        position.point.y.to_pt() as f32,
                    ),
                })
            })
            .collect()
    }
    /// Physical page and top-left point for one label, ignoring logical page counters.
    pub fn label_position(&self, label: &str) -> Option<(usize, (f32, f32))> {
        self.label_positions()
            .into_iter()
            .find(|position| position.label == label)
            .map(|position| (position.page, position.point))
    }
}

#[derive(Debug)]
pub enum Error {
    Import {
        page: usize,
        path: String,
        problem: Problem,
    },
    Input(String),
    Font(String),
    Compile {
        errors: Vec<String>,
        warnings: Vec<String>,
    },
    Page {
        physical: usize,
        count: usize,
    },
}

mod world;
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Options {
    /// Cumulative bytes of project files and additional font files.
    pub max_input_bytes: u64,
    pub font_dir: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_input_bytes: 64 << 20,
            font_dir: None,
        }
    }
}

pub fn compile(input: &Path, options: &Options) -> Result<Document, Error> {
    let world = world::Project::open(input, options)?;
    let result = typst::compile::<PagedDocument>(&world);
    let warnings: Vec<_> = result.warnings.iter().map(|w| world.describe(w)).collect();
    let inner = match result.output {
        Ok(doc) => doc,
        Err(errors) => {
            return Err(Error::Compile {
                errors: errors.iter().map(|e| world.describe(e)).collect(),
                warnings,
            });
        }
    };
    // Unknown family requests must not silently substitute another face.
    if result
        .warnings
        .iter()
        .any(|d| d.message.starts_with("unknown font family"))
    {
        return Err(Error::Font(warnings.join("\n")));
    }
    Ok(Document {
        inner,
        layout: Default::default(),
        revision: None,
        warnings,
    })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Import {
                page,
                path,
                problem,
            } => {
                write!(f, "import page {page} at {path}: ")?;
                match problem {
                    Problem::Unsupported(kind) => write!(f, "unsupported {kind}"),
                    Problem::Invalid(what) => write!(f, "{what}"),
                    Problem::Limit {
                        kind,
                        requested,
                        limit,
                    } => write!(f, "{kind} needs {requested}, limit is {limit}"),
                }
            }
            Self::Input(message) => write!(f, "input: {message}"),
            Self::Font(message) => write!(f, "font: {message}"),
            Self::Page { physical, count } => {
                write!(f, "physical page {physical} outside 1..={count}")
            }
            Self::Compile { errors, warnings } => {
                for w in warnings {
                    writeln!(f, "warning: {w}")?
                }
                write!(f, "compile: {}", errors.join("\n"))
            }
        }
    }
}

impl std::error::Error for Error {}
