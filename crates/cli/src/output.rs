use inkfacet_render_cpu::{Limits, Raster};
use inkfacet_scene::Region;
use same_file::Handle;
use std::{
    fmt,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const CHUNK: usize = 4096;

pub fn check_budget(r: Region, limits: Limits) -> Result<(), String> {
    let row = u64::from(r.width) * 4;
    let target = row
        .checked_mul(u64::from(r.height))
        .ok_or("target byte overflow")?;
    if target > limits.max_surface_bytes {
        return Err(format!(
            "target needs {target} bytes, surface limit is {}",
            limits.max_surface_bytes
        ));
    }
    // Target, one straight RGBA row, png 0.18.1's previous, current and
    // filtered rows and one IDAT chunk. Compressor internals are separate.
    let live = target
        .checked_add(row * 4 + CHUNK as u64)
        .ok_or("PNG byte overflow")?;
    if live > limits.max_work_bytes {
        return Err(format!(
            "PNG encoding needs {live} bytes, limit is {}",
            limits.max_work_bytes
        ));
    }
    Ok(())
}

// png's chunk writer can flush during Drop. Keep those errors visible
// even if a later write (for instance IEND) would have succeeded.
struct Checked<W>(W, Option<io::Error>);
impl<W: Write> Write for Checked<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.1.is_none() {
            self.1 = self.0.write_all(data).err()
        }
        self.flush_error()?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.1.is_none() {
            self.1 = self.0.flush().err()
        }
        self.flush_error()
    }
}
impl<W> Checked<W> {
    fn flush_error(&self) -> io::Result<()> {
        match &self.1 {
            Some(e) => Err(io::Error::new(e.kind(), e.to_string())),
            None => Ok(()),
        }
    }
}

fn png_error(error: png::EncodingError) -> io::Error {
    match error {
        png::EncodingError::IoError(error) => error,
        other => io::Error::other(other.to_string()),
    }
}

fn write_png<W: Write>(file: W, raster: &Raster) -> io::Result<()> {
    let mut sink = Checked(file, None);
    let (w, h) = raster.size();
    let mut encoder = png::Encoder::new(&mut sink, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(png_error)?;
    let mut stream = writer.stream_writer_with_size(CHUNK).map_err(png_error)?;
    let stride = w as usize * 4;
    let mut row = Vec::with_capacity(stride);
    for source in raster.pixels().chunks_exact(stride) {
        row.clear();
        for &[r, g, b, a] in source.as_chunks::<4>().0 {
            let color = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a)
                .ok_or_else(|| io::Error::other("invalid premultiplied pixel"))?
                .demultiply();
            row.extend_from_slice(&[color.red(), color.green(), color.blue(), a]);
        }
        stream.write_all(&row)?;
    }
    stream.finish().map_err(png_error)?;
    writer.finish().map_err(png_error)?;
    sink.flush_error()
}

fn encode(file: impl Write, raster: &Raster) -> io::Result<()> {
    write_png(file, raster)
}

struct Temp {
    path: PathBuf,
    original: Handle,
}

impl Temp {
    // Compare against the open file we created, even if the temporary name
    // was also replaced. A path can still change between check and unlink.
    fn verify(&self, path: &Path) -> io::Result<()> {
        if !fs::symlink_metadata(path)?.is_file() || Handle::from_path(path)? != self.original {
            return Err(io::Error::other(
                "file identity changed, leaving path in place",
            ));
        }
        Ok(())
    }

