use inkfacet_content::ImagePath;
use inkfacet_edition_input::{
    AssetErrorKind, AssetLimits, AssetLoader, Media, charge_payload, encoded_payload_len,
    jpeg_dimensions, read_snapshot, validate_jpeg, validate_png, validate_relative_image_path,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const PNG: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/a.png");
const JPEG: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/b1.jpg");
const JPEG_CARD: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAIBAQEBAQIBAQECAgICAgQDAgICAgUEBAMEBgUGBgYFBgYGBwkIBgcJBwYGCAsICQoKCgoKBggLDAsKDAkKCgr/wAALCAAMABgBAREA/8QAFQABAQAAAAAAAAAAAAAAAAAABwj/xAAYEAEAAwEAAAAAAAAAAAAAAAAACEWEw//aAAgBAQAAPwCUxnIqn0chmpgZyKp9HIZv/9k=";

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-edition-input-assets-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.0.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn image(path: &str) -> ImagePath {
    ImagePath::new(path).unwrap()
}

fn decode_base64(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut value = 0_u32;
    let mut bits = 0_u32;
    for byte in input.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a') + 26,
            b'0'..=b'9' => u32::from(byte - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => continue,
            _ => panic!("invalid base64 byte"),
        };
        value = (value << 6) | digit;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((value >> bits) as u8);
            value &= (1 << bits) - 1;
        }
    }
    out
}

fn test_png(animated: bool, extra: Option<(png::chunk::ChunkType, &[u8])>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    if animated {
        encoder.set_animated(2, 0).unwrap();
    }
    let mut writer = encoder.write_header().unwrap();
    if let Some((chunk, data)) = extra {
        writer.write_chunk(chunk, data).unwrap();
    }
    writer.write_image_data(&[0]).unwrap();
    if animated {
        writer.write_image_data(&[255]).unwrap();
    }
    writer.finish().unwrap();
    bytes
}

#[test]
fn bounded_read_detects_growth_shrinkage_and_overflow() {
    let mut growing = io::Cursor::new(b"abcde");
    assert!(read_snapshot(&mut growing, 2).is_err());
    assert_eq!(growing.position(), 3);
    assert!(read_snapshot(b"ab".as_slice(), 3).is_err());
    assert!(read_snapshot(io::empty(), u64::MAX).is_err());
    assert_eq!(read_snapshot(b"abc".as_slice(), 3).unwrap(), b"abc");
}

#[test]
fn encoding_charges_padding_before_allocation() {
    let bytes = include_bytes!("../../../examples/mark.png");
    assert_eq!(bytes.len(), 133);
    let encoded = 180; // 4 * ceil(133 / 3), independent of the library.
    assert_eq!(encoded_payload_len(bytes.len()), Some(encoded));
    let mut remaining = encoded * 2;
    charge_payload(bytes.len(), &mut remaining).unwrap();
    assert_eq!(remaining, encoded);
    charge_payload(bytes.len(), &mut remaining).unwrap();
    assert_eq!(remaining, 0);
    assert!(charge_payload(1, &mut remaining).is_err());
    assert_eq!(remaining, 0);

    let mut short = encoded - 1;
    assert!(charge_payload(bytes.len(), &mut short).is_err());
    assert_eq!(short, encoded - 1);

    // Exercise the checked length calculation without allocating either buffer.
    let max_input = (usize::MAX / 4) * 3;
    let max_encoded = (usize::MAX / 4) * 4;
    assert_eq!(encoded_payload_len(max_input), Some(max_encoded));
    assert_eq!(encoded_payload_len(max_input + 1), None);
    let mut remaining = usize::MAX;
    charge_payload(max_input, &mut remaining).unwrap();
    assert_eq!(remaining, usize::MAX - max_encoded);
    for length in [max_input + 1, usize::MAX] {
        let before = remaining;
        assert!(charge_payload(length, &mut remaining).is_err());
        assert_eq!(remaining, before);
    }
}

