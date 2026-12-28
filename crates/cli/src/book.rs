use crate::{
    args::{BookJob, EPUB_FILE, EditionSettings, MAX_PAGES},
    edition::{self, Prepared},
    output::{self, PublishError, Published},
};
use std::{
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

pub const INDEX_FILE: &str = "index.html";
pub const MANIFEST_FILE: &str = "manifest.tsv";
pub const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, PartialEq)]
pub struct PageRecord {
    pub page: usize,
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub bytes: u64,
}

#[derive(Debug, PartialEq)]
pub struct EpubRecord {
    pub file: String,
    pub bytes: u64,
}

#[derive(Debug, PartialEq)]
pub struct Manifest {
    pub index_bytes: u64,
    pub epub: Option<EpubRecord>,
    pub pages: Vec<PageRecord>,
}

fn page_file_name(page: usize) -> String {
    format!("page-{page:04}.png")
}

pub fn manifest_reservation(
    pages: usize,
    scale: f32,
    max_output_bytes: u64,
    include_epub: bool,
) -> Option<u64> {
    if pages == 0
        || pages > MAX_PAGES
        || !scale.is_finite()
        || scale <= 0.0
        || max_output_bytes == 0
    {
        return None;
    }
    let digits = max_output_bytes.to_string().len();
    let widest = "9".repeat(digits);
    let header = format!(
        "format_version\t{MANIFEST_VERSION}\npage_count\t{pages}\nindex_file\t{INDEX_FILE}\nindex_bytes\t{widest}\npage\tfile\twidth_px\theight_px\tscale\tbytes\n"
    )
    .len();
    let scale_len = scale.to_string().len();
    let page_digits = pages.to_string().len();
    let row = page_digits + 1 + 13 + 1 + 10 + 1 + 10 + 1 + scale_len + 1 + digits + 1;
    let pages = u64::try_from(pages).ok()?;
    let rows = u64::try_from(row).ok()?.checked_mul(pages)?;
    let epub = if include_epub {
        u64::try_from(format!("epub_file\t{EPUB_FILE}\nepub_bytes\t{widest}\n").len()).ok()?
    } else {
        0
    };
    u64::try_from(header)
        .ok()?
        .checked_add(rows)?
        .checked_add(epub)
}

pub fn render_manifest(
    records: &[PageRecord],
    index_bytes: u64,
    epub_bytes: Option<u64>,
) -> Result<String, String> {
    if records.is_empty() || records.len() > MAX_PAGES {
        return Err("manifest page count is outside 1..=9999".into());
    }
    if epub_bytes == Some(0) {
        return Err("manifest EPUB size must be positive".into());
    }
    let mut out = String::new();
    writeln!(out, "format_version\t{MANIFEST_VERSION}").unwrap();
    writeln!(out, "page_count\t{}", records.len()).unwrap();
    writeln!(out, "index_file\t{INDEX_FILE}").unwrap();
    writeln!(out, "index_bytes\t{index_bytes}").unwrap();
    if let Some(bytes) = epub_bytes {
        writeln!(out, "epub_file\t{EPUB_FILE}").unwrap();
        writeln!(out, "epub_bytes\t{bytes}").unwrap();
    }
    writeln!(out, "page\tfile\twidth_px\theight_px\tscale\tbytes").unwrap();
    for (position, record) in records.iter().enumerate() {
        let expected = position + 1;
        if record.page != expected
            || record.file != page_file_name(expected)
            || record.width == 0
            || record.height == 0
            || record.bytes == 0
            || !record.scale.is_finite()
            || record.scale <= 0.0
        {
            return Err("manifest page record is invalid".into());
        }
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}",
            record.page, record.file, record.width, record.height, record.scale, record.bytes
        )
        .unwrap();
    }
    let parsed = parse_manifest(out.as_bytes())?;
    if parsed.index_bytes != index_bytes || parsed.pages.len() != records.len() {
        return Err("manifest verification failed".into());
    }
    let expected_epub = epub_bytes.map(|bytes| EpubRecord {
        file: EPUB_FILE.to_string(),
        bytes,
    });
    if parsed.epub != expected_epub {
        return Err("manifest verification failed".into());
    }
    for (parsed, record) in parsed.pages.iter().zip(records) {
        if parsed.page != record.page
            || parsed.file != record.file
            || parsed.width != record.width
            || parsed.height != record.height
            || parsed.bytes != record.bytes
            || parsed.scale.to_bits() != record.scale.to_bits()
        {
            return Err("manifest verification failed".into());
        }
    }
    Ok(out)
}

