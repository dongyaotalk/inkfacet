use crate::{Error, Options};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};
use typst::{
    Library, LibraryExt, World, WorldExt,
    diag::{FileError, FileResult, SourceDiagnostic},
    foundations::{Bytes, Datetime, Duration},
    syntax::{FileId, LinkedNode, RootedPath, Side, Source, VirtualPath, VirtualRoot, ast},
    text::{Font, FontBook},
    utils::LazyHash,
};

struct Inputs {
    remaining: u64,
    files: HashMap<FileId, FileResult<Bytes>>,
}

impl Inputs {
    fn load(&mut self, root: &Path, path: &Path) -> FileResult<Bytes> {
        let io = |e| FileError::from_io(e, path);
        let real = path.canonicalize().map_err(io)?;
        if !real.starts_with(root) {
            return Err(FileError::AccessDenied);
        }
        let meta = real.metadata().map_err(io)?;
        if !meta.is_file() {
            return Err(FileError::AccessDenied);
        }
        let over = |n| {
            FileError::Other(Some(
                format!("input needs {n} bytes, {} remaining", self.remaining).into(),
            ))
        };
        if meta.len() > self.remaining {
            return Err(over(meta.len()));
        }
        let mut bytes = Vec::new();
        fs::File::open(&real)
            .map_err(io)?
            .take(self.remaining.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(io)?;
        let n = bytes.len() as u64;
        if n > self.remaining {
            return Err(over(n));
        }
        self.remaining -= n;
        Ok(Bytes::new(bytes))
    }
}

pub(crate) struct Project {
    root: PathBuf,
    main: FileId,
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    inputs: Mutex<Inputs>,
}

impl Project {
    pub fn open(input: &Path, options: &Options) -> Result<Self, Error> {
        let io = |e| Error::Input(format!("{}: {e}", input.display()));
        let parent = input
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let root = parent.canonicalize().map_err(io)?;
        let name = input
            .file_name()
            .ok_or_else(|| Error::Input("missing file name".into()))?;
        let path = VirtualPath::virtualize(&root, &root.join(name))
            .map_err(|e| Error::Input(e.to_string()))?;
        let main = RootedPath::new(VirtualRoot::Project, path).intern();
        let mut inputs = Inputs {
            remaining: options.max_input_bytes,
            files: HashMap::new(),
        };
        let bytes = inputs
            .load(&root, &root.join(name))
            .map_err(|e| Error::Input(format!("{}: {e}", input.display())))?;
        inputs.files.insert(main, Ok(bytes));
        let mut fonts = vec![];
        if let Some(dir) = &options.font_dir {
            let io = |e| Error::Font(format!("{}: {e}", dir.display()));
            let root = dir.canonicalize().map_err(io)?;
            let mut paths = fs::read_dir(&root)
                .map_err(io)?
                .map(|p| p.map(|p| p.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(io)?;
            paths.sort();
            for path in paths {
                let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "otf" | "ttf" | "ttc" | "otc"
                ) {
                    continue;
                }
                let bytes = inputs
                    .load(&root, &path)
                    .map_err(|e| Error::Font(format!("{}: {e}", path.display())))?;
                let before = fonts.len();
                fonts.extend(Font::iter(bytes).take(257 - before));
                if fonts.len() == before || fonts.len() > 256 {
                    return Err(Error::Font(format!(
                        "{}: invalid font or more than 256 faces",
                        path.display()
                    )));
                }
            }
            if fonts.is_empty() {
                return Err(Error::Font(format!("{}: no fonts", dir.display())));
            }
        }
        // Same ordered static faces as the reviewed fixture, without system discovery.
        let bundled: Vec<_> = typst_assets::fonts().collect();
        for data in [
            include_bytes!("../../../examples/fonts/InkFacetSample.otf").as_slice(),
            bundled[0],
            bundled[8],
        ] {
            fonts.push(
                Font::new(Bytes::new(data), 0)
                    .ok_or_else(|| Error::Font("invalid embedded font".into()))?,
            );
        }
        Ok(Self {
            root,
            main,
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(FontBook::from_fonts(&fonts)),
            fonts,
            inputs: Mutex::new(inputs),
        })
    }

    pub fn describe(&self, d: &SourceDiagnostic) -> String {
        let mut out = String::new();
        if let Some(id) = d.span.id() {
            out.push_str(id.get().vpath().get_without_slash());
            if let Some(range) = self.range(d.span)
                && let Ok(source) = self.source(id)
                && let Some((line, col)) = source.lines().byte_to_line_column(range.start)
            {
                out.push_str(&format!(":{}:{}", line + 1, col + 1));
                // Typst's decode error can omit the name of the broken asset.
                // Report only an explicit literal, never arbitrary source text.
                if let Some(leaf) = LinkedNode::new(source.root()).leaf_at(range.start, Side::After)
                    && leaf
                        .get()
                        .cast::<ast::Ident>()
                        .is_some_and(|id| id.as_str() == "image")
                    && let Some(call) = leaf.parent().and_then(|p| p.get().cast::<ast::FuncCall>())
                    && let Some(ast::Arg::Pos(ast::Expr::Str(name))) = call.args().items().next()
                {
                    out.push_str(&format!(" (image {:?})", name.get()));
                }
            }
            out.push_str(": ");
        }
        out.push_str(&d.message);
        for hint in &d.hints {
            out.push_str(&format!("\n  hint: {}", hint.v));
        }
        out
    }
}

impl World for Project {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }
    fn main(&self) -> FileId {
        self.main
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        let bytes = self.file(id)?;
        let text = std::str::from_utf8(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))?;
        Ok(Source::new(id, text.to_owned()))
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id.get().root() != &VirtualRoot::Project {
            return Err(FileError::Other(Some("external packages disabled".into())));
        }
        let mut inputs = self.inputs.lock().map_err(|_| FileError::AccessDenied)?;
        if let Some(bytes) = inputs.files.get(&id) {
            return bytes.clone();
        }
        let path = id.get().vpath().realize(&self.root)?;
        let data = inputs.load(&self.root, &path);
        inputs.files.insert(id, data.clone());
        data
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        Datetime::from_ymd(2026, 12, 20)
    }
}