#[test]
fn snapshot_is_charged_before_entropy_decode() {
    let src = decode_base64(JPEG_CARD);
    let mut remaining = 1152;
    let (width, height) = validate_jpeg(&src, &mut remaining).unwrap();
    assert_eq!((width, height), (24, 12));
    assert_eq!(remaining, 0);
    let mut short = 1151;
    assert!(
        validate_jpeg(&src, &mut short)
            .unwrap_err()
            .contains("--max-resource-bytes")
    );
    assert_eq!(short, 1151);
    // A structurally sound envelope is not proof of decodability.
    let mut corrupt = src;
    let h = corrupt.windows(2).position(|p| p == [255, 196]).unwrap();
    corrupt[h + 5] = 255;
    assert!(jpeg_dimensions(&corrupt).is_ok());
    assert!(validate_jpeg(&corrupt, &mut 1152).is_err());
}

#[test]
fn png_policy_budget_and_end_boundaries() {
    let mut remaining = 96 * 64 * 4;
    assert_eq!(validate_png(PNG, &mut remaining), Ok((96, 64)));
    assert_eq!(remaining, 0);
    let mut short = 96 * 64 * 4 - 1;
    assert!(
        validate_png(PNG, &mut short)
            .unwrap_err()
            .contains("--max-resource-bytes")
    );
    assert_eq!(short, 96 * 64 * 4 - 1);

    let animated = test_png(true, None);
    let mut budget = usize::MAX;
    assert!(
        validate_png(&animated, &mut budget)
            .unwrap_err()
            .contains("animated PNG")
    );
    let icc = test_png(false, Some((png::chunk::iCCP, b"ICC\0\0bad")));
    assert!(
        validate_png(&icc, &mut budget)
            .unwrap_err()
            .contains("color profile")
    );
    let mut trailing = PNG.to_vec();
    trailing.push(b'x');
    assert!(
        validate_png(&trailing, &mut budget)
            .unwrap_err()
            .contains("trailing data")
    );
    assert!(
        validate_png(&PNG[..PNG.len() - 2], &mut budget)
            .unwrap_err()
            .contains("truncated PNG")
    );
    assert!(
        validate_png(b"GIF89a", &mut budget)
            .unwrap_err()
            .contains("invalid PNG signature")
    );
    let mut bad_crc = PNG.to_vec();
    let idat = bad_crc.windows(4).position(|s| s == b"IDAT").unwrap();
    bad_crc[idat + 6] ^= 1;
    assert!(
        validate_png(&bad_crc, &mut budget)
            .unwrap_err()
            .contains("invalid PNG")
    );
}

#[test]
fn jpeg_fixture_dimensions_and_static_validation() {
    let mut remaining = 128 * 80 * 4;
    assert_eq!(validate_jpeg(JPEG, &mut remaining), Ok((128, 80)));
    assert_eq!(remaining, 0);
    let mut short = 128 * 80 * 4 - 1;
    assert!(
        validate_jpeg(JPEG, &mut short)
            .unwrap_err()
            .contains("--max-resource-bytes")
    );
    assert_eq!(short, 128 * 80 * 4 - 1);
    assert_eq!(jpeg_dimensions(JPEG), Ok((128, 80)));
    assert_eq!(jpeg_dimensions(PNG), Err("invalid JPEG signature"));
}

#[test]
fn relative_path_policy_rejects_unsafe_spellings() {
    for invalid in [
        "",
        "/a.png",
        "//host/a.png",
        "https://example.org/a.png",
        "data:image/png;base64,AAAA",
        "a\\b.png",
        "a//b.png",
        "./a.png",
        "a/../b.png",
        "a/./b.png",
        "%2e%2e/a.png",
        "a%2fb.png",
        ".hidden.png",
        "a/.b.png",
        "a.png.",
        "a/b/",
        "..",
        "a b.png",
        "é.png",
        "C:/a.png",
        "a\0b.png",
    ] {
        assert!(
            validate_relative_image_path(invalid).is_err(),
            "accepted unsafe path {invalid:?}"
        );
    }
    for valid in ["tables/a.png", "Card.JPEG", "a..b.png"] {
        assert!(
            validate_relative_image_path(valid).is_ok(),
            "rejected valid path {valid:?}"
        );
    }
}

