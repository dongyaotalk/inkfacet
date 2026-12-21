//! Controlled project compilation for trusted local Typst documents.
mod geometry;
mod image;
mod import;
pub use import::{Counts, ImportLimits, Imported, Problem};
use typst_layout::{Page, PagedDocument};

pub struct Document {
    inner: PagedDocument,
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
    Ok(Document { inner, warnings })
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
