use inkfacet_content::{
    Bookmark, ChapterDocument, ChapterNodeKind, EditionError, EditionKind, EmbeddedImage,
    EmbeddedPng, EpubMetadata, EpubResource, ImagePath, LayoutProfile, NodeKind, TextRange, Theme,
    emit_chapter_epub, emit_chapter_html,
};
use inkfacet_edition_input::{
    AssetErrorKind, AssetLimits, AssetLoader, ChapterFormat, DEFAULT_MAX_INPUT_BYTES,
    MAX_HTML_BYTES, Media, encoded_payload_len, jpeg_dimensions, load_chapter_file,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const TABLE_DESCRIPTION: &str = "表格图像，不能传达图内单元格。";
const REPEATED_SENTENCE: &str = "先记下读数，再复核一次。";

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/edition/chapter-html")
        .canonicalize()
        .unwrap()
}

struct Temp(PathBuf);

impl Temp {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inkfacet-chapter-delivery-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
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

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = u32::from(chunk[0]);
        let second = chunk.get(1).copied().map_or(0, u32::from);
        let third = chunk.get(2).copied().map_or(0, u32::from);
        let combined = (first << 16) | (second << 8) | third;
        encoded.push(TABLE[((combined >> 18) & 63) as usize] as char);
        encoded.push(TABLE[((combined >> 12) & 63) as usize] as char);
        encoded.push(if chunk.len() > 1 {
            TABLE[((combined >> 6) & 63) as usize] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            TABLE[(combined & 63) as usize] as char
        } else {
            '='
        });
    }
    encoded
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

fn attr_values<'a>(html: &'a str, attr: &str) -> Vec<&'a str> {
    let needle = format!(" {attr}=\"");
    let mut rest = html;
    let mut values = Vec::new();
    while let Some(position) = rest.find(&needle) {
        rest = &rest[position + needle.len()..];
        let end = rest.find('"').expect("closing attribute quote");
        values.push(&rest[..end]);
        rest = &rest[end + 1..];
    }
    values
}

fn ids(html: &str) -> Vec<&str> {
    attr_values(html, "id")
}

fn media_for(path: &str) -> Media {
    Media::from_path(path).unwrap()
}

#[derive(Debug)]
struct ZipEntry {
    name: String,
    data: Vec<u8>,
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_stored_zip(bytes: &[u8]) -> Vec<ZipEntry> {
    assert!(bytes.len() >= 22);
    let eocd = bytes.len() - 22;
    assert_eq!(read_u32(bytes, eocd), 0x0605_4b50);
    let total = read_u16(bytes, eocd + 10);
    let central_size = read_u32(bytes, eocd + 12) as usize;
    let central_offset = read_u32(bytes, eocd + 16) as usize;
    assert_eq!(central_offset + central_size, eocd);
    let mut entries = Vec::with_capacity(usize::from(total));
    let mut offset = central_offset;
    for _ in 0..total {
        assert_eq!(read_u32(bytes, offset), 0x0201_4b50);
        assert_eq!(read_u16(bytes, offset + 10), 0);
        let crc = read_u32(bytes, offset + 16);
        let compressed = read_u32(bytes, offset + 20) as usize;
        let uncompressed = read_u32(bytes, offset + 24) as usize;
        let name_len = read_u16(bytes, offset + 28);
        let local_offset = read_u32(bytes, offset + 42) as usize;
        let name_start = offset + 46;
        let name_end = name_start + usize::from(name_len);
        let name = String::from_utf8(bytes[name_start..name_end].to_vec()).unwrap();
        offset = name_end;
        assert_eq!(read_u32(bytes, local_offset), 0x0403_4b50);
        assert_eq!(read_u32(bytes, local_offset + 14), crc);
        assert_eq!(compressed, uncompressed);
        let data_start = local_offset + 30 + usize::from(name_len);
        let data = bytes[data_start..data_start + compressed].to_vec();
        assert_eq!(data.len(), uncompressed);
        entries.push(ZipEntry { name, data });
    }
    assert_eq!(offset, eocd);
    entries
}

fn epub_entry<'a>(entries: &'a [ZipEntry], name: &str) -> &'a ZipEntry {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("missing ZIP entry {name}"))
}