#[test]
fn loader_shares_one_snapshot_and_charges_every_html_reference() {
    let temp = Temp::new();
    temp.write("tables/a.png", PNG);
    let length = PNG.len();
    let encoded = encoded_payload_len(length).unwrap();
    let path = image("tables/a.png");
    let mut loader = AssetLoader::new(
        &temp.0,
        AssetLimits {
            max_input_bytes: length as u64,
            max_resource_bytes: 96 * 64 * 4,
            max_html_bytes: encoded * 2,
        },
    )
    .unwrap();
    assert_eq!(
        loader.resolve_reference(&path).unwrap(),
        inkfacet_edition_input::AssetMetadata {
            media: Media::Png,
            width: 96,
            height: 64
        }
    );
    assert_eq!(loader.remaining_input_bytes(), 0);
    assert_eq!(loader.remaining_resource_bytes(), 0);
    let mut tight = AssetLoader::new(
        &temp.0,
        AssetLimits {
            max_input_bytes: PNG.len() as u64,
            max_resource_bytes: 96 * 64 * 4,
            max_html_bytes: encoded * 2 - 1,
        },
    )
    .unwrap();
    assert!(tight.resolve_reference(&path).is_ok());
    assert_eq!(tight.remaining_html_bytes(), encoded - 1);
    let error = tight.resolve_reference(&path).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::HtmlLimit);
    assert_eq!(tight.remaining_html_bytes(), encoded - 1);
    // A repeat still works after the source file disappears: the same snapshot
    // is reused, charged only for its second HTML occurrence.
    fs::remove_file(temp.path("tables/a.png")).unwrap();
    assert_eq!(loader.resolve_reference(&path).unwrap().width, 96);
    assert_eq!(loader.remaining_input_bytes(), 0);
    assert_eq!(loader.remaining_resource_bytes(), 0);
    assert_eq!(loader.remaining_html_bytes(), 0);
    assert_eq!(loader.snapshot(&path).unwrap().bytes(), PNG);
    assert_eq!(loader.snapshots().len(), 1);
    let error = loader.resolve_reference(&path).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::HtmlLimit);
    assert_eq!(loader.remaining_html_bytes(), 0);
}

