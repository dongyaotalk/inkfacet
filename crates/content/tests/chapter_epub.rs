use inkfacet_content::{
    Bookmark, ChapterBlock, ChapterDocument, ChapterImagePart, ChapterImageTable, ChapterNodeKind,
    ChapterParagraph, ChapterSection, ContentId, EditionError, EditionKind, EpubMetadata,
    EpubResource, FormulaExpr, ImagePath, Inline, LayoutMap, LayoutProfile, NodeKind, SourceSpan,
    Theme, chapter_content_id, emit_chapter_epub,
};
use std::collections::HashSet;

const SAME_PNG: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/a.png");
const ONE_PNG: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/c.png");
const FIRST_JPEG: &[u8] = include_bytes!("../../../examples/edition/chapter-html/tables/b1.jpg");

#[derive(Debug)]
struct ZipEntry {
    name: String,
    data: Vec<u8>,
    method: u16,
    flags: u16,
    time: u16,
    date: u16,
    name_len: u16,
    extra_len: u16,
    comment_len: u16,
    crc: u32,
    local_offset: u32,
    version_needed: u16,
}

impl ZipEntry {
    fn text(&self) -> String {
        String::from_utf8(self.data.clone()).expect("UTF-8 ZIP entry")
    }
}

fn crc32(bytes: &[u8]) -> u32 {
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

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn parse_zip(bytes: &[u8]) -> Vec<ZipEntry> {
    assert!(bytes.len() >= 22);
    let eocd = bytes.len() - 22;
    assert_eq!(read_u32(bytes, eocd), 0x0605_4b50);
    assert_eq!(read_u16(bytes, eocd + 4), 0);
    assert_eq!(read_u16(bytes, eocd + 6), 0);
    let disk_count = read_u16(bytes, eocd + 8);
    let total_count = read_u16(bytes, eocd + 10);
    assert_eq!(disk_count, total_count);
    let central_size = read_u32(bytes, eocd + 12) as usize;
    let central_offset = read_u32(bytes, eocd + 16) as usize;
    assert_eq!(read_u16(bytes, eocd + 20), 0);
    assert_eq!(central_offset + central_size, eocd);

    let mut entries = Vec::with_capacity(usize::from(total_count));
    let mut offset = central_offset;
    for _ in 0..total_count {
        assert_eq!(read_u32(bytes, offset), 0x0201_4b50);
        assert_eq!(read_u16(bytes, offset + 4), 20);
        assert_eq!(read_u16(bytes, offset + 6), 20);
        assert_eq!(read_u16(bytes, offset + 8), 0);
        assert_eq!(read_u16(bytes, offset + 10), 0);
        assert_eq!(read_u16(bytes, offset + 12), 0);
        assert_eq!(read_u16(bytes, offset + 14), 0x0021);
        let crc = read_u32(bytes, offset + 16);
        let compressed = read_u32(bytes, offset + 20) as usize;
        let uncompressed = read_u32(bytes, offset + 24) as usize;
        let name_len = read_u16(bytes, offset + 28);
        let extra_len = read_u16(bytes, offset + 30);
        let comment_len = read_u16(bytes, offset + 32);
        assert_eq!(read_u16(bytes, offset + 34), 0);
        assert_eq!(read_u16(bytes, offset + 36), 0);
        assert_eq!(read_u32(bytes, offset + 38), 0);
        let local_offset = read_u32(bytes, offset + 42);
        assert_eq!(extra_len, 0);
        assert_eq!(comment_len, 0);
        let name_start = offset + 46;
        let name_end = name_start + usize::from(name_len);
        let name = String::from_utf8(bytes[name_start..name_end].to_vec()).unwrap();
        offset = name_end;

        let local = local_offset as usize;
        assert_eq!(read_u32(bytes, local), 0x0403_4b50);
        assert_eq!(read_u16(bytes, local + 4), 20);
        assert_eq!(read_u16(bytes, local + 6), 0);
        assert_eq!(read_u16(bytes, local + 8), 0);
        assert_eq!(read_u16(bytes, local + 10), 0);
        assert_eq!(read_u16(bytes, local + 12), 0x0021);
        assert_eq!(read_u32(bytes, local + 14), crc);
        assert_eq!(read_u32(bytes, local + 18) as usize, compressed);
        assert_eq!(read_u32(bytes, local + 22) as usize, uncompressed);
        assert_eq!(read_u16(bytes, local + 26), name_len);
        assert_eq!(read_u16(bytes, local + 28), 0);
        let local_name = &bytes[local + 30..local + 30 + usize::from(name_len)];
        assert_eq!(local_name, name.as_bytes());
        let data_start = local + 30 + usize::from(name_len);
        let data = bytes[data_start..data_start + compressed].to_vec();
        assert_eq!(compressed, uncompressed);
        assert_eq!(crc, crc32(&data));
        entries.push(ZipEntry {
            name,
            data,
            method: 0,
            flags: 0,
            time: 0,
            date: 0x0021,
            name_len,
            extra_len: 0,
            comment_len: 0,
            crc,
            local_offset,
            version_needed: 20,
        });
    }
    assert_eq!(offset, eocd);
    entries
}

fn entry<'a>(entries: &'a [ZipEntry], name: &str) -> &'a ZipEntry {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("missing ZIP entry {name}"))
}

