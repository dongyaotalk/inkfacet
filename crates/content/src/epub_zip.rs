//! Minimal deterministic ZIP writer for EPUB 3.3 Open Container Format packages.
//!
//! Only stored entries with fixed metadata are supported. The first entry must
//! be the OCF `mimetype` file. All offsets, lengths and counts are checked
//! against the ZIP32 limits before allocating the output buffer.

use crate::EditionError;
use std::collections::HashSet;

const MIMETYPE: &[u8] = b"application/epub+zip";
const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIRECTORY_SIGNATURE: u32 = 0x0605_4b50;
const DOS_DATE_1980_01_01: u16 = 0x0021;
const DOS_TIME_MIDNIGHT: u16 = 0;
const ZIP32_LIMIT: u64 = u32::MAX as u64;
const ZIP32_ENTRY_LIMIT: usize = u16::MAX as usize;

pub(crate) struct StoredEntry<'a> {
    pub(crate) name: &'a str,
    pub(crate) data: &'a [u8],
}

struct PlannedEntry<'a> {
    entry: &'a StoredEntry<'a>,
    name_len: u16,
    data_len: u32,
    crc: u32,
    offset: u32,
}

/// Compute the standard IEEE CRC-32 used by PNG chunks and ZIP entries.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn valid_entry_name(name: &str) -> bool {
    if name.is_empty()
        || !name.is_ascii()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains('\\')
    {
        return false;
    }
    name.split('/').all(|segment| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && !segment.starts_with('.')
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    })
}

fn write_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_stored_zip(entries: &[StoredEntry<'_>]) -> Result<Vec<u8>, EditionError> {
    if entries.is_empty() {
        return Err(EditionError::InvalidArchive {
            message: "archive must contain entries",
        });
    }
    if entries.len() > ZIP32_ENTRY_LIMIT {
        return Err(EditionError::InvalidArchive {
            message: "entry count exceeds the ZIP32 limit",
        });
    }
    if entries[0].name != "mimetype" || entries[0].data != MIMETYPE {
        return Err(EditionError::InvalidArchive {
            message: "the first entry must be the OCF mimetype",
        });
    }

    let mut seen = HashSet::with_capacity(entries.len());
    let mut planned = Vec::with_capacity(entries.len());
    let mut offset: u64 = 0;
    for entry in entries {
        if !valid_entry_name(entry.name) {
            return Err(EditionError::InvalidArchive {
                message: "entry name is not a controlled relative path",
            });
        }
        let folded = entry.name.to_ascii_lowercase();
        if !seen.insert(folded) {
            return Err(EditionError::InvalidArchive {
                message: "duplicate or case-conflicting entry name",
            });
        }
        let name_len =
            u16::try_from(entry.name.len()).map_err(|_| EditionError::InvalidArchive {
                message: "entry name exceeds the ZIP32 limit",
            })?;
        let data_len =
            u32::try_from(entry.data.len()).map_err(|_| EditionError::ArchiveTooLarge {
                limit: ZIP32_LIMIT as usize,
            })?;
        let local_size = 30u64
            .checked_add(u64::from(name_len))
            .and_then(|size| size.checked_add(u64::from(data_len)))
            .ok_or(EditionError::ArchiveTooLarge {
                limit: ZIP32_LIMIT as usize,
            })?;
        let next_offset = offset
            .checked_add(local_size)
            .ok_or(EditionError::ArchiveTooLarge {
                limit: ZIP32_LIMIT as usize,
            })?;
        if offset > ZIP32_LIMIT || next_offset > ZIP32_LIMIT {
            return Err(EditionError::ArchiveTooLarge {
                limit: ZIP32_LIMIT as usize,
            });
        }
        let offset_u32 = u32::try_from(offset).map_err(|_| EditionError::ArchiveTooLarge {
            limit: ZIP32_LIMIT as usize,
        })?;
        planned.push(PlannedEntry {
            entry,
            name_len,
            data_len,
            crc: crc32(entry.data),
            offset: offset_u32,
        });
        offset = next_offset;
    }

    let central_offset = offset;
    let mut central_size: u64 = 0;
    for item in &planned {
        let size =
            46u64
                .checked_add(u64::from(item.name_len))
                .ok_or(EditionError::ArchiveTooLarge {
                    limit: ZIP32_LIMIT as usize,
                })?;
        central_size = central_size
            .checked_add(size)
            .ok_or(EditionError::ArchiveTooLarge {
                limit: ZIP32_LIMIT as usize,
            })?;
    }
    let central_end = central_offset
        .checked_add(central_size)
        .and_then(|end| end.checked_add(22))
        .ok_or(EditionError::ArchiveTooLarge {
            limit: ZIP32_LIMIT as usize,
        })?;
    if central_end > ZIP32_LIMIT {
        return Err(EditionError::ArchiveTooLarge {
            limit: ZIP32_LIMIT as usize,
        });
    }
    let central_size_u32 =
        u32::try_from(central_size).map_err(|_| EditionError::ArchiveTooLarge {
            limit: ZIP32_LIMIT as usize,
        })?;
    let central_offset_u32 =
        u32::try_from(central_offset).map_err(|_| EditionError::ArchiveTooLarge {
            limit: ZIP32_LIMIT as usize,
        })?;
    let entry_count = u16::try_from(entries.len()).map_err(|_| EditionError::InvalidArchive {
        message: "entry count exceeds the ZIP32 limit",
    })?;

    let total = integral_usize(central_end)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total)
        .map_err(|_| EditionError::ArchiveTooLarge {
            limit: ZIP32_LIMIT as usize,
        })?;

    for item in &planned {
        write_u32(&mut out, LOCAL_HEADER_SIGNATURE);
        write_u16(&mut out, 20);
        write_u16(&mut out, 0);
        write_u16(&mut out, 0);
        write_u16(&mut out, DOS_TIME_MIDNIGHT);
        write_u16(&mut out, DOS_DATE_1980_01_01);
        write_u32(&mut out, item.crc);
        write_u32(&mut out, item.data_len);
        write_u32(&mut out, item.data_len);
        write_u16(&mut out, item.name_len);
        write_u16(&mut out, 0);
        out.extend_from_slice(item.entry.name.as_bytes());
        out.extend_from_slice(item.entry.data);
    }

    for item in &planned {
        write_u32(&mut out, CENTRAL_HEADER_SIGNATURE);
        write_u16(&mut out, 20);
        write_u16(&mut out, 20);
        write_u16(&mut out, 0);
        write_u16(&mut out, 0);
        write_u16(&mut out, DOS_TIME_MIDNIGHT);
        write_u16(&mut out, DOS_DATE_1980_01_01);
        write_u32(&mut out, item.crc);
        write_u32(&mut out, item.data_len);
        write_u32(&mut out, item.data_len);
        write_u16(&mut out, item.name_len);
        write_u16(&mut out, 0);
        write_u16(&mut out, 0);
        write_u16(&mut out, 0);
        write_u16(&mut out, 0);
        write_u32(&mut out, 0);
        write_u32(&mut out, item.offset);
        out.extend_from_slice(item.entry.name.as_bytes());
    }

    write_u32(&mut out, END_OF_CENTRAL_DIRECTORY_SIGNATURE);
    write_u16(&mut out, 0);
    write_u16(&mut out, 0);
    write_u16(&mut out, entry_count);
    write_u16(&mut out, entry_count);
    write_u32(&mut out, central_size_u32);
    write_u32(&mut out, central_offset_u32);
    write_u16(&mut out, 0);

    debug_assert_eq!(out.len(), total);
    Ok(out)
}