fn fixture_epub_resources(document: &ChapterDocument, root: &Path) -> Vec<EpubResource> {
    let mut loader = AssetLoader::new(root, AssetLimits::default()).unwrap();
    for reference in document.image_references() {
        loader.resolve_reference(reference.path()).unwrap();
    }
    let mut snapshots: Vec<_> = loader.into_snapshots().into_iter().collect();
    snapshots.sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
    snapshots
        .into_iter()
        .map(|(path, snapshot)| match snapshot.metadata().media {
            Media::Png => EpubResource::png(path, snapshot.bytes().to_vec()),
            Media::Jpeg => EpubResource::jpeg(path, snapshot.bytes().to_vec(), jpeg_dimensions),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
        .unwrap()
}

fn encode_snapshots(
    document: &ChapterDocument,
    root: &Path,
) -> Result<HashMap<ImagePath, EmbeddedImage>, String> {
    let mut loader = AssetLoader::new(root, AssetLimits::default()).map_err(|e| e.to_string())?;
    for reference in document.image_references() {
        loader
            .resolve_reference(reference.path())
            .map_err(|error| error.to_string())?;
    }
    let snapshots = loader.into_snapshots();
    let mut images = HashMap::new();
    for (path, snapshot) in snapshots {
        let payload = encode_base64(snapshot.bytes());
        assert_eq!(
            encoded_payload_len(snapshot.bytes().len()),
            Some(payload.len())
        );
        let image = match snapshot.metadata().media {
            Media::Png => EmbeddedPng::from_base64(payload).map(EmbeddedImage::Png),
            Media::Jpeg => EmbeddedImage::jpeg_from_base64(payload),
        }
        .map_err(|error| error.to_string())?;
        images.insert(path, image);
    }
    Ok(images)
}

fn deliver(document: &ChapterDocument, root: &Path, output: &Path) -> Result<String, String> {
    let images = encode_snapshots(document, root)?;
    let edition = emit_chapter_html(
        document,
        &Theme::default(),
        &LayoutProfile::web(390),
        &images,
        MAX_HTML_BYTES,
    )
    .map_err(|error| error.to_string())?;
    fs::write(output, edition.source.as_bytes()).map_err(|error| error.to_string())?;
    Ok(edition.source)
}

fn fixture_document() -> ChapterDocument {
    let root = fixture_dir();
    let html = load_chapter_file(
        &root.join("chapter.html"),
        ChapterFormat::ChapterHtml,
        false,
        DEFAULT_MAX_INPUT_BYTES,
    )
    .unwrap();
    let json = load_chapter_file(
        &root.join("chapter.json"),
        ChapterFormat::ChapterJson,
        false,
        DEFAULT_MAX_INPUT_BYTES,
    )
    .unwrap();
    let multiline = load_chapter_file(
        &root.join("multiline.txt"),
        ChapterFormat::ChapterJson,
        true,
        DEFAULT_MAX_INPUT_BYTES,
    )
    .unwrap();
    assert!(html.warning.is_none());
    assert!(json.warning.is_none());
    assert!(multiline.warning.is_some());
    assert_eq!(html.source_bytes, 5_245);
    assert_eq!(json.source_bytes, 5_651);
    assert_eq!(multiline.source_bytes, 5_629);
    assert_eq!(html.document, json.document);
    assert_eq!(html.document, multiline.document);
    html.document
}

#[test]
fn fixture_delivery_emits_semantic_offline_html_with_stable_layout_map() {
    let document = fixture_document();
    let root = fixture_dir();

    let mut loader = AssetLoader::new(&root, AssetLimits::default()).unwrap();
    let expected_images = [
        ("tables/a.png", Media::Png, 96, 64),
        ("tables/b1.jpg", Media::Jpeg, 128, 80),
        ("tables/b2.jpg", Media::Jpeg, 128, 96),
        ("tables/c.png", Media::Png, 80, 64),
    ];
    let references: Vec<_> = document.image_references().collect();
    assert_eq!(references.len(), expected_images.len());
    for (reference, (path, media, width, height)) in references.iter().zip(expected_images) {
        assert_eq!(reference.path().as_str(), path);
        let metadata = loader.resolve_reference(reference.path()).unwrap();
        assert_eq!(metadata.media, media);
        assert_eq!((metadata.width, metadata.height), (width, height));
    }
    assert_eq!(loader.snapshots().len(), 4);
    let snapshots = loader.into_snapshots();

    let mut images = HashMap::new();
    for (path, _, _, _) in expected_images {
        let snapshot = snapshots
            .get(&ImagePath::new(path).unwrap())
            .expect("snapshot");
        let payload = encode_base64(snapshot.bytes());
        let image = match snapshot.metadata().media {
            Media::Png => EmbeddedPng::from_base64(payload).map(EmbeddedImage::Png),
            Media::Jpeg => EmbeddedImage::jpeg_from_base64(payload),
        }
        .unwrap();
        images.insert(snapshot.path().clone(), image);
    }

    let theme = Theme::default();
    let profile = LayoutProfile::web(390);
    let edition = emit_chapter_html(&document, &theme, &profile, &images, MAX_HTML_BYTES).unwrap();
    let html = &edition.source;

    assert_eq!(edition.layout.nodes.len(), 39);
    assert_eq!(
        edition.layout.nodes,
        document
            .layout_map(EditionKind::SemanticHtml, &theme, profile)
            .nodes
    );
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Section)
            .count(),
        7
    );
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Paragraph)
            .count(),
        29
    );
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Figure)
            .count(),
        3
    );
    for node in &edition.layout.nodes {
        let chapter_node = document.node(node.anchor.as_str()).unwrap();
        assert_eq!(node.source_span, chapter_node.span());
        let expected_kind = match chapter_node.kind() {
            ChapterNodeKind::Section => NodeKind::Section,
            ChapterNodeKind::Paragraph => NodeKind::Paragraph,
            ChapterNodeKind::ImageTable => NodeKind::Figure,
        };
        assert_eq!(node.kind, expected_kind);
    }

    let html_ids = ids(html);
    let unique: HashSet<_> = html_ids.iter().copied().collect();
    assert_eq!(unique.len(), html_ids.len());
    assert_eq!(html_ids.len(), 39 + 8);
    for node in &edition.layout.nodes {
        assert_eq!(
            html_ids
                .iter()
                .filter(|anchor| **anchor == node.anchor)
                .count(),
            1,
            "one DOM anchor for {}",
            node.anchor
        );
    }
    assert!(html_ids.contains(&"_if_chapter_toc"));
    assert!(html_ids.contains(&"_if_chapter_heading_s3034"));
    for anchor in html_ids
        .iter()
        .filter(|anchor| anchor.starts_with("_if_chapter_"))
    {
        assert!(
            !edition
                .layout
                .nodes
                .iter()
                .any(|node| node.anchor == *anchor)
        );
    }
    let labelled: HashSet<_> = attr_values(html, "aria-labelledby").into_iter().collect();
    assert_eq!(labelled.len(), 7);
    assert!(labelled.iter().all(|id| html_ids.contains(id)));
    assert_eq!(html.matches("<section ").count(), 7);
    assert_eq!(html.matches("</section>").count(), 7);
    assert_eq!(html.matches("<h1 id=").count(), 1);
    assert_eq!(html.matches("<h2 id=").count(), 3);
    assert_eq!(html.matches("<h3 id=").count(), 3);
    assert!(html.contains("<h1 id=\"_if_chapter_heading_s3034\">1 量一块圆石板上的弦</h1>"));
    assert!(html.contains("<h2 id=\"_if_chapter_heading_s3235\">4 总结与再量一次</h2>"));
    assert!(html.contains("<h3 id=\"_if_chapter_heading_s3038\">3.3 核对三组表图</h3>"));

    let nav_start = html.find("<nav ").unwrap();
    let nav_end = html.find("</nav>").unwrap() + "</nav>".len();
    let nav = &html[nav_start..nav_end];
    assert_eq!(
        attr_values(nav, "href"),
        vec![
            "#s3034", "#s3132", "#s3032", "#s3137", "#s303331", "#s3038", "#s3235"
        ]
    );
    assert_eq!(nav.matches("<ol>").count(), 3);

    assert_eq!(html.matches("<figure ").count(), 3);
    assert_eq!(html.matches("<figcaption>").count(), 3);
    assert_eq!(html.matches("</figcaption>").count(), 3);
    assert_eq!(html.matches("<img ").count(), 4);
    assert_eq!(
        attr_values(html, "data-source-path"),
        vec![
            "tables/a.png",
            "tables/b1.jpg",
            "tables/b2.jpg",
            "tables/c.png"
        ]
    );
    assert_eq!(
        attr_values(html, "alt"),
        vec![
            "表 1 测点与弦线",
            "表 2 上下片的复核图 第 1 片",
            "表 2 上下片的复核图 第 2 片",
            "表 3 小图记录",
        ]
    );
    assert_eq!(
        attr_values(html, "src")
            .iter()
            .map(|src| src.split_once(',').unwrap().0)
            .collect::<Vec<_>>(),
        vec![
            "data:image/png;base64",
            "data:image/jpeg;base64",
            "data:image/jpeg;base64",
            "data:image/png;base64",
        ]
    );
    for (source_path, _, _, _) in expected_images {
        let src = attr_values(html, "src")
            .into_iter()
            .find(|src| {
                let payload = src.split_once(',').unwrap().1;
                decode_base64(payload) == fs::read(root.join(source_path)).unwrap()
            })
            .expect("embedded bytes match source snapshot");
        assert_eq!(
            src,
            format!(
                "data:{};base64,{}",
                media_for(source_path).media_type(),
                encode_base64(&fs::read(root.join(source_path)).unwrap())
            )
        );
    }
    assert!(html.contains("<figcaption>表 1 测点与弦线</figcaption>"));
    assert!(html.contains("<figcaption>表 2 上下片的复核图</figcaption>"));
    assert!(html.contains("<figcaption>表 3 小图记录</figcaption>"));
    assert_eq!(
        attr_values(html, "aria-description"),
        vec![TABLE_DESCRIPTION; 4]
    );
    assert_eq!(attr_values(html, "data-source-kind").len(), 3 + 4);
    assert!(
        attr_values(html, "data-source-kind")
            .iter()
            .all(|kind| *kind == "table")
    );

    assert!(html.contains(
        "把这次测点画在纸上，得到表 1 的图。图中 chord 是两点之间的弦，span 表示量弦长的位置，写作 弦。"
    ));
    assert!(
        html.contains("记录表头写作 &quot;测点 &amp; 读数&quot;。"),
        "entities and quotes escape once"
    );
    assert!(!html.contains("&#x5F26;"));
    assert!(!html.contains("&amp;amp;"));
    assert_eq!(html.matches(REPEATED_SENTENCE).count(), 2);
    let repeated_nodes: Vec<_> = edition
        .layout
        .nodes
        .iter()
        .filter(|node| node.text.contains(REPEATED_SENTENCE))
        .map(|node| node.anchor.as_str())
        .collect();
    assert_eq!(repeated_nodes, vec!["p303236", "p3135"]);
    let bookmark =
        Bookmark::from_chapter_document(&document, "p303236", REPEATED_SENTENCE).unwrap();
    let located = bookmark
        .resolve_strict(&edition.layout, (1, 1), (1, 1))
        .unwrap();
    assert_eq!(located.anchor, "p303236");
    assert_eq!(located.edition, EditionKind::SemanticHtml);
    assert_eq!(located.range, TextRange::new(0, REPEATED_SENTENCE.len()));
    assert!(html_ids.contains(&located.anchor.as_str()));

    for copied in [
        "<div",
        "ChapterWrap",
        "figure-center",
        "data-image",
        "anchor=",
        "role=",
        "class=",
        "type=\"table\"",
        " style=",
        "<script",
        "<link",
        "<iframe",
        "<object",
        "<embed",
        "@import",
        "url(",
        "http://",
        "https://",
        "<table",
        "<tr",
        "<td",
        "<th",
    ] {
        assert!(
            !html.contains(copied),
            "unexpected markup or network marker: {copied}"
        );
    }
    assert!(
        attr_values(html, "href")
            .iter()
            .all(|href| href.starts_with('#'))
    );
    assert!(
        attr_values(html, "src")
            .iter()
            .all(|src| src.starts_with("data:image/"))
    );

    assert_eq!(
        emit_chapter_html(&document, &theme, &profile, &images, html.len())
            .unwrap()
            .source,
        edition.source
    );
    assert_eq!(
        emit_chapter_html(&document, &theme, &profile, &images, html.len() - 1),
        Err(EditionError::HtmlTooLarge {
            limit: html.len() - 1
        })
    );
}