#[test]
fn loader_enforces_exact_input_resource_and_media_policy() {
    let temp = Temp::new();
    temp.write("tables/a.png", PNG);
    temp.write("tables/b1.jpg", JPEG);
    temp.write("tables/fake.png", JPEG);
    temp.write("tables/fake.jpg", PNG);
    let path = image("tables/a.png");
    let length = PNG.len() as u64;
    let mut exact = AssetLoader::new(
        &temp.0,
        AssetLimits {
            max_input_bytes: length,
            max_resource_bytes: 96 * 64 * 4,
            max_html_bytes: usize::MAX,
        },
    )
    .unwrap();
    assert!(exact.resolve_reference(&path).is_ok());
    let mut short_input = AssetLoader::new(
        &temp.0,
        AssetLimits {
            max_input_bytes: length - 1,
            max_resource_bytes: 96 * 64 * 4,
            max_html_bytes: usize::MAX,
        },
    )
    .unwrap();
    let error = short_input.resolve_reference(&path).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::InputLimit);
    assert!(error.to_string().contains("--max-input-bytes"));
    let mut short_resource = AssetLoader::new(
        &temp.0,
        AssetLimits {
            max_input_bytes: length,
            max_resource_bytes: 96 * 64 * 4 - 1,
            max_html_bytes: usize::MAX,
        },
    )
    .unwrap();
    let error = short_resource.resolve_reference(&path).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::ResourceLimit);
    assert!(error.to_string().contains("--max-resource-bytes"));

    let mut loader = AssetLoader::new(&temp.0, AssetLimits::default()).unwrap();
    assert_eq!(
        loader.resolve_reference(&image("tables/b1.jpg")).unwrap(),
        inkfacet_edition_input::AssetMetadata {
            media: Media::Jpeg,
            width: 128,
            height: 80
        }
    );
    for (name, needle) in [
        ("tables/fake.png", "invalid PNG signature"),
        ("tables/fake.jpg", "invalid JPEG signature"),
    ] {
        let error = loader.resolve_reference(&image(name)).unwrap_err();
        assert_eq!(error.kind(), AssetErrorKind::InvalidMedia);
        assert!(error.to_string().contains(needle), "{error}");
    }
    let error = loader
        .resolve_reference(&image("tables/a.gif"))
        .unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::UnsupportedMedia);
    assert!(error.to_string().contains("expected a .png"));
    let error = loader.resolve_reference(&image("edition.typ")).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::ReservedEntry);
    let error = loader
        .resolve_reference(&image("EDITION.TYP/a.png"))
        .unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::ReservedEntry);
}

#[test]
fn loader_reports_missing_once_continues_and_rejects_case_and_links() {
    let temp = Temp::new();
    temp.write("tables/a.png", PNG);
    fs::create_dir_all(temp.path("tables/dir.png")).unwrap();
    let mut loader = AssetLoader::new(&temp.0, AssetLimits::default()).unwrap();
    let missing = image("tables/missing.png");
    let error = loader.resolve_reference(&missing).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::Missing);
    let again = loader.resolve_reference(&missing).unwrap_err();
    assert_eq!(again.kind(), AssetErrorKind::Missing);
    assert_eq!(again, error);
    let error = loader
        .resolve_reference(&image("tables/dir.png"))
        .unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::NotRegular);

    // Two names differing only by ASCII case conflict before filesystem lookup.
    let mut case = AssetLoader::new(&temp.0, AssetLimits::default()).unwrap();
    assert_eq!(
        case.resolve_reference(&image("tables/Plate.png"))
            .unwrap_err()
            .kind(),
        AssetErrorKind::Missing
    );
    assert_eq!(
        case.resolve_reference(&image("tables/plate.png"))
            .unwrap_err()
            .kind(),
        AssetErrorKind::CaseConflict
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(temp.path("tables/a.png"), temp.path("tables/link.png")).unwrap();
        let mut links = AssetLoader::new(&temp.0, AssetLimits::default()).unwrap();
        let error = links
            .resolve_reference(&image("tables/link.png"))
            .unwrap_err();
        assert_eq!(error.kind(), AssetErrorKind::Symlink);
        assert!(error.to_string().contains("symlink"));
    }

    let missing_root = AssetLoader::new(&temp.path("absent"), AssetLimits::default());
    assert_eq!(missing_root.err().unwrap().kind(), AssetErrorKind::Root);
    let file_root = AssetLoader::new(&temp.path("tables/a.png"), AssetLimits::default());
    assert_eq!(file_root.err().unwrap().kind(), AssetErrorKind::Root);
}

#[test]
fn control_character_and_parent_structure_errors_are_stable() {
    let temp = Temp::new();
    temp.write("tables/a.png", PNG);
    temp.write("plain", b"x");
    let mut loader = AssetLoader::new(&temp.0, AssetLimits::default()).unwrap();
    let error = loader.resolve_reference(&image("plain/a.png")).unwrap_err();
    assert_eq!(error.kind(), AssetErrorKind::NotRegular);
    assert!(error.to_string().contains("parent is not a directory"));
    assert!(Path::new(&temp.0).is_dir());
}