fn assert_xml_entities(text: &str) {
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        let after = &rest[index + 1..];
        let Some(end) = after.find(';') else {
            panic!("unterminated XML entity in {text:?}");
        };
        let entity = &after[..end];
        let valid = matches!(entity, "amp" | "lt" | "gt" | "quot" | "apos")
            || (entity.starts_with("#x")
                && entity.len() > 2
                && entity[2..].bytes().all(|byte| byte.is_ascii_hexdigit()))
            || (entity.starts_with('#')
                && entity.len() > 1
                && entity[1..].bytes().all(|byte| byte.is_ascii_digit()));
        assert!(valid, "invalid XML entity &{entity};");
        rest = &after[end + 1..];
    }
}

fn assert_well_formed_xml(xml: &str) {
    assert!(!xml.starts_with('\u{feff}'), "XML must not contain a BOM");
    for character in xml.chars() {
        let code = u32::from(character);
        assert!(
            matches!(code, 0x9 | 0xa | 0xd)
                || (0x20..=0xd7ff).contains(&code)
                || (0xe000..=0xfffd).contains(&code)
                || (0x10000..=0x10ffff).contains(&code),
            "illegal XML character U+{code:04X}"
        );
    }
    let mut stack: Vec<String> = Vec::new();
    let bytes = xml.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            let end = xml[index..]
                .find('<')
                .map(|relative| index + relative)
                .unwrap_or(xml.len());
            assert_xml_entities(&xml[index..end]);
            index = end;
            continue;
        }
        if xml[index..].starts_with("<?") {
            let end = xml[index..]
                .find("?>")
                .expect("unterminated XML declaration")
                + index;
            index = end + 2;
            continue;
        }
        if xml[index..].starts_with("<!--") {
            let end = xml[index..].find("-->").expect("unterminated XML comment") + index;
            index = end + 3;
            continue;
        }
        if xml[index..].starts_with("<!DOCTYPE html>") {
            index += "<!DOCTYPE html>".len();
            continue;
        }
        assert!(
            !xml[index..].starts_with("<!"),
            "unexpected XML declaration or doctype"
        );
        if xml[index..].starts_with("</") {
            let end = xml[index..].find('>').expect("unterminated closing tag") + index;
            let name = &xml[index + 2..end];
            assert!(!name.is_empty() && !name.contains(char::is_whitespace));
            assert_eq!(
                stack.pop().as_deref(),
                Some(name),
                "mismatched closing tag </{name}>"
            );
            index = end + 1;
            continue;
        }
        let mut cursor = index + 1;
        let mut quote = None;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            if let Some(active) = quote {
                if byte == active {
                    quote = None;
                }
            } else if byte == b'"' || byte == b'\'' {
                quote = Some(byte);
            } else if byte == b'>' {
                break;
            }
            cursor += 1;
        }
        assert!(quote.is_none() && cursor < bytes.len(), "unclosed XML tag");
        let content = &xml[index + 1..cursor];
        assert!(!content.contains('<'), "raw '<' inside a tag");
        let trimmed = content.trim_end();
        let self_closing = trimmed.ends_with('/');
        let body = if self_closing {
            trimmed[..trimmed.len() - 1].trim_end()
        } else {
            trimmed
        };
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        let name = &body[..name_end];
        assert!(!name.is_empty(), "empty XML tag name");
        assert!(
            name.bytes()
                .all(|byte| byte.is_ascii_alphanumeric()
                    || matches!(byte, b':' | b'-' | b'_' | b'.')),
            "invalid XML name {name:?}"
        );
        let attrs = &body[name_end..];
        let mut attr_cursor = 0usize;
        let chars: Vec<char> = attrs.chars().collect();
        let mut seen_attrs = HashSet::new();
        while attr_cursor < chars.len() {
            while attr_cursor < chars.len() && chars[attr_cursor].is_whitespace() {
                attr_cursor += 1;
            }
            if attr_cursor == chars.len() {
                break;
            }
            let attr_start = attr_cursor;
            while attr_cursor < chars.len()
                && !chars[attr_cursor].is_whitespace()
                && chars[attr_cursor] != '='
            {
                attr_cursor += 1;
            }
            let attr_name: String = chars[attr_start..attr_cursor].iter().collect();
            assert!(!attr_name.is_empty(), "empty XML attribute name");
            assert!(
                seen_attrs.insert(attr_name.clone()),
                "duplicate attribute {attr_name}"
            );
            while attr_cursor < chars.len() && chars[attr_cursor].is_whitespace() {
                attr_cursor += 1;
            }
            assert_eq!(
                chars.get(attr_cursor),
                Some(&'='),
                "attribute {attr_name} lacks '='"
            );
            attr_cursor += 1;
            while attr_cursor < chars.len() && chars[attr_cursor].is_whitespace() {
                attr_cursor += 1;
            }
            let quote_char = *chars.get(attr_cursor).expect("attribute lacks a quote");
            assert!(
                quote_char == '"' || quote_char == '\'',
                "attribute {attr_name} must be quoted"
            );
            attr_cursor += 1;
            let value_start = attr_cursor;
            while attr_cursor < chars.len() && chars[attr_cursor] != quote_char {
                attr_cursor += 1;
            }
            assert!(
                attr_cursor < chars.len(),
                "unterminated attribute {attr_name}"
            );
            let value: String = chars[value_start..attr_cursor].iter().collect();
            assert_xml_entities(&value);
            attr_cursor += 1;
        }
        if !self_closing {
            stack.push(name.to_string());
        }
        index = cursor + 1;
    }
    assert!(stack.is_empty(), "unclosed XML tags {stack:?}");
}