#[test]
fn moved_html_keeps_all_embedded_images_and_rejects_missing_assets_without_output() {
    let document = fixture_document();
    let root = fixture_dir();
    let temp = Temp::new("moved");
    let output = temp.path("moved/nested/book.html");
    fs::create_dir_all(output.parent().unwrap()).unwrap();
    let html = deliver(&document, &root, &output).unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), html);
    assert!(!temp.path("moved/nested/tables").exists());
    assert!(!temp.path("moved/nested/images").exists());

    let moved = fs::read_to_string(&output).unwrap();
    let paths = attr_values(&moved, "data-source-path");
    let sources = attr_values(&moved, "src");
    assert_eq!(paths.len(), 4);
    assert_eq!(sources.len(), 4);
    for (path, source) in paths.iter().zip(sources) {
        assert!(source.starts_with("data:image/"));
        let (prefix, payload) = source.split_once(',').unwrap();
        assert_eq!(
            prefix,
            format!("data:{};base64", media_for(path).media_type())
        );
        assert_eq!(decode_base64(payload), fs::read(root.join(path)).unwrap());
    }

    let broken = Temp::new("missing");
    fs::create_dir_all(broken.path("tables")).unwrap();
    fs::copy(root.join("chapter.html"), broken.path("chapter.html")).unwrap();
    for path in ["tables/a.png", "tables/b1.jpg", "tables/b2.jpg"] {
        fs::copy(root.join(path), broken.path(path)).unwrap();
    }
    let loaded = load_chapter_file(
        &broken.path("chapter.html"),
        ChapterFormat::ChapterHtml,
        false,
        DEFAULT_MAX_INPUT_BYTES,
    )
    .unwrap();
    let missing_output = broken.path("out/book.html");
    fs::create_dir_all(missing_output.parent().unwrap()).unwrap();
    let error = deliver(&loaded.document, &broken.0, &missing_output).unwrap_err();
    assert!(error.contains("tables/c.png"), "unexpected error: {error}");
    assert!(!missing_output.exists());

    let missing_path = ImagePath::new("tables/c.png").unwrap();
    let mut images = encode_snapshots(&document, &root).unwrap();
    images.remove(&missing_path);
    assert_eq!(
        emit_chapter_html(
            &document,
            &Theme::default(),
            &LayoutProfile::web(390),
            &images,
            MAX_HTML_BYTES
        ),
        Err(EditionError::MissingResource(missing_path))
    );
}

