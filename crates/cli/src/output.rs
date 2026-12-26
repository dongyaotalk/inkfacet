use inkfacet_render_cpu::{Limits, Raster};
use inkfacet_scene::Region;
use same_file::Handle;
use std::{
    fs::{self, File},
    io::{self, Write},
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

fn encode(file: impl Write, raster: &Raster) -> io::Result<()> {
    let mut sink = Checked(file, None);
    let (w, h) = raster.size();
    let mut encoder = png::Encoder::new(&mut sink, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer_with_size(CHUNK)?;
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
    stream.finish()?;
    writer.finish()?;
    sink.flush_error()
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

fn publish_pair(
    first_path: &Path,
    first_write: impl FnOnce(&mut File) -> io::Result<()>,
    second_path: &Path,
    second_write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let first = write_temp(first_path, first_write)?;
    let second = write_temp(second_path, second_write)?;
    link_pair(
        &first,
        first_path,
        || second.link(second_path),
        |path| fs::remove_file(path),
    )
}

fn link_pair(
    first: &Temp,
    first_path: &Path,
    link_second: impl FnOnce() -> io::Result<()>,
    unlink: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    first.link(first_path)?;
    if let Err(error) = link_second() {
        return match first.verify(first_path).and_then(|()| unlink(first_path)) {
            Ok(()) => Err(error),
            Err(rollback) => Err(io::Error::new(
                error.kind(),
                format!(
                    "{error}; rollback of {} failed: {rollback}",
                    first_path.display()
                ),
            )),
        };
    }
    Ok(())
}

pub fn save(path: &Path, raster: &Raster) -> io::Result<()> {
    publish(path, |file| {
        encode(file, raster).map_err(|e| io::Error::new(e.kind(), format!("PNG encoding: {e}")))
    })
}

pub fn save_pair(html_path: &Path, html: &str, png_path: &Path, raster: &Raster) -> io::Result<()> {
    publish_pair(
        html_path,
        |file| file.write_all(html.as_bytes()),
        png_path,
        |file| {
            encode(file, raster).map_err(|e| io::Error::new(e.kind(), format!("PNG encoding: {e}")))
        },
    )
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
        let first = write_temp(&path, |f| f.write_all(b"ours")).unwrap();
        let error = link_pair(
            &first,
            &path,
            || {
                fs::rename(&path, dir.join("saved")).unwrap();
                fs::write(&path, b"replacement").unwrap();
                Err(io::Error::other("second link failed"))
            },
            |file| fs::remove_file(file),
        )
        .unwrap_err();
        drop(first);
        let result = fs::read(&path).ok();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(result.as_deref(), Some(b"replacement".as_slice()));
        let message = error.to_string();
        assert!(message.contains("second link failed") && message.contains("page.html"));
    }

    #[cfg(unix)]
    #[test]
    fn rollback_does_not_follow_a_symlink_to_our_file() {
        let dir =
            std::env::temp_dir().join(format!("inkfacet-rollback-link-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("page.html");
        let first = write_temp(&path, |f| f.write_all(b"ours")).unwrap();
        let error = link_pair(
            &first,
            &path,
            || {
                fs::remove_file(&path).unwrap();
                std::os::unix::fs::symlink(&first.path, &path).unwrap();
                Err(io::Error::other("second link failed"))
            },
            |_| panic!("must preserve symlink"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("page.html"));
        assert_eq!(fs::read_link(path).unwrap(), first.path);
        drop(first);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rollback_failure_reports_both_errors_and_the_residual_file() {
        let dir = std::env::temp_dir().join(format!("inkfacet-rollback-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("page.html");
        let first = write_temp(&path, |f| f.write_all(b"ours")).unwrap();
        let error = link_pair(
            &first,
            &path,
            || Err(io::Error::other("second link failed")),
            |_| {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "unlink denied",
                ))
            },
        )
        .unwrap_err();
        drop(first);
        let message = error.to_string();
        for detail in ["second link failed", "page.html", "unlink denied"] {
            assert!(message.contains(detail), "{message}");
        }
        assert_eq!(fs::read(&path).unwrap(), b"ours");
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
    fn failed_second_link_rolls_back_the_first_output() {
        let dir = std::env::temp_dir().join(format!("inkfacet-output-pair-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let html = dir.join("page.html");
        let png = dir.join("page.png");
        let result = publish_pair(
            &html,
            |file| {
                file.write_all(b"partial")?;
                Err(io::Error::other("first write failed"))
            },
            &png,
            |_| panic!("second write after first failure"),
        );
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

        let result = publish_pair(
            &html,
            |file| file.write_all(b"<p>ours</p>"),
            &png,
            |file| {
                file.write_all(b"ours png")?;
                fs::write(&png, b"existing")
            },
        );
        assert!(result.is_err());
        assert!(!html.exists());
        assert_eq!(fs::read(&png).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        let result = publish_pair(
            &html,
            |file| file.write_all(b"<p>ours</p>"),
            &png.with_extension("other"),
            |file| {
                file.write_all(b"partial")?;
                Err(io::Error::other("interrupted"))
            },
        );
        assert!(result.is_err());
        assert!(!html.exists());
        assert!(!png.with_extension("other").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