fn integral_usize(value: u64) -> Result<usize, EditionError> {
    usize::try_from(value).map_err(|_| EditionError::ArchiveTooLarge {
        limit: ZIP32_LIMIT as usize,
    })
}

#[cfg(test)]
mod tests {
    use super::{StoredEntry, crc32, write_stored_zip};
    use crate::EditionError;

    #[test]
    fn crc32_matches_known_vectors() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b"hello"), 0x3610_a686);
    }

    #[test]
    fn zip_layout_is_fixed_and_rejects_bad_entries() {
        let entries = [
            StoredEntry {
                name: "mimetype",
                data: b"application/epub+zip",
            },
            StoredEntry {
                name: "EPUB/content.xhtml",
                data: b"<html/>",
            },
        ];
        let first = write_stored_zip(&entries).unwrap();
        let second = write_stored_zip(&entries).unwrap();
        assert_eq!(first, second);
        assert_eq!(&first[0..4], &[0x50, 0x4b, 0x03, 0x04]);
        assert_eq!(u16::from_le_bytes(first[8..10].try_into().unwrap()), 0);
        assert_eq!(
            u16::from_le_bytes(first[12..14].try_into().unwrap()),
            0x0021
        );
        assert_eq!(&first[30..38], b"mimetype");
        assert_eq!(&first[38..58], b"application/epub+zip");

        assert!(matches!(
            write_stored_zip(&[StoredEntry {
                name: "EPUB/content.xhtml",
                data: b"<html/>",
            }]),
            Err(EditionError::InvalidArchive { .. })
        ));
        assert!(matches!(
            write_stored_zip(&[
                StoredEntry {
                    name: "mimetype",
                    data: b"application/epub+zip",
                },
                StoredEntry {
                    name: "../escape",
                    data: b"x",
                },
            ]),
            Err(EditionError::InvalidArchive { .. })
        ));
        assert!(matches!(
            write_stored_zip(&[
                StoredEntry {
                    name: "mimetype",
                    data: b"application/epub+zip",
                },
                StoredEntry {
                    name: "EPUB/Content.xhtml",
                    data: b"a",
                },
                StoredEntry {
                    name: "EPUB/content.xhtml",
                    data: b"b",
                },
            ]),
            Err(EditionError::InvalidArchive { .. })
        ));
    }
}