#[test]
fn asset_and_html_budgets_charge_repeated_occurrences_of_the_same_image() {
    let document = fixture_document();
    let root = fixture_dir();
    let mut total_payload = 0usize;
    for reference in document.image_references() {
        let bytes = fs::read(root.join(reference.path().as_str())).unwrap();
        total_payload = total_payload
            .checked_add(encoded_payload_len(bytes.len()).unwrap())
            .unwrap();
    }
    let mut exact = AssetLoader::new(
        &root,
        AssetLimits {
            max_html_bytes: total_payload,
            ..AssetLimits::default()
        },
    )
    .unwrap();
    for reference in document.image_references() {
        exact.resolve_reference(reference.path()).unwrap();
    }
    assert_eq!(exact.remaining_html_bytes(), 0);

    let mut short = AssetLoader::new(
        &root,
        AssetLimits {
            max_html_bytes: total_payload - 1,
            ..AssetLimits::default()
        },
    )
    .unwrap();
    let mut rejected = None;
    let mut remaining_before_failure = 0;
    for reference in document.image_references() {
        remaining_before_failure = short.remaining_html_bytes();
        if let Err(error) = short.resolve_reference(reference.path()) {
            rejected = Some(error);
            break;
        }
    }
    let rejected = rejected.expect("shared payload budget must fail");
    assert_eq!(rejected.kind(), AssetErrorKind::HtmlLimit);
    assert!(!rejected.is_missing());
    assert_eq!(short.remaining_html_bytes(), remaining_before_failure);

    let same = ImagePath::new("tables/a.png").unwrap();
    let payload =
        encoded_payload_len(fs::metadata(root.join(same.as_str())).unwrap().len() as usize)
            .unwrap();
    let mut repeated = AssetLoader::new(
        &root,
        AssetLimits {
            max_html_bytes: payload * 2,
            ..AssetLimits::default()
        },
    )
    .unwrap();
    repeated.resolve_reference(&same).unwrap();
    assert_eq!(repeated.remaining_html_bytes(), payload);
    repeated.resolve_reference(&same).unwrap();
    assert_eq!(repeated.remaining_html_bytes(), 0);
    assert_eq!(
        repeated.resolve_reference(&same).unwrap_err().kind(),
        AssetErrorKind::HtmlLimit
    );
    assert_eq!(repeated.remaining_html_bytes(), 0);
}