fn keyed<'a>(line: Option<&'a str>, key: &str) -> Result<&'a str, String> {
    let line = line.ok_or_else(|| format!("manifest is missing {key}"))?;
    let (name, value) = line
        .split_once('\t')
        .ok_or_else(|| format!("manifest {key} line is invalid"))?;
    if name != key || value.is_empty() || value.contains('\t') {
        return Err(format!("manifest {key} line is invalid"));
    }
    Ok(value)
}

pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|error| format!("manifest is not UTF-8: {error}"))?;
    let body = text
        .strip_suffix('\n')
        .ok_or("manifest must end with a newline")?;
    if body.contains('\r') {
        return Err("manifest must use LF line endings".into());
    }
    let mut lines = body.split('\n');
    let first = lines.next().ok_or("manifest is empty")?;
    if first != format!("format_version\t{MANIFEST_VERSION}") {
        return Err("unsupported or malformed manifest format version".into());
    }
    let page_count: usize = keyed(lines.next(), "page_count")?
        .parse()
        .map_err(|_| "manifest page_count is invalid")?;
    if !(1..=MAX_PAGES).contains(&page_count) {
        return Err("manifest page_count is outside 1..=9999".into());
    }
    if keyed(lines.next(), "index_file")? != INDEX_FILE {
        return Err("manifest index_file must be index.html".into());
    }
    let index_bytes: u64 = keyed(lines.next(), "index_bytes")?
        .parse()
        .map_err(|_| "manifest index_bytes is invalid")?;
    if index_bytes == 0 {
        return Err("manifest index_bytes must be positive".into());
    }
    let mut next = lines.next();
    let epub = if let Some(line) = next.and_then(|line| line.strip_prefix("epub_file\t")) {
        if line != EPUB_FILE {
            return Err(format!("manifest epub_file must be {EPUB_FILE}"));
        }
        let bytes = keyed(lines.next(), "epub_bytes")?
            .parse()
            .map_err(|_| "manifest epub_bytes is invalid")?;
        if bytes == 0 {
            return Err("manifest epub_bytes must be positive".into());
        }
        next = lines.next();
        Some(EpubRecord {
            file: EPUB_FILE.to_string(),
            bytes,
        })
    } else {
        None
    };
    if next != Some("page\tfile\twidth_px\theight_px\tscale\tbytes") {
        return Err("manifest column header is invalid".into());
    }
    let mut pages = Vec::with_capacity(page_count);
    let mut total = match &epub {
        Some(epub) => index_bytes
            .checked_add(epub.bytes)
            .ok_or("manifest cumulative bytes overflow")?,
        None => index_bytes,
    };
    for expected in 1..=page_count {
        let line = lines
            .next()
            .ok_or_else(|| format!("manifest is missing page {expected}"))?;
        let columns: Vec<_> = line.split('\t').collect();
        if columns.len() != 6 {
            return Err(format!("manifest page {expected} must have 6 columns"));
        }
        let page: usize = columns[0]
            .parse()
            .map_err(|_| format!("manifest page {expected} number is invalid"))?;
        if page != expected || columns[1] != page_file_name(expected) {
            return Err(format!("manifest page {expected} order or file is invalid"));
        }
        let width: u32 = columns[2]
            .parse()
            .map_err(|_| format!("manifest page {expected} width is invalid"))?;
        let height: u32 = columns[3]
            .parse()
            .map_err(|_| format!("manifest page {expected} height is invalid"))?;
        let scale: f32 = columns[4]
            .parse()
            .map_err(|_| format!("manifest page {expected} scale is invalid"))?;
        let bytes: u64 = columns[5]
            .parse()
            .map_err(|_| format!("manifest page {expected} bytes is invalid"))?;
        if width == 0 || height == 0 || !scale.is_finite() || scale <= 0.0 || bytes == 0 {
            return Err(format!("manifest page {expected} values are invalid"));
        }
        total = total
            .checked_add(bytes)
            .ok_or("manifest cumulative bytes overflow")?;
        pages.push(PageRecord {
            page,
            file: columns[1].to_string(),
            width,
            height,
            scale,
            bytes,
        });
    }
    if lines.next().is_some() {
        return Err("manifest has trailing lines".into());
    }
    Ok(Manifest {
        index_bytes,
        epub,
        pages,
    })
}