#[derive(Default)]
struct Fixture {
    pos: usize,
}

enum InlineSpec {
    Text(String),
    Reference(String, ContentId),
    Math(String, String, FormulaExpr),
}

impl Fixture {
    fn span(&mut self, length: usize) -> SourceSpan {
        let start = self.pos;
        self.pos += length.max(1);
        SourceSpan::new(start, self.pos).unwrap()
    }

    fn paragraph(&mut self, key: &str, parts: Vec<InlineSpec>) -> ChapterParagraph {
        let start = self.pos;
        let mut content = Vec::new();
        for part in parts {
            let span = match &part {
                InlineSpec::Text(text) | InlineSpec::Reference(text, _) => self.span(text.len()),
                InlineSpec::Math(source, _, _) => self.span(source.len()),
            };
            content.push(match part {
                InlineSpec::Text(text) => Inline::Text { text, span },
                InlineSpec::Reference(label, target) => Inline::Reference {
                    label,
                    target,
                    span,
                },
                InlineSpec::Math(source, alt, expr) => Inline::Math {
                    source,
                    alt,
                    expr,
                    span,
                },
            });
        }
        let span = SourceSpan::new(start, self.pos).unwrap();
        ChapterParagraph::new(key, span, content).unwrap()
    }

    fn table(&mut self, key: &str, caption: &str, paths: &[&str]) -> ChapterImageTable {
        let start = self.pos;
        let caption_span = self.span(caption.len());
        let mut parts = Vec::with_capacity(paths.len());
        for path in paths {
            let span = self.span(path.len());
            parts.push(ChapterImagePart::new(ImagePath::new(*path).unwrap(), span));
        }
        let span = SourceSpan::new(start, self.pos).unwrap();
        ChapterImageTable::new(key, span, caption, caption_span, parts).unwrap()
    }