#[test]
fn fixture_chapter_epub_delivers_navigation_images_and_reproducible_metadata() {
    let document = fixture_document();
    let root = fixture_dir();
    let resources = fixture_epub_resources(&document, &root);
    let metadata = EpubMetadata {
        identifier: "urn:inkfacet:test:fixture-chapter-epub".to_string(),
        title: "弦图章节 EPUB 测试".to_string(),
        language: "zh-CN".to_string(),
        modified: "2026-12-29T00:00:00Z".to_string(),
    };
    let theme = Theme::default();
    let edition = emit_chapter_epub(&document, &metadata, &theme, &resources).unwrap();
    let second = emit_chapter_epub(&document, &metadata, &theme, &resources).unwrap();
    assert_eq!(edition.bytes, second.bytes);
    assert_eq!(edition.layout, second.layout);
    assert_eq!(edition.layout.edition, EditionKind::Epub3);
    assert_eq!(edition.layout.profile, LayoutProfile::Epub);
    assert_eq!(edition.layout.nodes.len(), 39);
    assert_eq!(
        edition.layout.nodes,
        document
            .layout_map(EditionKind::Epub3, &theme, LayoutProfile::Epub)
            .nodes
    );
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Section)
            .count(),
        7
    );
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Paragraph)
            .count(),
        29
    );
    assert_eq!(
        edition
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Figure)
            .count(),
        3
    );
    for node in &edition.layout.nodes {
        assert_eq!(node.anchor, format!("EPUB/content.xhtml#{}", node.id));
    }
    let bookmark =
        Bookmark::from_chapter_document(&document, "p303236", REPEATED_SENTENCE).unwrap();
    let located = bookmark.resolve(&edition.layout).unwrap();
    assert_eq!(located.anchor, "EPUB/content.xhtml#p303236");
    assert_eq!(located.edition, EditionKind::Epub3);

    let entries = read_stored_zip(&edition.bytes);
    let entry_names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(
        entry_names,
        vec![
            "mimetype",
            "META-INF/container.xml",
            "EPUB/package.opf",
            "EPUB/nav.xhtml",
            "EPUB/content.xhtml",
            "EPUB/images/tables/a.png",
            "EPUB/images/tables/b1.jpg",
            "EPUB/images/tables/b2.jpg",
            "EPUB/images/tables/c.png",
        ]
    );
    assert_eq!(
        epub_entry(&entries, "EPUB/images/tables/a.png").data,
        fs::read(root.join("tables/a.png")).unwrap()
    );
    assert_eq!(
        epub_entry(&entries, "EPUB/images/tables/b1.jpg").data,
        fs::read(root.join("tables/b1.jpg")).unwrap()
    );
    assert_eq!(
        epub_entry(&entries, "EPUB/images/tables/b2.jpg").data,
        fs::read(root.join("tables/b2.jpg")).unwrap()
    );
    assert_eq!(
        epub_entry(&entries, "EPUB/images/tables/c.png").data,
        fs::read(root.join("tables/c.png")).unwrap()
    );

    let opf = String::from_utf8(epub_entry(&entries, "EPUB/package.opf").data.clone()).unwrap();
    assert!(opf.contains(
        "<dc:identifier id=\"pub-id\">urn:inkfacet:test:fixture-chapter-epub</dc:identifier>"
    ));
    assert!(opf.contains("<dc:title>弦图章节 EPUB 测试</dc:title>"));
    assert!(opf.contains("<dc:language>zh-CN</dc:language>"));
    assert!(opf.contains("<meta property=\"dcterms:modified\">2026-12-29T00:00:00Z</meta>"));
    assert!(opf.contains(
        "<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\"/>"
    ));
    assert!(!opf.contains("properties=\"mathml\""));
    assert!(
        opf.contains("<item id=\"img-1\" href=\"images/tables/a.png\" media-type=\"image/png\"/>")
    );
    assert!(
        opf.contains(
            "<item id=\"img-2\" href=\"images/tables/b1.jpg\" media-type=\"image/jpeg\"/>"
        )
    );
    assert!(
        opf.contains(
            "<item id=\"img-3\" href=\"images/tables/b2.jpg\" media-type=\"image/jpeg\"/>"
        )
    );
    assert!(
        opf.contains("<item id=\"img-4\" href=\"images/tables/c.png\" media-type=\"image/png\"/>")
    );
    assert_eq!(opf.matches("<item id=\"img-").count(), 4);
    assert_eq!(opf.matches("<spine>").count(), 1);
    assert_eq!(opf.matches("<itemref ").count(), 1);
    assert!(opf.contains("<itemref idref=\"content\"/>"));

    let content =
        String::from_utf8(epub_entry(&entries, "EPUB/content.xhtml").data.clone()).unwrap();
    assert!(!content.contains("data:"));
    assert_eq!(content.matches("<section ").count(), 7);
    assert_eq!(content.matches("<figure ").count(), 3);
    assert_eq!(content.matches("<figcaption>").count(), 3);
    assert_eq!(content.matches("<img ").count(), 4);
    assert_eq!(content.matches("<h1 id=").count(), 1);
    assert_eq!(content.matches("<h2 id=").count(), 3);
    assert_eq!(content.matches("<h3 id=").count(), 3);
    assert_eq!(
        attr_values(&content, "src"),
        vec![
            "images/tables/a.png",
            "images/tables/b1.jpg",
            "images/tables/b2.jpg",
            "images/tables/c.png"
        ]
    );
    assert_eq!(
        attr_values(&content, "data-source-path"),
        vec![
            "tables/a.png",
            "tables/b1.jpg",
            "tables/b2.jpg",
            "tables/c.png"
        ]
    );
    assert_eq!(
        attr_values(&content, "alt"),
        vec![
            "表 1 测点与弦线",
            "表 2 上下片的复核图 第 1 片",
            "表 2 上下片的复核图 第 2 片",
            "表 3 小图记录"
        ]
    );
    assert!(content.contains("<figcaption>表 1 测点与弦线</figcaption>"));
    assert!(content.contains("<figcaption>表 2 上下片的复核图</figcaption>"));
    assert!(content.contains("<figcaption>表 3 小图记录</figcaption>"));
    let content_ids = attr_values(&content, "id");
    let unique_ids: HashSet<_> = content_ids.iter().copied().collect();
    assert_eq!(unique_ids.len(), content_ids.len());
    assert_eq!(content_ids.len(), 46);
    for node in &edition.layout.nodes {
        assert_eq!(
            content_ids
                .iter()
                .filter(|anchor| **anchor == node.id.as_str())
                .count(),
            1,
            "one content anchor for {}",
            node.id
        );
    }

    let nav = String::from_utf8(epub_entry(&entries, "EPUB/nav.xhtml").data.clone()).unwrap();
    assert_eq!(nav.matches("<nav ").count(), 1);
    assert_eq!(nav.matches("<ol>").count(), 3);
    assert_eq!(nav.matches("</ol>").count(), 3);
    assert_eq!(nav.matches("<li>").count(), 7);
    assert_eq!(
        attr_values(&nav, "href"),
        vec![
            "content.xhtml#s3034",
            "content.xhtml#s3132",
            "content.xhtml#s3032",
            "content.xhtml#s3137",
            "content.xhtml#s303331",
            "content.xhtml#s3038",
            "content.xhtml#s3235",
        ]
    );
    for href in attr_values(&nav, "href") {
        let fragment = href.split_once('#').unwrap().1;
        assert!(content_ids.contains(&fragment));
    }
    assert!(!nav.contains("data:"));

    // Changing Web type size and print columns changes those editions, while
    // the fixed metadata and shared base theme yield identical EPUB bytes.
    let images = encode_snapshots(&document, &root).unwrap();
    let web_small = emit_chapter_html(
        &document,
        &Theme::default().scaled(1.0).unwrap(),
        &LayoutProfile::web(390),
        &images,
        MAX_HTML_BYTES,
    )
    .unwrap();
    let web_large = emit_chapter_html(
        &document,
        &Theme::default().scaled(1.5).unwrap(),
        &LayoutProfile::web(720),
        &images,
        MAX_HTML_BYTES,
    )
    .unwrap();
    assert_ne!(web_small.source, web_large.source);
    assert_ne!(
        LayoutProfile::print_one_column(),
        LayoutProfile::print_two_columns()
    );
    let repeated_epub =
        emit_chapter_epub(&document, &metadata, &Theme::default(), &resources).unwrap();
    assert_eq!(repeated_epub.bytes, edition.bytes);
    assert_eq!(repeated_epub.layout, edition.layout);
}