    fn link(&self, path: &Path) -> io::Result<()> {
        self.verify(&self.path)?;
        fs::hard_link(&self.path, path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if let Err(e) = self
            .verify(&self.path)
            .and_then(|()| fs::remove_file(&self.path))
            && e.kind() != io::ErrorKind::NotFound
        {
            eprintln!("warning: cannot remove {}: {e}", self.path.display());
        }
    }
}

fn reserve(path: &Path) -> io::Result<(PathBuf, File)> {
    for id in 0..128 {
        let name = path.with_file_name(format!(".inkfacet-{}-{id}.tmp", std::process::id()));
        match File::create_new(&name) {
            Ok(file) => return Ok((name, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("could not reserve a temporary file"))
}

fn write_temp(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<Temp> {
    let (path, file) = reserve(path)?;
    let original = Handle::from_file(file).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "cannot identify temporary file, left {}: {e}",
                path.display()
            ),
        )
    })?;
    let mut temp = Temp { path, original };
    write(temp.original.as_file_mut())?;
    temp.original.as_file().sync_all()?;
    Ok(temp)
}

fn publish(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let temp = write_temp(path, write)?;
    // Unlike rename, this never replaces a destination created mid-write.
    temp.link(path)
}

fn publish_staged_with(
    staged: &[StagedOutput],
    mut link: impl FnMut(&Temp, &Path) -> io::Result<()>,
    mut unlink: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let mut published: Vec<&StagedOutput> = Vec::with_capacity(staged.len());
    for item in staged {
        if let Err(error) = link(&item.temp, &item.path) {
            let mut notes = Vec::new();
            for prior in published.iter().rev() {
                match prior
                    .temp
                    .verify(&prior.path)
                    .and_then(|()| unlink(&prior.path))
                {
                    Ok(()) => {}
                    Err(rollback) => notes.push(format!(
                        "rollback of {} failed: {rollback}",
                        prior.path.display()
                    )),
                }
            }
            let error = io::Error::new(
                error.kind(),
                format!("linking {}: {error}", item.path.display()),
            );
            if notes.is_empty() {
                return Err(error);
            }
            return Err(io::Error::new(
                error.kind(),
                format!("{error}; {}", notes.join("; ")),
            ));
        }
        published.push(item);
    }
    Ok(())
}

struct StagedOutput {
    path: PathBuf,
    temp: Temp,
}

fn stage(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<StagedOutput> {
    let temp = write_temp(path, write)?;
    Ok(StagedOutput {
        path: path.to_path_buf(),
        temp,
    })
}

fn publish_staged(staged: &[StagedOutput]) -> io::Result<()> {
    publish_staged_with(
        staged,
        |temp, path| temp.link(path),
        |path| fs::remove_file(path),
    )
}

pub fn save(path: &Path, raster: &Raster) -> io::Result<()> {
    publish(path, |file| {
        encode(file, raster).map_err(|e| io::Error::new(e.kind(), format!("PNG encoding: {e}")))
    })
}

pub fn save_edition(
    html_path: &Path,
    html: &str,
    png_path: &Path,
    raster: &Raster,
    epub: Option<(&Path, &[u8])>,
) -> io::Result<()> {
    let mut staged = Vec::with_capacity(if epub.is_some() { 3 } else { 2 });
    staged.push(stage(html_path, |file| file.write_all(html.as_bytes()))?);
    staged.push(stage(png_path, |file| {
        encode(file, raster).map_err(|e| io::Error::new(e.kind(), format!("PNG encoding: {e}")))
    })?);
    if let Some((path, bytes)) = epub {
        staged.push(stage(path, |file| file.write_all(bytes))?);
    }
    publish_staged(&staged)
}

#[derive(Debug)]
pub struct Published {
    path: PathBuf,
    handle: Handle,
    bytes: u64,
}

impl Published {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Remove a published file only while the path still names the file that
    /// was created here. A replaced path or a non-file entry is left intact.
    pub fn remove_owned(&self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.path) {
            Ok(metadata) if metadata.file_type().is_file() => {
                if Handle::from_path(&self.path)? != self.handle {
                    return Ok(false);
                }
                fs::remove_file(&self.path)?;
                Ok(true)
            }
            Ok(_) => Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug)]
pub enum PublishError {
    Budget { max: u64 },
    Io(io::Error),
}

#[derive(Debug)]
struct BudgetHit {
    max: u64,
}

impl fmt::Display for BudgetHit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "output exceeds --max-output-bytes limit of {} bytes",
            self.max
        )
    }
}

impl std::error::Error for BudgetHit {}

struct LimitedWriter<'a> {
    file: &'a mut File,
    written: u64,
    used: u64,
    cap: u64,
    max: u64,
    hit: bool,
}

impl Write for LimitedWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let total = self
            .used
            .checked_add(self.written)
            .and_then(|used| used.checked_add(data.len() as u64))
            .ok_or_else(|| io::Error::other("output byte overflow"))?;
        if total > self.cap {
            self.hit = true;
            return Err(io::Error::other(BudgetHit { max: self.max }));
        }
        self.file.write_all(data)?;
        self.written += data.len() as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn finish_published(temp: Temp, path: &Path, bytes: u64) -> Result<Published, PublishError> {
    let duplicate = temp
        .original
        .as_file()
        .try_clone()
        .map_err(PublishError::Io)?;
    let handle = Handle::from_file(duplicate).map_err(|error| {
        PublishError::Io(io::Error::new(
            error.kind(),
            format!("cannot identify output {}: {error}", path.display()),
        ))
    })?;
    temp.link(path).map_err(PublishError::Io)?;
    Ok(Published {
        path: path.to_path_buf(),
        handle,
        bytes,
    })
}