    fn section<F>(
        &mut self,
        key: &str,
        level: u8,
        parent: Option<usize>,
        title: &str,
        build: F,
    ) -> ChapterSection
    where
        F: FnOnce(&mut Self) -> Vec<ChapterBlock>,
    {
        let start = self.pos;
        let blocks = build(self);
        if blocks.is_empty() {
            let _ = self.span(1);
        }
        let span = SourceSpan::new(start, self.pos).unwrap();
        ChapterSection::new(key, level, parent, title, span, blocks).unwrap()
    }

    fn finish(self, sections: Vec<ChapterSection>) -> ChapterDocument {
        ChapterDocument::new(SourceSpan::new(0, self.pos.max(1)).unwrap(), sections).unwrap()
    }
}

const ROOT_TITLE: &str = "1 总览 & <标题> \"引号\" <script>alert(1)</script>";
const CHILD_TITLE: &str = "2 子节 \"A\" & <B>";
const GRAND_TITLE: &str = "3.1 三级 & <表>";
const REPEAT_CAPTION: &str = "表 1 重复 & \"读数\" <原>";
const MIXED_CAPTION: &str = "表 2 混合 & <复核>";
const SINGLE_CAPTION: &str = "表 3 单图";

fn fixture_chapter() -> ChapterDocument {
    let child_id = chapter_content_id(ChapterNodeKind::Section, "child").unwrap();
    let mut fixture = Fixture::default();
    let root = fixture.section("root", 1, None, ROOT_TITLE, |fixture| {
        let paragraph = fixture.paragraph(
            "p-mix",
            vec![
                InlineSpec::Text("混合文本 & <tag> \"引号\" '单引号'。".to_string()),
                InlineSpec::Reference("引用 & <标签>".to_string(), child_id),
                InlineSpec::Text("。".to_string()),
            ],
        );
        let table = fixture.table(
            "t-repeat",
            REPEAT_CAPTION,
            &["images/same.png", "images/same.png"],
        );
        vec![
            ChapterBlock::Paragraph(paragraph),
            ChapterBlock::ImageTable(table),
        ]
    });
    let child = fixture.section("child", 2, Some(0), CHILD_TITLE, |fixture| {
        let paragraph =
            fixture.paragraph("p-child", vec![InlineSpec::Text("子节正文。".to_string())]);
        let table = fixture.table(
            "t-mixed",
            MIXED_CAPTION,
            &["tables/one.png", "tables/first.jpg"],
        );
        vec![
            ChapterBlock::Paragraph(paragraph),
            ChapterBlock::ImageTable(table),
        ]
    });
    let grand = fixture.section("grand", 3, Some(1), GRAND_TITLE, |fixture| {
        let table = fixture.table("t-single", SINGLE_CAPTION, &["tables/one.png"]);
        vec![ChapterBlock::ImageTable(table)]
    });
    fixture.finish(vec![root, child, grand])
}

