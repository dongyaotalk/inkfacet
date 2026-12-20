//! A closed, in-memory world for exactly one source and one generated image.
use sha2::{Digest, Sha256};
use typst::{
    Library, LibraryExt, World,
    diag::{FileError, FileResult},
    foundations::{Bytes, Datetime, Duration},
    syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot},
    text::{Font, FontBook},
    utils::LazyHash,
};
use typst_layout::Page;

pub const CHORD: &str = include_str!("../fixtures/chord.typ");

fn project(name: &str) -> FileId {
    RootedPath::new(VirtualRoot::Project, VirtualPath::new(name).unwrap()).intern()
}

struct Fixture {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    source: Source,
    mark: Bytes,
}

impl Fixture {
    fn new(source: &str) -> Self {
        let bundled: Vec<_> = typst_assets::fonts().collect();
        let fonts = [
            (
                include_bytes!("../../../examples/fonts/InkFacetSample.otf").as_slice(),
                "fdc80abd0cefbaa74f1dd411bad7d853a75e6a129d5f5a395a45b79e39997eeb",
            ),
            (
                bundled[0],
                "fcf06307a77367394fcb0ccb241e59eea70dba3d732be309647611224679c733",
            ),
            (
                bundled[8],
                "d66ac1cc91c55c24d3636ae2df1238076debdff51841f9893fc5419cc2df3df7",
            ),
        ]
        .into_iter()
        .map(|(data, digest)| {
            assert_eq!(format!("{:x}", Sha256::digest(data)), digest);
            Font::new(Bytes::new(data), 0).unwrap()
        })
        .collect::<Vec<_>>();
        let mut mark = tiny_skia::Pixmap::new(12, 12).unwrap();
        for (i, p) in mark.pixels_mut().iter_mut().enumerate() {
            if (i % 12).abs_diff(5) + (i / 12).abs_diff(5) < 6 {
                *p = tiny_skia::PremultipliedColorU8::from_rgba(192, 96, 0, 192).unwrap();
            }
        }
        Self {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(FontBook::from_fonts(&fonts)),
            fonts,
            source: Source::detached(source),
            mark: Bytes::new(mark.encode_png().unwrap()),
        }
    }
}

impl World for Fixture {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }
    fn main(&self) -> FileId {
        self.source.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        (id == self.main())
            .then(|| self.source.clone())
            .ok_or(FileError::AccessDenied)
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        (id == project("mark.png"))
            .then(|| self.mark.clone())
            .ok_or(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        Datetime::from_ymd(2026, 12, 20)
    }
}

pub fn compile(source: &str) -> Page {
    let world = Fixture::new(source);
    let result = typst::compile::<typst_layout::PagedDocument>(&world);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let doc = result.output.expect("fixture compilation failed");
    assert_eq!(doc.pages().len(), 1);
    doc.pages()[0].clone()
}

#[test]
fn closed_world() {
    let fixture = Fixture::new(CHORD);
    assert!(fixture.file(project("other.png")).is_err());
    assert!(fixture.source(project("other.typ")).is_err());
    assert!(fixture.font(3).is_none());
    assert_eq!(fixture.today(None), Datetime::from_ymd(2026, 12, 20));
    let mark = tiny_skia::Pixmap::decode_png(&fixture.mark).unwrap();
    assert_eq!(mark.pixel(0, 0).unwrap().alpha(), 0);
    assert_eq!(mark.pixel(5, 5).unwrap().alpha(), 192);
}