fn verify_written_png(temp: &Temp, expected: (u32, u32), written: u64) -> io::Result<()> {
    let check = File::open(&temp.path)?;
    if Handle::from_file(check.try_clone()?)? != temp.original {
        return Err(io::Error::other("temporary PNG identity changed"));
    }
    let metadata = check.metadata()?;
    if !metadata.is_file() || metadata.len() != written {
        return Err(io::Error::other("written PNG length differs"));
    }
    let mut reader = check;
    let mut header = [0u8; 24];
    reader.read_exact(&mut header)?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return Err(io::Error::other("written PNG header is invalid"));
    }
    let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    if (width, height) != expected {
        return Err(io::Error::other(format!(
            "written PNG is {width} × {height}, expected {} × {}",
            expected.0, expected.1
        )));
    }
    Ok(())
}

pub fn publish_bytes(
    path: &Path,
    bytes: &[u8],
    used: u64,
    max: u64,
) -> Result<Published, PublishError> {
    let length = u64::try_from(bytes.len()).map_err(|_| PublishError::Budget { max })?;
    let total = used
        .checked_add(length)
        .ok_or(PublishError::Budget { max })?;
    if total > max {
        return Err(PublishError::Budget { max });
    }
    let temp = write_temp(path, |file| file.write_all(bytes)).map_err(PublishError::Io)?;
    let metadata = temp
        .original
        .as_file()
        .metadata()
        .map_err(PublishError::Io)?;
    if metadata.len() != length {
        return Err(PublishError::Io(io::Error::other(
            "written length mismatch",
        )));
    }
    finish_published(temp, path, length)
}