struct BookDirectory {
    dir: PathBuf,
    owned: Vec<Published>,
}

impl BookDirectory {
    fn create(dir: &Path) -> Result<Self, (u8, String)> {
        match fs::create_dir(dir) {
            Ok(()) => Ok(Self {
                dir: dir.to_path_buf(),
                owned: Vec::new(),
            }),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err((
                5,
                format!("book directory {} already exists", dir.display()),
            )),
            Err(error) => Err((5, format!("book directory {}: {error}", dir.display()))),
        }
    }

    fn record(&mut self, published: Published) {
        self.owned.push(published);
    }

    fn rollback(mut self, code: u8, error: String) -> (u8, String) {
        let mut notes = Vec::new();
        for published in self.owned.drain(..).rev() {
            match published.remove_owned() {
                Ok(true) => {}
                Ok(false) => notes.push(format!(
                    "left {} (file identity changed)",
                    published.path().display()
                )),
                Err(error) => notes.push(format!(
                    "cannot remove {}: {error}",
                    published.path().display()
                )),
            }
        }
        match fs::remove_dir(&self.dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                let mut remaining: Vec<String> = fs::read_dir(&self.dir)
                    .map(|entries| {
                        entries
                            .filter_map(|entry| entry.ok())
                            .map(|entry| entry.path().display().to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                remaining.sort();
                if remaining.is_empty() {
                    notes.push(format!(
                        "book directory {} left in place: {error}",
                        self.dir.display()
                    ));
                } else {
                    notes.push(format!(
                        "book directory {} left in place: {error}; remaining entries: {}",
                        self.dir.display(),
                        remaining.join(", ")
                    ));
                }
            }
        }
        if notes.is_empty() {
            (code, error)
        } else {
            (code, format!("{error}; cleanup: {}", notes.join("; ")))
        }
    }
}

fn check_new_directory(dir: &Path) -> Result<(), (u8, String)> {
    match fs::symlink_metadata(dir) {
        Ok(_) => Err((
            5,
            format!("book directory {} already exists", dir.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err((5, format!("book directory {}: {error}", dir.display()))),
    }
}

fn publish_error(path: &Path, error: PublishError) -> (u8, String) {
    match error {
        PublishError::Budget { max } => (
            4,
            format!("output bytes exceed --max-output-bytes limit of {max} bytes"),
        ),
        PublishError::Io(error) => (5, format!("output {}: {error}", path.display())),
    }
}

fn export_page(
    document: &inkfacet_import_typst::Document,
    settings: &EditionSettings,
    page: usize,
    used: u64,
    cap: u64,
    max_output_bytes: u64,
    book: &mut BookDirectory,
) -> Result<(PageRecord, u64), (u8, String)> {
    let imported = document
        .import(page, settings.import)
        .map_err(|error| (3, error.to_string()))?;
    let inkfacet_import_typst::Imported { scene, .. } = imported;
    let raster = edition::draw_scene(&settings.request, settings.limits, scene)
        .map_err(|error| (4, format!("render page {page}: {error}")))?;
    let (width, height) = raster.size();
    let file = page_file_name(page);
    let path = book.dir.join(&file);
    let published = match output::publish_png(&path, &raster, used, cap, max_output_bytes) {
        Ok(published) => published,
        Err(error) => {
            let (code, message) = publish_error(&path, error);
            return Err((code, format!("page {page}: {message}")));
        }
    };
    drop(raster);
    let bytes = published.bytes();
    book.record(published);
    let next_used = used
        .checked_add(bytes)
        .ok_or_else(|| (4, format!("page {page}: output bytes overflow")))?;
    if next_used > cap {
        return Err((
            4,
            format!(
                "page {page}: output bytes exceed --max-output-bytes limit of {max_output_bytes} bytes"
            ),
        ));
    }
    Ok((
        PageRecord {
            page,
            file,
            width,
            height,
            scale: settings.request.scale,
            bytes,
        },
        next_used,
    ))
}

pub fn run(job: &BookJob) -> Result<(), (u8, String)> {
    check_new_directory(&job.book_dir)?;
    let Prepared {
        html,
        document,
        epub,
    } = edition::prepare(&job.settings, job.epub.as_ref()).map_err(|error| (3, error))?;
    let epub = match (job.epub.is_some(), epub) {
        (true, Some(bytes)) => Some(bytes),
        (false, None) => None,
        _ => return Err((3, "internal EPUB output state mismatch".into())),
    };
    let pages = document.pages();
    if pages == 0 {
        return Err((3, "document has no physical pages".into()));
    }
    if pages > job.max_pages {
        return Err((
            3,
            format!(
                "document has {pages} pages, --max-pages limit is {}",
                job.max_pages
            ),
        ));
    }
    let epub_bytes = match &epub {
        Some(bytes) => {
            let length = u64::try_from(bytes.len())
                .map_err(|_| (4, format!("{EPUB_FILE} byte length overflow")))?;
            if length == 0 {
                return Err((4, format!("{EPUB_FILE} is empty")));
            }
            Some(length)
        }
        None => None,
    };
    let scale = job.settings.request.scale;
    let reservation =
        manifest_reservation(pages, scale, job.max_output_bytes, epub_bytes.is_some()).ok_or_else(
            || {
                (
                    4,
                    "output budget or manifest reservation overflow".to_string(),
                )
            },
        )?;
    let index_bytes = u64::try_from(html.len())
        .map_err(|_| (4, "index.html byte length overflow".to_string()))?;
    let cap = job.max_output_bytes.checked_sub(reservation).ok_or_else(|| {
        (
            4,
            format!(
                "--max-output-bytes limit of {} bytes is smaller than the {reservation}-byte manifest reservation",
                job.max_output_bytes
            ),
        )
    })?;
    if index_bytes > cap {
        return Err((
            4,
            format!(
                "--max-output-bytes limit of {} bytes: index.html needs {index_bytes} bytes and manifest reserves {reservation} bytes",
                job.max_output_bytes
            ),
        ));
    }
    let page_cap = match epub_bytes {
        Some(epub_length) => {
            let needed = index_bytes.checked_add(epub_length).ok_or_else(|| {
                (
                    4,
                    format!(
                        "--max-output-bytes limit of {} bytes: index.html and {EPUB_FILE} byte requirement overflow",
                        job.max_output_bytes
                    ),
                )
            })?;
            if needed > cap {
                return Err((
                    4,
                    format!(
                        "--max-output-bytes limit of {} bytes: index.html and {EPUB_FILE} need {needed} bytes and manifest reserves {reservation} bytes",
                        job.max_output_bytes
                    ),
                ));
            }
            cap - epub_length
        }
        None => cap,
    };

    let mut book = BookDirectory::create(&job.book_dir)?;
    let index_path = job.book_dir.join(INDEX_FILE);
    let index = match output::publish_bytes(&index_path, html.as_bytes(), 0, page_cap) {
        Ok(published) => published,
        Err(error) => {
            let (code, message) = publish_error(&index_path, error);
            return Err(book.rollback(code, message));
        }
    };
    let mut used = index.bytes();
    book.record(index);
    drop(html);

    let mut records = Vec::with_capacity(pages);
    for page in 1..=pages {
        match export_page(
            &document,
            &job.settings,
            page,
            used,
            page_cap,
            job.max_output_bytes,
            &mut book,
        ) {
            Ok((record, next_used)) => {
                used = next_used;
                records.push(record);
            }
            Err((code, message)) => return Err(book.rollback(code, message)),
        }
    }
    drop(document);

    let mut epub_record = None;
    if let Some(bytes) = epub {
        let epub_path = job.book_dir.join(EPUB_FILE);
        let expected = epub_bytes.expect("EPUB length is computed when bytes exist");
        let published = match output::publish_bytes(&epub_path, &bytes, used, cap) {
            Ok(published) => published,
            Err(error) => {
                let (code, message) = publish_error(&epub_path, error);
                return Err(book.rollback(code, format!("{EPUB_FILE}: {message}")));
            }
        };
        let actual = published.bytes();
        if actual != expected {
            let cleanup = published.remove_owned();
            let suffix = match cleanup {
                Ok(true) => String::new(),
                Ok(false) => format!("; left {} (file identity changed)", epub_path.display()),
                Err(error) => format!("; cleanup {}: {error}", epub_path.display()),
            };
            return Err(book.rollback(
                5,
                format!("{EPUB_FILE}: written {actual} bytes, expected {expected}{suffix}"),
            ));
        }
        book.record(published);
        used = match used.checked_add(actual) {
            Some(next) if next <= cap => next,
            _ => {
                return Err(book.rollback(
                    4,
                    format!(
                        "--max-output-bytes limit of {} bytes exceeded by {EPUB_FILE}",
                        job.max_output_bytes
                    ),
                ));
            }
        };
        epub_record = Some(actual);
        drop(bytes);
    }

    let manifest = match render_manifest(&records, index_bytes, epub_record) {
        Ok(manifest) => manifest,
        Err(error) => return Err(book.rollback(5, format!("manifest: {error}"))),
    };
    let manifest_bytes = match u64::try_from(manifest.len()) {
        Ok(bytes) => bytes,
        Err(_) => return Err(book.rollback(4, "manifest byte length overflow".into())),
    };
    if manifest_bytes > reservation {
        return Err(book.rollback(
            4,
            format!("manifest needs {manifest_bytes} bytes, reservation is {reservation} bytes"),
        ));
    }
    let total = match used.checked_add(manifest_bytes) {
        Some(total) if total <= job.max_output_bytes => total,
        _ => {
            return Err(book.rollback(
                4,
                format!(
                    "--max-output-bytes limit of {} bytes exceeded by the final manifest",
                    job.max_output_bytes
                ),
            ));
        }
    };
    let manifest_path = job.book_dir.join(MANIFEST_FILE);
    let published = match output::publish_bytes(
        &manifest_path,
        manifest.as_bytes(),
        used,
        job.max_output_bytes,
    ) {
        Ok(published) => published,
        Err(error) => {
            let (code, message) = publish_error(&manifest_path, error);
            return Err(book.rollback(code, message));
        }
    };
    debug_assert_eq!(published.bytes(), manifest_bytes);
    println!("{} ({pages} pages, {total} bytes)", job.book_dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::DEFAULT_MAX_OUTPUT_BYTES;

    fn record(page: usize, width: u32, height: u32, scale: f32, bytes: u64) -> PageRecord {
        PageRecord {
            page,
            file: page_file_name(page),
            width,
            height,
            scale,
            bytes,
        }
    }

    #[test]
    fn manifest_round_trips_and_rejects_invalid_forms() {
        let records = vec![
            record(1, 525, 744, 1.25, 1130),
            record(2, 525, 744, 1.25, 2200),
        ];
        let text = render_manifest(&records, 1234, None).unwrap();
        assert!(text.starts_with("format_version\t1\n"));
        let parsed = parse_manifest(text.as_bytes()).unwrap();
        assert_eq!(parsed.index_bytes, 1234);
        assert_eq!(parsed.pages.len(), 2);
        assert_eq!(parsed.pages[1].file, "page-0002.png");
        assert_eq!(parsed.pages[1].scale.to_bits(), 1.25f32.to_bits());
        assert_eq!(parsed.epub, None);
        let with_epub = render_manifest(&records, 1234, Some(5678)).unwrap();
        let parsed_epub = parse_manifest(with_epub.as_bytes()).unwrap();
        assert_eq!(
            parsed_epub.epub,
            Some(EpubRecord {
                file: EPUB_FILE.to_string(),
                bytes: 5678
            })
        );
        assert!(with_epub.contains("epub_file\tpublication.epub\nepub_bytes\t5678\n"));
        assert!(render_manifest(&records, 1234, Some(0)).is_err());
        let invalid: Vec<Vec<u8>> = vec![
            Vec::new(),
            text.replace("format_version\t1", "format_version\t2")
                .into_bytes(),
            text.replace("page_count\t2", "page_count\t3").into_bytes(),
            text.replace("page-0002.png", "page-0003.png").into_bytes(),
            text.replace("index.html", "other.html").into_bytes(),
            text.replace("525\t744\t1.25", "0\t744\t1.25").into_bytes(),
            text.replace("1.25", "NaN").into_bytes(),
            text.trim_end_matches('\n').as_bytes().to_vec(),
            format!("{text}3\tpage-0003.png\t525\t744\t1.25\t1\n").into_bytes(),
            text.replace('\n', "\r\n").into_bytes(),
            with_epub
                .replace("epub_file\tpublication.epub", "epub_file\tother.epub")
                .into_bytes(),
            with_epub
                .replace("epub_bytes\t5678", "epub_bytes\t0")
                .into_bytes(),
            with_epub.replace("epub_bytes\t5678\n", "").into_bytes(),
            with_epub
                .replace(
                    "page\tfile",
                    "epub_file\tpublication.epub\nepub_bytes\t5678\npage\tfile",
                )
                .into_bytes(),
            with_epub
                .replace("epub_file\tpublication.epub\n", "")
                .into_bytes(),
        ];
        for bad in invalid {
            assert!(
                parse_manifest(&bad).is_err(),
                "accepted {:?}",
                String::from_utf8_lossy(&bad)
            );
        }
    }

    #[test]
    fn page_names_are_fixed_width_and_ordered() {
        assert_eq!(page_file_name(1), "page-0001.png");
        assert_eq!(page_file_name(MAX_PAGES), "page-9999.png");
        let mut names: Vec<String> = [1, 2, 10, 100, 9999]
            .iter()
            .map(|page| page_file_name(*page))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "page-0001.png",
                "page-0002.png",
                "page-0010.png",
                "page-0100.png",
                "page-9999.png"
            ]
        );
        let mut bad = record(1, 10, 10, 1.0, 10);
        bad.page = 0;
        assert!(render_manifest(&[bad], 10, None).is_err());
    }

    #[test]
    fn manifest_reservation_covers_rendered_rows() {
        for pages in [1usize, 5, 256, MAX_PAGES] {
            let records: Vec<PageRecord> = (1..=pages)
                .map(|page| record(page, u32::MAX, u32::MAX, 1.25, DEFAULT_MAX_OUTPUT_BYTES - 1))
                .collect();
            let manifest = render_manifest(&records, DEFAULT_MAX_OUTPUT_BYTES, None).unwrap();
            let reservation =
                manifest_reservation(pages, 1.25, DEFAULT_MAX_OUTPUT_BYTES, false).unwrap();
            assert!(
                manifest.len() as u64 <= reservation,
                "{pages}: {} > {reservation}",
                manifest.len()
            );
            let manifest = render_manifest(
                &records,
                DEFAULT_MAX_OUTPUT_BYTES,
                Some(DEFAULT_MAX_OUTPUT_BYTES - 1),
            )
            .unwrap();
            let reservation =
                manifest_reservation(pages, 1.25, DEFAULT_MAX_OUTPUT_BYTES, true).unwrap();
            assert!(
                manifest.len() as u64 <= reservation,
                "EPUB {pages}: {} > {reservation}",
                manifest.len()
            );
            assert!(
                reservation
                    > manifest_reservation(pages, 1.25, DEFAULT_MAX_OUTPUT_BYTES, false).unwrap(),
                "EPUB manifest reservation must include its extra lines"
            );
        }
        assert!(manifest_reservation(0, 1.0, 100, false).is_none());
        assert!(manifest_reservation(MAX_PAGES + 1, 1.0, 100, false).is_none());
        assert!(manifest_reservation(1, 0.0, 100, false).is_none());
        assert!(manifest_reservation(1, f32::NAN, 100, false).is_none());
        assert!(manifest_reservation(1, 1.0, 0, false).is_none());
    }

    #[test]
    fn rollback_removes_owned_files_and_preserves_foreign_entries() {
        let root =
            std::env::temp_dir().join(format!("inkfacet-book-rollback-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        let dir = root.join("book");
        let mut book = BookDirectory::create(&dir).unwrap();
        let index = output::publish_bytes(&dir.join(INDEX_FILE), b"index", 0, 1000).unwrap();
        book.record(index);
        let page = output::publish_bytes(&dir.join(page_file_name(1)), b"page", 5, 1000).unwrap();
        book.record(page);
        let foreign = dir.join("keep.txt");
        fs::write(&foreign, b"keep").unwrap();
        let (code, message) = book.rollback(4, "interrupted".into());
        assert_eq!(code, 4);
        assert!(
            message.contains("interrupted") && message.contains("cleanup"),
            "{message}"
        );
        assert!(message.contains("keep.txt"), "{message}");
        assert!(!dir.join(INDEX_FILE).exists());
        assert!(!dir.join(page_file_name(1)).exists());
        assert_eq!(fs::read(&foreign).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        let clean = root.join("clean");
        let mut book = BookDirectory::create(&clean).unwrap();
        let index = output::publish_bytes(&clean.join(INDEX_FILE), b"index", 0, 1000).unwrap();
        book.record(index);
        let (code, message) = book.rollback(3, "failed".into());
        assert_eq!((code, message.as_str()), (3, "failed"));
        assert!(!clean.exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