fn metadata() -> EpubMetadata {
    EpubMetadata {
        identifier: "urn:inkfacet:test:chapter-epub".to_string(),
        title: "InkFacet 章节 EPUB".to_string(),
        language: "zh-CN".to_string(),
        modified: "2026-12-29T00:00:00Z".to_string(),
    }
}

fn png(path: &str, bytes: &[u8]) -> EpubResource {
    EpubResource::png(ImagePath::new(path).unwrap(), bytes.to_vec()).unwrap()
}

fn jpeg(path: &str) -> EpubResource {
    EpubResource::jpeg(
        ImagePath::new(path).unwrap(),
        FIRST_JPEG.to_vec(),
        |bytes| {
            assert!(bytes.starts_with(&[0xff, 0xd8, 0xff]));
            Ok((128, 80))
        },
    )
    .unwrap()
}

fn mixed_resources() -> Vec<EpubResource> {
    vec![
        png("tables/one.png", ONE_PNG),
        jpeg("tables/first.jpg"),
        png("images/same.png", SAME_PNG),
    ]
}

fn esc(value: &str) -> String {
    let mut out = String::new();
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            character => out.push(character),
        }
    }
    out
}

fn toc_entries(nav: &str) -> Vec<(String, usize, String)> {
    let mut depth = 0usize;
    let mut entries = Vec::new();
    for line in nav.lines() {
        let trimmed = line.trim();
        if trimmed == "<ol>" {
            depth += 1;
        } else if trimmed == "</ol>" {
            depth = depth.checked_sub(1).expect("balanced nav lists");
        } else if let Some(rest) = trimmed.strip_prefix("<li><a href=\"content.xhtml#") {
            let end = rest.find('"').expect("closing nav href");
            let id = rest[..end].to_string();
            let label_start = rest.find('>').expect("nav anchor text") + 1;
            let label = rest[label_start..]
                .strip_suffix("</a>")
                .unwrap_or(&rest[label_start..])
                .to_string();
            entries.push((id, depth, label));
        }
    }
    assert_eq!(depth, 0);
    entries
}

fn content_headings(content: &str) -> Vec<(String, String, String)> {
    let mut headings = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        for tag in ["h1", "h2", "h3"] {
            if let Some(rest) = trimmed.strip_prefix(&format!("<{tag} ")) {
                let id_start = rest.find("id=\"").expect("heading id") + 4;
                let id_end = rest[id_start..].find('"').expect("heading id end") + id_start;
                let text_start = rest.find('>').expect("heading text") + 1;
                let closing = format!("</{tag}>");
                let text = rest[text_start..]
                    .strip_suffix(&closing)
                    .expect("heading closing tag");
                headings.push((
                    tag.to_string(),
                    rest[id_start..id_end].to_string(),
                    text.to_string(),
                ));
            }
        }
    }
    headings
}