pub fn publish_png(
    path: &Path,
    raster: &Raster,
    used: u64,
    cap: u64,
    max: u64,
) -> Result<Published, PublishError> {
    let (temp_path, file) = reserve(path).map_err(PublishError::Io)?;
    let original = Handle::from_file(file).map_err(|error| {
        PublishError::Io(io::Error::new(
            error.kind(),
            format!(
                "cannot identify temporary file, left {}: {error}",
                temp_path.display()
            ),
        ))
    })?;
    let mut temp = Temp {
        path: temp_path,
        original,
    };
    let (written, hit, result) = {
        let mut limited = LimitedWriter {
            file: temp.original.as_file_mut(),
            written: 0,
            used,
            cap,
            max,
            hit: false,
        };
        let result = write_png(&mut limited, raster);
        (limited.written, limited.hit, result)
    };
    if let Err(error) = result {
        if hit {
            return Err(PublishError::Budget { max });
        }
        return Err(PublishError::Io(io::Error::new(
            error.kind(),
            format!("PNG encoding: {error}"),
        )));
    }
    temp.original
        .as_file()
        .sync_all()
        .map_err(PublishError::Io)?;
    verify_written_png(&temp, raster.size(), written).map_err(PublishError::Io)?;
    finish_published(temp, path, written)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_idat_error_cannot_publish_a_truncated_png() {
        struct FailOnce(bool);
        impl Write for FailOnce {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if !self.0 && bytes == b"IDAT" {
                    self.0 = true;
                    return Err(io::Error::other("injected write failure"));
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let page = crate::demo::circle_and_chord().unwrap();
        let raster = inkfacet_render_cpu::render(
            &page,
            inkfacet_scene::Request {
                scale: 0.1,
                ..Default::default()
            },
        )
        .unwrap();
        let mut sink = FailOnce(false);
        let result = encode(&mut sink, &raster);
        assert!(sink.0 && result.is_err());
    }

    #[test]
    fn failed_write_and_late_destination_leave_no_partial_file() {
        let dir = std::env::temp_dir().join(format!("inkfacet-output-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("output.png");
        let interrupted = publish(&path, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("interrupted"))
        });
        assert!(interrupted.is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let race = publish(&path, |file| {
            file.write_all(b"ours")?;
            fs::write(&path, b"existing")
        });
        assert!(race.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rollback_preserves_a_replacement_and_reports_its_path() {
        let dir = std::env::temp_dir().join(format!("inkfacet-replaced-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("page.html");
        let other = dir.join("page.png");
        let staged = vec![
            stage(&path, |f| f.write_all(b"ours")).unwrap(),
            stage(&other, |f| f.write_all(b"other")).unwrap(),
        ];
        let error = publish_staged_with(
            &staged,
            |temp, dest| {
                if dest == path {
                    temp.link(dest)
                } else {
                    fs::rename(&path, dir.join("saved")).unwrap();
                    fs::write(&path, b"replacement").unwrap();
                    Err(io::Error::other("second link failed"))
                }
            },
            |path| fs::remove_file(path),
        )
        .unwrap_err();
        drop(staged);
        let result = fs::read(&path).ok();
        assert_eq!(result.as_deref(), Some(b"replacement".as_slice()));
        assert!(!other.exists());
        let message = error.to_string();
        assert!(message.contains("second link failed") && message.contains("page.html"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn rollback_does_not_follow_a_symlink_to_our_file() {
        let dir =
            std::env::temp_dir().join(format!("inkfacet-rollback-link-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("page.html");
        let other = dir.join("page.png");
        let staged = vec![
            stage(&path, |f| f.write_all(b"ours")).unwrap(),
            stage(&other, |f| f.write_all(b"other")).unwrap(),
        ];
        let temp_path = staged[0].temp.path.clone();
        let error = publish_staged_with(
            &staged,
            |temp, dest| {
                if dest == path {
                    temp.link(dest)
                } else {
                    fs::remove_file(&path).unwrap();
                    std::os::unix::fs::symlink(&temp_path, &path).unwrap();
                    Err(io::Error::other("second link failed"))
                }
            },
            |_| panic!("must preserve symlink"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("page.html"));
        assert_eq!(fs::read_link(&path).unwrap(), temp_path);
        drop(staged);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rollback_failure_reports_both_errors_and_the_residual_file() {
        let dir = std::env::temp_dir().join(format!("inkfacet-rollback-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("page.html");
        let other = dir.join("page.png");
        let staged = vec![
            stage(&path, |f| f.write_all(b"ours")).unwrap(),
            stage(&other, |f| f.write_all(b"other")).unwrap(),
        ];
        let error = publish_staged_with(
            &staged,
            |temp, dest| {
                if dest == path {
                    temp.link(dest)
                } else {
                    Err(io::Error::other("second link failed"))
                }
            },
            |_| {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "unlink denied",
                ))
            },
        )
        .unwrap_err();
        drop(staged);
        let message = error.to_string();
        for detail in ["second link failed", "page.html", "unlink denied"] {
            assert!(message.contains(detail), "{message}");
        }
        assert_eq!(fs::read(&path).unwrap(), b"ours");
        assert!(!other.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cleanup_preserves_a_replaced_temporary_file() {
        let dir = std::env::temp_dir().join(format!("inkfacet-cleanup-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("page.html");
        let first = write_temp(&path, |f| f.write_all(b"ours")).unwrap();
        let name = first.path.clone();
        fs::rename(&name, dir.join("saved")).unwrap();
        fs::write(&name, b"foreign").unwrap();
        assert!(first.link(&path).is_err());
        drop(first);
        assert_eq!(fs::read(name).unwrap(), b"foreign");
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_staging_and_occupied_second_destination_leave_no_partial_output() {
        let dir = std::env::temp_dir().join(format!("inkfacet-output-pair-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let html = dir.join("page.html");
        let png = dir.join("page.png");
        let result = stage(&html, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("first write failed"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

        let staged = vec![
            stage(&html, |file| file.write_all(b"<p>ours</p>")).unwrap(),
            stage(&png, |file| file.write_all(b"ours png")).unwrap(),
        ];
        fs::write(&png, b"existing").unwrap();
        let result = publish_staged(&staged);
        drop(staged);
        assert!(result.is_err());
        assert!(!html.exists());
        assert_eq!(fs::read(&png).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn third_destination_race_rolls_back_first_two_and_preserves_foreign_file() {
        let dir =
            std::env::temp_dir().join(format!("inkfacet-output-triple-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let html = dir.join("page.html");
        let png = dir.join("page.png");
        let epub = dir.join("page.epub");
        let staged = vec![
            stage(&html, |file| file.write_all(b"<p>ours</p>")).unwrap(),
            stage(&png, |file| file.write_all(b"ours png")).unwrap(),
            stage(&epub, |file| file.write_all(b"ours epub")).unwrap(),
        ];
        fs::write(&epub, b"foreign after preflight").unwrap();
        let result = publish_staged(&staged);
        drop(staged);
        let message = result.unwrap_err().to_string();
        assert!(message.contains("page.epub"), "{message}");
        assert!(!html.exists());
        assert!(!png.exists());
        assert_eq!(fs::read(&epub).unwrap(), b"foreign after preflight");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rollback_preserves_a_replaced_second_output_after_third_failure() {
        let dir =
            std::env::temp_dir().join(format!("inkfacet-output-second-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let html = dir.join("page.html");
        let png = dir.join("page.png");
        let epub = dir.join("page.epub");
        let staged = vec![
            stage(&html, |file| file.write_all(b"<p>ours</p>")).unwrap(),
            stage(&png, |file| file.write_all(b"ours png")).unwrap(),
            stage(&epub, |file| file.write_all(b"ours epub")).unwrap(),
        ];
        let error = publish_staged_with(
            &staged,
            |temp, dest| {
                if dest == epub {
                    fs::rename(&png, dir.join("saved.png")).unwrap();
                    fs::write(&png, b"replacement png").unwrap();
                    Err(io::Error::other("third link failed"))
                } else {
                    temp.link(dest)
                }
            },
            |path| fs::remove_file(path),
        )
        .unwrap_err();
        drop(staged);
        let message = error.to_string();
        assert!(
            message.contains("third link failed") && message.contains("page.png"),
            "{message}"
        );
        assert!(!html.exists());
        assert_eq!(fs::read(&png).unwrap(), b"replacement png");
        assert!(!epub.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hard_link_unsupported_leaves_no_outputs_or_temporary_files() {
        let dir = std::env::temp_dir().join(format!("inkfacet-output-link-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let html = dir.join("page.html");
        let staged = vec![stage(&html, |file| file.write_all(b"<p>ours</p>")).unwrap()];
        let error = publish_staged_with(
            &staged,
            |_, _| {
                Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "hard links unsupported",
                ))
            },
            |path| fs::remove_file(path),
        )
        .unwrap_err();
        drop(staged);
        let message = error.to_string();
        assert!(
            message.contains("hard links unsupported") && message.contains("page.html"),
            "{message}"
        );
        assert!(!html.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn published_png_streaming_enforces_cumulative_bytes() {
        let dir = std::env::temp_dir().join(format!("inkfacet-book-png-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let page = crate::demo::circle_and_chord().unwrap();
        let raster = inkfacet_render_cpu::render(
            &page,
            inkfacet_scene::Request {
                scale: 0.1,
                ..Default::default()
            },
        )
        .unwrap();
        let path = dir.join("page-0001.png");
        let published = publish_png(&path, &raster, 7, 7 + (1 << 20), 1 << 20).unwrap();
        assert_eq!(published.bytes(), fs::metadata(&path).unwrap().len());
        assert!(published.bytes() > 64);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let total = published.bytes();
        assert!(published.remove_owned().unwrap());
        assert!(!path.exists());

        // The limit is smaller than the encoded PNG, so streaming stops
        // mid-file and drops its temporary path without leaving a page.
        let limit = 7 + total - 64;
        let error = publish_png(&path, &raster, 7, limit, 1 << 20).unwrap_err();
        assert!(matches!(error, PublishError::Budget { max } if max == 1 << 20));
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

        let error = publish_png(&path, &raster, 0, total - 1, total).unwrap_err();
        assert!(matches!(error, PublishError::Budget { .. }));
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn published_files_reject_overwrites_and_cleanup_preserves_replacements() {
        let dir = std::env::temp_dir().join(format!("inkfacet-book-owned-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let path = dir.join("index.html");
        let published = publish_bytes(&path, b"ours", 0, 10).unwrap();
        fs::rename(&path, dir.join("saved.html")).unwrap();
        fs::write(&path, b"foreign").unwrap();
        assert!(!published.remove_owned().unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"foreign");
        fs::remove_file(&path).unwrap();
        assert!(published.remove_owned().unwrap());

        let first = publish_bytes(&path, b"first", 0, 100).unwrap();
        let error = publish_bytes(&path, b"second", 0, 100).unwrap_err();
        assert!(matches!(error, PublishError::Io(_)));
        assert_eq!(fs::read(&path).unwrap(), b"first");
        assert_eq!(first.bytes(), 5);

        let missing = dir.join("budget.html");
        let error = publish_bytes(&missing, b"0123456789", 5, 10).unwrap_err();
        assert!(matches!(error, PublishError::Budget { max: 10 }));
        assert!(!missing.exists());

        assert!(first.remove_owned().unwrap());
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