#[test]
fn chapter_epub_preserves_hierarchy_navigation_and_typed_resources() {
    let chapter = fixture_chapter();
    let meta = metadata();
    let theme = Theme::default();
    let resources = mixed_resources();
    let first = emit_chapter_epub(&chapter, &meta, &theme, &resources).unwrap();
    let second = emit_chapter_epub(&chapter, &meta, &theme, &resources).unwrap();
    assert_eq!(first.bytes, second.bytes);
    assert_eq!(first.layout, second.layout);
    assert_eq!(first.layout.edition, EditionKind::Epub3);
    assert_eq!(first.layout.profile, LayoutProfile::Epub);
    assert_eq!(
        first.layout,
        LayoutMap::from_chapter(&chapter, EditionKind::Epub3, &theme, LayoutProfile::Epub)
    );
    assert_eq!(first.layout.nodes.len(), 8);
    assert_eq!(
        first
            .layout
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Figure)
            .count(),
        3
    );
    for node in &first.layout.nodes {
        assert_eq!(node.anchor, format!("EPUB/content.xhtml#{}", node.id));
    }
    let sections = chapter.sections();
    let root_id = sections[0].id().as_str().to_string();
    let child_id = sections[1].id().as_str().to_string();
    let grand_id = sections[2].id().as_str().to_string();
    let mix_id = sections[0].blocks()[0].id().as_str().to_string();
    let bookmark = Bookmark::from_chapter_document(&chapter, &mix_id, "混合文本").unwrap();
    let located = bookmark.resolve(&first.layout).unwrap();
    assert_eq!(located.anchor, format!("EPUB/content.xhtml#{mix_id}"));
    assert_eq!(located.edition, EditionKind::Epub3);

    let entries = parse_zip(&first.bytes);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        vec![
            "mimetype",
            "META-INF/container.xml",
            "EPUB/package.opf",
            "EPUB/nav.xhtml",
            "EPUB/content.xhtml",
            "EPUB/images/images/same.png",
            "EPUB/images/tables/first.jpg",
            "EPUB/images/tables/one.png",
        ]
    );
    for entry in &entries {
        assert_eq!(entry.method, 0, "{}", entry.name);
        assert_eq!(entry.flags, 0, "{}", entry.name);
        assert_eq!(entry.time, 0, "{}", entry.name);
        assert_eq!(entry.date, 0x0021, "{}", entry.name);
        assert_eq!(entry.version_needed, 20, "{}", entry.name);
        assert_eq!(entry.extra_len, 0, "{}", entry.name);
        assert_eq!(entry.comment_len, 0, "{}", entry.name);
        assert_eq!(entry.name_len as usize, entry.name.len());
    }
    let mimetype = entry(&entries, "mimetype");
    assert_eq!(mimetype.local_offset, 0);
    assert_eq!(mimetype.data, b"application/epub+zip");
    assert_eq!(mimetype.crc, 0x2cab_616f);
    assert_eq!(
        entry(&entries, "EPUB/images/images/same.png").data,
        SAME_PNG
    );
    assert_eq!(
        entry(&entries, "EPUB/images/tables/first.jpg").data,
        FIRST_JPEG
    );
    assert_eq!(entry(&entries, "EPUB/images/tables/one.png").data, ONE_PNG);

    let container = entry(&entries, "META-INF/container.xml").text();
    assert_well_formed_xml(&container);
    assert!(container.contains("full-path=\"EPUB/package.opf\""));
    let opf = entry(&entries, "EPUB/package.opf").text();
    assert_well_formed_xml(&opf);
    assert!(
        opf.contains("<dc:identifier id=\"pub-id\">urn:inkfacet:test:chapter-epub</dc:identifier>")
    );
    assert!(opf.contains("<dc:title>InkFacet 章节 EPUB</dc:title>"));
    assert!(opf.contains("<dc:language>zh-CN</dc:language>"));
    assert!(opf.contains("<meta property=\"dcterms:modified\">2026-12-29T00:00:00Z</meta>"));
    assert!(opf.contains(
        "<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\"/>"
    ));
    assert!(!opf.contains("properties=\"mathml\""));
    assert!(
        opf.contains(
            "<item id=\"img-1\" href=\"images/images/same.png\" media-type=\"image/png\"/>"
        )
    );
    assert!(opf.contains(
        "<item id=\"img-2\" href=\"images/tables/first.jpg\" media-type=\"image/jpeg\"/>"
    ));
    assert!(
        opf.contains(
            "<item id=\"img-3\" href=\"images/tables/one.png\" media-type=\"image/png\"/>"
        )
    );
    assert_eq!(opf.matches("<item id=\"img-").count(), 3);
    assert!(opf.contains("<spine>\n    <itemref idref=\"content\"/>\n  </spine>"));

    let nav = entry(&entries, "EPUB/nav.xhtml").text();
    assert_well_formed_xml(&nav);
    assert_eq!(nav.matches("<nav ").count(), 1);
    assert!(nav.contains("<h1>目录</h1>"));
    let sections = chapter.sections();
    let toc = toc_entries(&nav);
    assert_eq!(
        toc,
        sections
            .iter()
            .map(|section| (
                section.id().as_str().to_string(),
                usize::from(section.level()),
                esc(section.title())
            ))
            .collect::<Vec<_>>()
    );
    assert!(nav.contains(&format!(
        "<a href=\"content.xhtml#{}\">{}</a>",
        sections[0].id().as_str(),
        esc(ROOT_TITLE)
    )));
    assert!(!nav.contains("<script>alert(1)</script>"));
    assert!(nav.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!nav.contains("data:"));

    let content = entry(&entries, "EPUB/content.xhtml").text();
    assert_well_formed_xml(&content);
    assert!(!content.contains("data:image"));
    assert!(!content.contains("<script>alert(1)</script>"));
    assert!(content.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    let headings = content_headings(&content);
    assert_eq!(
        headings,
        sections
            .iter()
            .map(|section| (
                format!("h{}", section.level()),
                format!("_if_chapter_heading_{}", section.id().as_str()),
                esc(section.title())
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(content.matches("<section ").count(), 3);
    assert_eq!(content.matches("<figure ").count(), 3);
    assert_eq!(content.matches("<figcaption>").count(), 3);
    for caption in [REPEAT_CAPTION, MIXED_CAPTION, SINGLE_CAPTION] {
        let tag = format!("<figcaption>{}</figcaption>", esc(caption));
        assert_eq!(content.matches(&tag).count(), 1, "{caption}");
    }
    assert_eq!(content.matches("<img ").count(), 5);
    let repeat_alt_1 = format!("alt=\"{} 第 1 片\"", esc(REPEAT_CAPTION));
    let repeat_alt_2 = format!("alt=\"{} 第 2 片\"", esc(REPEAT_CAPTION));
    assert_eq!(content.matches(&repeat_alt_1).count(), 1);
    assert_eq!(content.matches(&repeat_alt_2).count(), 1);
    assert_eq!(content.matches("src=\"images/images/same.png\"").count(), 2);
    assert_eq!(
        content
            .matches(&format!(
                "alt=\"{} 第 1 片\" data-source-path=\"tables/one.png\"",
                esc(MIXED_CAPTION)
            ))
            .count(),
        1
    );
    assert_eq!(
        content
            .matches(&format!(
                "alt=\"{} 第 2 片\" data-source-path=\"tables/first.jpg\"",
                esc(MIXED_CAPTION)
            ))
            .count(),
        1
    );
    assert_eq!(
        content
            .matches(&format!(
                "src=\"images/tables/one.png\" alt=\"{}\" data-source-path=\"tables/one.png\"",
                esc(SINGLE_CAPTION)
            ))
            .count(),
        1
    );
    assert_eq!(content.matches("data-source-kind=\"table\"").count(), 3);
    assert_eq!(content.matches("data-part-count=\"2\"").count(), 2);
    assert_eq!(content.matches("data-part-count=\"1\"").count(), 1);
    assert!(content.contains(&format!(
        "<p id=\"{mix_id}\" data-content-id=\"{mix_id}\">混合文本 &amp; &lt;tag&gt; &quot;引号&quot; &#39;单引号&#39;。<a href=\"#{child_id}\">引用 &amp; &lt;标签&gt;</a>。</p>"
    )));
    for section in sections.iter() {
        assert!(content.contains(&format!(
            "<section id=\"{}\" data-content-id=\"{}\" aria-labelledby=\"_if_chapter_heading_{}\">",
            section.id().as_str(),
            section.id().as_str(),
            section.id().as_str()
        )));
    }
    assert!(
        content.find(&format!("<section id=\"{root_id}\"")).unwrap()
            < content
                .find(&format!("<section id=\"{child_id}\""))
                .unwrap()
    );
    assert!(
        content
            .find(&format!("<section id=\"{child_id}\""))
            .unwrap()
            < content
                .find(&format!("<section id=\"{grand_id}\""))
                .unwrap()
    );
}

#[test]
fn chapter_epub_rejects_bad_metadata_xml_and_resource_sets() {
    let chapter = fixture_chapter();
    let meta = metadata();
    let theme = Theme::default();
    let resources = mixed_resources();

    let mut invalid_meta = metadata();
    invalid_meta.identifier = " ".to_string();
    assert!(matches!(
        emit_chapter_epub(&chapter, &invalid_meta, &theme, &resources),
        Err(EditionError::InvalidMetadata {
            field: "identifier",
            ..
        })
    ));

    let missing = &resources[..2];
    assert_eq!(
        emit_chapter_epub(&chapter, &meta, &theme, missing).unwrap_err(),
        EditionError::MissingResource(ImagePath::new("images/same.png").unwrap())
    );
    let mut extra = resources.clone();
    extra.push(png("images/extra.png", SAME_PNG));
    assert_eq!(
        emit_chapter_epub(&chapter, &meta, &theme, &extra).unwrap_err(),
        EditionError::UnexpectedResource(ImagePath::new("images/extra.png").unwrap())
    );
    let mut duplicate = resources.clone();
    duplicate.push(png("images/same.png", SAME_PNG));
    assert_eq!(
        emit_chapter_epub(&chapter, &meta, &theme, &duplicate).unwrap_err(),
        EditionError::DuplicateResource(ImagePath::new("images/same.png").unwrap())
    );
    let mut conflict = resources.clone();
    conflict.push(png("TABLES/ONE.PNG", ONE_PNG));
    assert!(matches!(
        emit_chapter_epub(&chapter, &meta, &theme, &conflict),
        Err(EditionError::InvalidResource { path, message })
            if path == ImagePath::new("TABLES/ONE.PNG").unwrap()
                && message.contains("case-insensitively")
    ));

    let mut invalid = Fixture::default();
    let root = invalid.section("bad", 1, None, "bad\u{0001}title", |_| Vec::new());
    let chapter = invalid.finish(vec![root]);
    assert_eq!(
        emit_chapter_epub(&chapter, &meta, &theme, &[]).unwrap_err(),
        EditionError::InvalidXml {
            field: "section title"
        }
    );
}

#[test]
fn chapter_epub_emits_mathml_only_when_chapter_math_exists() {
    let meta = metadata();
    let theme = Theme::default();
    let plain = fixture_chapter();
    let plain_edition = emit_chapter_epub(&plain, &meta, &theme, &mixed_resources()).unwrap();
    let plain_entries = parse_zip(&plain_edition.bytes);
    let plain_opf = entry(&plain_entries, "EPUB/package.opf").text();
    let plain_content = entry(&plain_entries, "EPUB/content.xhtml").text();
    assert!(!plain_opf.contains("properties=\"mathml\""));
    assert!(!plain_content.contains("<math "));

    let mut fixture = Fixture::default();
    let root = fixture.section("math", 1, None, "数学 & <节>", |fixture| {
        let paragraph = fixture.paragraph(
            "p-math",
            vec![InlineSpec::Math(
                "x_1".to_string(),
                "x 与 & <二>".to_string(),
                FormulaExpr::Identifier("x".to_string()),
            )],
        );
        vec![ChapterBlock::Paragraph(paragraph)]
    });
    let chapter = fixture.finish(vec![root]);
    let edition = emit_chapter_epub(&chapter, &meta, &theme, &[]).unwrap();
    let entries = parse_zip(&edition.bytes);
    let opf = entry(&entries, "EPUB/package.opf").text();
    let content = entry(&entries, "EPUB/content.xhtml").text();
    assert_well_formed_xml(&content);
    assert!(opf.contains(
        "<item id=\"content\" href=\"content.xhtml\" media-type=\"application/xhtml+xml\" properties=\"mathml\"/>"
    ));
    assert!(content.contains(
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\" aria-label=\"x 与 &amp; &lt;二&gt;\">"
    ));
    assert!(content.contains("<mi>x</mi>"));
}
