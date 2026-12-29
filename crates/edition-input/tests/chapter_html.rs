use inkfacet_content::{ChapterDocument, ChapterNodeKind, Inline, SourceSpan as ContentSourceSpan};
use inkfacet_edition_input::{
    ChapterImportError, DEFAULT_MAX_CHAPTER_IMAGE_REFERENCES, DEFAULT_MAX_CHAPTER_KEY_BYTES,
    DEFAULT_MAX_CHAPTER_PARTS_PER_GROUP, DEFAULT_MAX_HTML_ATTRIBUTE_BYTES,
    DEFAULT_MAX_HTML_ATTRIBUTES_PER_ELEMENT, DEFAULT_MAX_HTML_DEPTH, DEFAULT_MAX_HTML_TEXT_BYTES,
    DEFAULT_MAX_HTML_TOKENS, HtmlError, HtmlErrorKind, HtmlLimitKind, HtmlLimits, InputFormat,
    Limits, LogicalRange, NormalizeErrorKind, SourceSpan, TextSegmentKind, decode, normalize_text,
    parse_chapter, parse_chapter_with_limits,
};

const HTML: &[u8] = include_bytes!("../../../examples/edition/chapter-html/chapter.html");
const JSON: &[u8] = include_bytes!("../../../examples/edition/chapter-html/chapter.json");
const MULTILINE: &[u8] = include_bytes!("../../../examples/edition/chapter-html/multiline.txt");

fn parse_html(html: &str) -> Result<ChapterDocument, HtmlError> {
    match parse_chapter(html.as_bytes(), InputFormat::HtmlFragment) {
        Ok(document) => Ok(document),
        Err(ChapterImportError::Html(error)) => Err(error),
        Err(ChapterImportError::Decode(error)) => panic!("unexpected decode failure: {error:?}"),
    }
}

fn parse_html_ok(html: &str) -> ChapterDocument {
    parse_html(html).unwrap_or_else(|error| panic!("expected valid chapter: {error}\n{html}"))
}

fn parse_html_with_limits(html: &str, limits: &HtmlLimits) -> Result<ChapterDocument, HtmlError> {
    match parse_chapter_with_limits(
        html.as_bytes(),
        InputFormat::HtmlFragment,
        &Limits::default(),
        limits,
    ) {
        Ok(document) => Ok(document),
        Err(ChapterImportError::Html(error)) => Err(error),
        Err(ChapterImportError::Decode(error)) => panic!("unexpected decode failure: {error:?}"),
    }
}

fn html_error(html: &str) -> HtmlError {
    parse_html(html).expect_err("expected chapter HTML rejection")
}

fn assert_kind(html: &str, expected: HtmlErrorKind) -> HtmlError {
    let error = html_error(html);
    assert_eq!(*error.kind(), expected, "error: {error}; input: {html}");
    assert_eq!(
        error.input_span(),
        error.html_span(),
        "HTML fragment has an identity raw map"
    );
    assert!(error.html_span().start() <= error.html_span().end());
    assert!(error.html_span().end() <= html.len());
    error
}

fn slice(html: &str, span: SourceSpan) -> &str {
    &html[span.start()..span.end()]
}

fn assert_span_slice(html: &str, span: SourceSpan, expected: &str) {
    assert_eq!(slice(html, span), expected);
}

fn wrapper(key: &str, level: u8, title: &str, body: &str) -> String {
    format!(
        r#"<div class="ChapterWrap Content" data-id="{key}"><h{level} class="Chapter">{title}</h{level}>{body}</div>"#
    )
}

fn paragraph(key: &str, text: &str) -> String {
    format!(r#"<p id="{key}" anchor="">{text}</p>"#)
}

fn image_wrapper(path: &str) -> String {
    format!(r#"<div data-image="true"><img src="" data-src="{path}" type="table"/></div>"#)
}

fn group_with(key: &str, caption: &str, placeholder: &str, paths: &[&str]) -> String {
    let mut group = format!(
        r#"<div role="section" class="section figure-center" id="{key}" anchor=""><h4 role="figure" class="figure tc">{caption}</h4>{placeholder}"#
    );
    for path in paths {
        group.push_str(&image_wrapper(path));
    }
    group.push_str("</div>");
    group
}

fn group(key: &str, caption: &str, paths: &[&str]) -> String {
    group_with(
        key,
        caption,
        r#"<h4 role="figure" class="figure tc"/>"#,
        paths,
    )
}

fn minimal() -> String {
    wrapper("root", 1, "Title", &paragraph("p", "Hello"))
}

fn json_escape(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_control() => {
                output.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => output.push(character),
        }
    }
    output
}

fn wrap_json(content: &str) -> Vec<u8> {
    format!(
        r#"{{"Code":200,"Error":null,"IsMult":false,"Data":{{"Data":{{"Content":"{}","CataParaCount":0}}}}}}"#,
        json_escape(content)
    )
    .into_bytes()
}

#[test]
fn fixture_carriers_produce_identical_detailed_chapter() {
    let html_doc = parse_chapter(HTML, InputFormat::HtmlFragment).unwrap();
    let json_doc = parse_chapter(JSON, InputFormat::JsonStrict).unwrap();
    let multiline_doc = parse_chapter(MULTILINE, InputFormat::JsonContentNewlines).unwrap();
    assert_eq!(html_doc, json_doc);
    assert_eq!(html_doc, multiline_doc);
    let strict_multiline = parse_chapter(MULTILINE, InputFormat::JsonStrict).unwrap_err();
    let ChapterImportError::Decode(decode_error) = strict_multiline else {
        panic!("strict JSON must reject raw newlines before HTML parsing");
    };
    assert_eq!(
        decode_error.kind(),
        inkfacet_edition_input::ErrorKind::RawNewline
    );

    let source = std::str::from_utf8(HTML).unwrap();
    assert_eq!(source.len(), 5_245);
    assert_eq!(
        html_doc.source_span(),
        ContentSourceSpan::new(0, source.len()).unwrap()
    );

    let expected_sections = [
        ("04", 1, None, "1 量一块圆石板上的弦", 1usize, "s3034"),
        ("12", 2, Some(0), "2 先定两个测点", 5, "s3132"),
        ("02", 2, Some(0), "3 复核半径与跨度", 3, "s3032"),
        ("17", 3, Some(2), "3.1 读出圆上的弧与弦", 6, "s3137"),
        ("031", 3, Some(2), "3.2 记下两次读数", 6, "s303331"),
        ("08", 3, Some(2), "3.3 核对三组表图", 6, "s3038"),
        ("25", 2, Some(0), "4 总结与再量一次", 5, "s3235"),
    ];
    assert_eq!(html_doc.sections().len(), expected_sections.len());
    for (section, (key, level, parent, title, block_count, id)) in
        html_doc.sections().iter().zip(expected_sections)
    {
        assert_eq!(section.key(), key);
        assert_eq!(section.level(), level);
        assert_eq!(section.parent(), parent);
        assert_eq!(section.title(), title);
        assert_eq!(section.blocks().len(), block_count);
        assert_eq!(section.id().as_str(), id);
        assert!(
            slice(
                source,
                SourceSpan::new(section.span().start, section.span().end).unwrap()
            )
            .starts_with(&format!(
                r#"<div class="ChapterWrap Content" data-id="{key}">"#
            ))
        );
        assert!(
            slice(
                source,
                SourceSpan::new(section.span().start, section.span().end).unwrap()
            )
            .ends_with("</div>")
        );
    }

    let nodes: Vec<_> = html_doc.walk().collect();
    assert_eq!(nodes.len(), 39);
    assert_eq!(
        nodes
            .iter()
            .filter(|node| node.kind() == ChapterNodeKind::Section)
            .count(),
        7
    );
    assert_eq!(
        nodes
            .iter()
            .filter(|node| node.kind() == ChapterNodeKind::Paragraph)
            .count(),
        29
    );
    assert_eq!(
        nodes
            .iter()
            .filter(|node| node.kind() == ChapterNodeKind::ImageTable)
            .count(),
        3
    );

    let table_nodes: Vec<_> = nodes
        .iter()
        .filter_map(|node| node.as_image_table())
        .collect();
    let expected_groups = [
        (
            "06",
            "t3036",
            1usize,
            "表 1 测点与弦线",
            vec!["tables/a.png"],
        ),
        (
            "024",
            "t303234",
            5,
            "表 2 上下片的复核图",
            vec!["tables/b1.jpg", "tables/b2.jpg"],
        ),
        ("91", "t3931", 5, "表 3 小图记录", vec!["tables/c.png"]),
    ];
    assert_eq!(table_nodes.len(), expected_groups.len());
    for (table, (key, id, section_index, caption, paths)) in table_nodes.iter().zip(expected_groups)
    {
        assert_eq!(table.key(), key);
        assert_eq!(table.id().as_str(), id);
        assert_eq!(table.caption(), caption);
        assert_eq!(
            table_nodes
                .iter()
                .position(|candidate| std::ptr::eq(*candidate, *table)),
            Some(
                nodes
                    .iter()
                    .filter(|node| node.kind() == ChapterNodeKind::ImageTable)
                    .position(|node| node.as_image_table().unwrap().key() == key)
                    .unwrap()
            )
        );
        let section_for_table = nodes
            .iter()
            .find(|node| node.kind() == ChapterNodeKind::ImageTable && node.key() == key)
            .unwrap();
        assert_eq!(section_for_table.section_index(), section_index);
        let caption_text = format!(r#"<h4 role="figure" class="figure tc">{caption}</h4>"#);
        assert_span_slice(
            source,
            SourceSpan::new(table.caption_span().start, table.caption_span().end).unwrap(),
            &caption_text,
        );
        let actual_paths: Vec<_> = table
            .parts()
            .iter()
            .map(|part| part.path().as_str())
            .collect();
        assert_eq!(actual_paths, paths);
        for part in table.parts() {
            let part_slice = slice(
                source,
                SourceSpan::new(part.span().start, part.span().end).unwrap(),
            );
            assert!(part_slice.starts_with(r#"<div data-image="true"><img "#));
            assert!(part_slice.ends_with("></div>") || part_slice.ends_with("/></div>"));
            assert!(part_slice.contains(&format!(r#"data-src="{}""#, part.path().as_str())));
        }
    }

    let refs: Vec<_> = html_doc.image_references().collect();
    assert_eq!(
        refs.iter()
            .map(|image| (
                image.table_key().to_string(),
                image.ordinal(),
                image.path().as_str().to_string()
            ))
            .collect::<Vec<_>>(),
        vec![
            ("06".to_string(), 1, "tables/a.png".to_string()),
            ("024".to_string(), 1, "tables/b1.jpg".to_string()),
            ("024".to_string(), 2, "tables/b2.jpg".to_string()),
            ("91".to_string(), 1, "tables/c.png".to_string()),
        ]
    );

    let p07 = html_doc.node("p3037").unwrap().as_paragraph().unwrap();
    let p7 = html_doc.node("p37").unwrap().as_paragraph().unwrap();
    assert_ne!(p07.key(), p7.key());
    assert_eq!(p07.key(), "07");
    assert_eq!(p7.key(), "7");
    assert_eq!(
        p07.logical_text().text,
        "河岸上有一块圆石板，板面画了一个圆。我们先在圆上取两个点，再量两点之间那条直弦的长度。这条直弦有多长？我们把查看、读数与复核依次记下。"
    );
    assert_eq!(
        p7.logical_text().text,
        "先在圆石板边上定两个点，点与点之间拉一条细线，线要拉直。"
    );
    let p07_slice = slice(
        source,
        SourceSpan::new(p07.span().start, p07.span().end).unwrap(),
    );
    assert!(p07_slice.starts_with(r#"<p id="07" anchor="">"#));
    assert!(p07_slice.ends_with("</p>"));

    let p41 = html_doc.node("p3431").unwrap().as_paragraph().unwrap();
    assert_eq!(
        p41.logical_text().text,
        "把这次测点画在纸上，得到表 1 的图。图中 chord 是两点之间的弦，span 表示量弦长的位置，写作 弦。"
    );
    let Inline::Text { text, span } = &p41.content()[0] else {
        panic!("paragraph content is plain text");
    };
    assert_eq!(text, &p41.logical_text().text);
    let inner_span = SourceSpan::new(span.start, span.end).unwrap();
    assert_span_slice(
        source,
        inner_span,
        &source[inner_span.start()..inner_span.end()],
    );
    let inner_raw = slice(source, inner_span);
    assert!(inner_raw.contains("写作 &#x5F26;。"));
    assert!(!inner_raw.contains("写作 弦。"));
    let normalized_inner = normalize_text(inner_raw, inner_span.start()).unwrap();
    assert_eq!(normalized_inner.text(), text);
    let entity = normalized_inner
        .segments()
        .iter()
        .find(|segment| segment.kind() == TextSegmentKind::Entity)
        .unwrap();
    assert_eq!(slice(source, entity.html()), "&#x5F26;");
    assert_eq!(
        &normalized_inner.text()[entity.logical().start()..entity.logical().end()],
        "弦"
    );
    assert_eq!(entity.html().len(), 8);
    assert_eq!(entity.logical().len(), 3);

    let p105 = html_doc.node("p313035").unwrap().as_paragraph().unwrap();
    assert_eq!(
        p105.logical_text().text,
        "这一步只记录读数与线的位置，暂不写结论。记录表头写作 \"测点 & 读数\"。"
    );
    assert!(p105.logical_text().text.contains("\"测点 & 读数\""));
    assert!(!p105.logical_text().text.contains("&amp;"));

    let expected_paragraphs = [
        (
            "07",
            "河岸上有一块圆石板，板面画了一个圆。我们先在圆上取两个点，再量两点之间那条直弦的长度。这条直弦有多长？我们把查看、读数与复核依次记下。",
        ),
        (
            "7",
            "先在圆石板边上定两个点，点与点之间拉一条细线，线要拉直。",
        ),
        (
            "13",
            "线头分别靠在两个点的记号旁，不用重拉板，也不挪动点的位置。",
        ),
        ("026", "先记下读数，再复核一次。"),
        (
            "41",
            "把这次测点画在纸上，得到表 1 的图。图中 chord 是两点之间的弦，span 表示量弦长的位置，写作 弦。",
        ),
        ("9", "圆的半径用直尺从中心量到边上，量三次，取相同的读数。"),
        (
            "22",
            "弦的两个端点都在圆上时，半弦、中心到弦的距离与半径互相对应。",
        ),
        (
            "105",
            "这一步只记录读数与线的位置，暂不写结论。记录表头写作 \"测点 & 读数\"。",
        ),
        (
            "011",
            "沿着圆石板边看过去，先找到板面上两处对着的记号，再把细线从第一个点拉到第二个点。",
        ),
        ("14", "细线经过的地方不要偏斜，线要贴着板面。"),
        (
            "30",
            "读尺时让尺边与细线垂直，记下第一个读数与第二个读数，再取它们的差。",
        ),
        (
            "52",
            "检查线的松紧时，可用手按一次，若线偏了就重新拉直再读。",
        ),
        (
            "68",
            "把两次的读数写在一个小表上，标出单位厘米，纸边写上测量时的记号。",
        ),
        (
            "77",
            "重复检查时让两个点不动，只重新读尺，这样能分清是读数有偏，还是点已经挪动。",
        ),
        (
            "008",
            "第一次测量记下 18 厘米，第二次把头一端稍向上挪，记下 16 厘米，两次读数都用同一对点。",
        ),
        ("15", "先记下读数，再复核一次。"),
        (
            "33",
            "把两次结果排在一起，较长的距离对应较平的弦，较短的距离让细线更靠近圆心。",
        ),
        (
            "60",
            "测量记录里同时写上测量时的直尺与细线，若纸片动了，要用小石标定四角。",
        ),
        (
            "72",
            "复核者只核对原始读数，不改写读数，有不同就回到测点重测。",
        ),
        (
            "88",
            "这里的 check 只是检查的记号，不代替说明，也不改变读数。",
        ),
        (
            "10",
            "先把前两节的读数放在一起，核对表 2 的两片图，两片图分别画了上片与下片。",
        ),
        (
            "23",
            "看表时先读标题，再看上片，最后看下片，两片图的比例相同，位置不同，不能只留一片。",
        ),
        (
            "47",
            "表 2 的上片与下片各有不同的角标与色条，依次看，数与记号才对得上。",
        ),
        (
            "65",
            "核对完成后，把小图放到表 3，再在纸边写上\"已复核\"三个字。",
        ),
        (
            "05",
            "把三次记录依次排好，先写测点，再写读数，最后写复核结果。",
        ),
        (
            "16",
            "半径、半弦和中心到弦的距离各有位置，只要有一项缺，就回到原处重测。",
        ),
        ("38", "最后把四片图放到一起，纸上写上标题，方便下次查找。"),
        (
            "59",
            "如果以后换一把尺，要重新核对刻度，旧读数保留原样，不随换尺改动。",
        ),
        ("81", "这段到此为止，下次可以再量新的点与新的弦。"),
    ];
    let actual_paragraphs: Vec<_> = nodes
        .iter()
        .filter_map(|node| node.as_paragraph())
        .map(|paragraph| (paragraph.key(), paragraph.logical_text().text))
        .collect();
    assert_eq!(actual_paragraphs.len(), expected_paragraphs.len());
    for ((key, text), (expected_key, expected_text)) in
        actual_paragraphs.iter().zip(expected_paragraphs)
    {
        assert_eq!(*key, expected_key);
        assert_eq!(text, expected_text);
    }

    let decoded_json = decode(JSON, InputFormat::JsonStrict).unwrap();
    let map_span = SourceSpan::new(span.start, span.end).unwrap();
    let raw_p41_span = decoded_json.source_map().source_span(map_span).unwrap();
    let raw_json = std::str::from_utf8(JSON).unwrap();
    assert_eq!(
        &raw_json[raw_p41_span.start()..raw_p41_span.end()],
        inner_raw
    );
    assert_ne!(raw_p41_span.start(), inner_span.start());
}

#[test]
fn empty_h4_marker_forms_do_not_consume_following_images() {
    let self_closing_placeholder = r#"<h4 role="figure" class="figure tc"/>"#;
    let explicit_empty = r#"<h4 role="figure" class="figure tc"></h4>"#;
    let explicit_whitespace = "<h4 role=\"figure\" class=\"figure tc\"> \n\t </h4>";

    let self_closing_html = wrapper(
        "root",
        1,
        "Title",
        &group_with(
            "t1",
            "Caption",
            self_closing_placeholder,
            &["a.png", "b.png", "c.png"],
        ),
    );
    let explicit_html = wrapper(
        "root",
        1,
        "Title",
        &group_with(
            "t1",
            "Caption",
            explicit_empty,
            &["a.png", "b.png", "c.png"],
        ),
    );
    let whitespace_html = wrapper(
        "root",
        1,
        "Title",
        &group_with(
            "t1",
            "Caption",
            explicit_whitespace,
            &["a.png", "b.png", "c.png"],
        ),
    );

    let docs = [
        parse_html_ok(&self_closing_html),
        parse_html_ok(&explicit_html),
        parse_html_ok(&whitespace_html),
    ];
    let sources = [
        self_closing_html.as_str(),
        explicit_html.as_str(),
        whitespace_html.as_str(),
    ];
    for (doc, source) in docs.iter().zip(sources) {
        let nodes: Vec<_> = doc.walk().collect();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].kind(), ChapterNodeKind::Section);
        assert_eq!(nodes[1].kind(), ChapterNodeKind::ImageTable);
        let table = nodes[1].as_image_table().unwrap();
        assert_eq!(table.key(), "t1");
        assert_eq!(table.caption(), "Caption");
        assert_eq!(
            table
                .parts()
                .iter()
                .map(|part| part.path().as_str())
                .collect::<Vec<_>>(),
            vec!["a.png", "b.png", "c.png"]
        );
        assert!(table.caption_span().start > table.span().start);
        assert!(table.caption_span().end < table.parts()[0].span().start);
        assert!(table.parts()[0].span().end <= table.parts()[1].span().start);
        assert!(table.parts()[1].span().end <= table.parts()[2].span().start);

        let table_slice = slice(
            source,
            SourceSpan::new(table.span().start, table.span().end).unwrap(),
        );
        let expected_marker = match source {
            candidate if candidate == self_closing_html => self_closing_placeholder,
            candidate if candidate == explicit_html => explicit_empty,
            _ => explicit_whitespace,
        };
        assert!(table_slice.contains(expected_marker));
        assert_eq!(table_slice.matches("<h4").count(), 2);
        assert_eq!(table.span().end, source.len() - "</div>".len());
        assert_eq!(doc.source_span().end, source.len());
    }

    // Fixture group "024" keeps both continuation parts in order after its
    // self-closing marker, and a third part appended later does not add a node
    // or a caption.
    let original = parse_chapter(HTML, InputFormat::HtmlFragment).unwrap();
    let original_refs: Vec<_> = original
        .image_references()
        .map(|image| (image.table_key().to_string(), image.ordinal()))
        .collect();
    assert_eq!(
        original_refs
            .iter()
            .filter(|(key, _)| key == "024")
            .collect::<Vec<_>>(),
        vec![&("024".to_string(), 1), &("024".to_string(), 2),]
    );
    let source = std::str::from_utf8(HTML).unwrap();
    let marker = r#"<div data-image="true"><img src="" data-src="tables/b2.jpg" type="table" placement=""/></div>"#;
    assert!(source.contains(marker));
    let continuation = source.replacen(
        marker,
        &format!(r#"{marker}{}"#, image_wrapper("tables/b3.png")),
        1,
    );
    let extended = parse_html_ok(&continuation);
    let extended_nodes: Vec<_> = extended.walk().collect();
    assert_eq!(extended_nodes.len(), 39);
    let extended_refs: Vec<_> = extended.image_references().collect();
    assert_eq!(extended_refs.len(), 5);
    assert_eq!(
        extended_refs
            .iter()
            .filter(|image| image.table_key() == "024")
            .map(|image| (image.ordinal(), image.path().as_str().to_string()))
            .collect::<Vec<_>>(),
        vec![
            (1, "tables/b1.jpg".to_string()),
            (2, "tables/b2.jpg".to_string()),
            (3, "tables/b3.png".to_string()),
        ]
    );

    // Negative marker cases retain exact spans and never treat following
    // images as children of a non-void heading.
    let nonempty_placeholder = format!(
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Caption</h4><h4 role=\"figure\" class=\"figure tc\">late</h4>{}</div>",
        image_wrapper("a.png")
    );
    let html = wrapper("root", 1, "Title", &nonempty_placeholder);
    let error = assert_kind(&html, HtmlErrorKind::NonEmptyPlaceholder);
    assert_span_slice(
        &html,
        error.html_span(),
        r#"<h4 role="figure" class="figure tc">late</h4>"#,
    );

    let nested_image_placeholder = format!(
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Caption</h4><h4 role=\"figure\" class=\"figure tc\">{}</h4>{}</div>",
        image_wrapper("inside.png"),
        image_wrapper("after.png")
    );
    let html = wrapper("root", 1, "Title", &nested_image_placeholder);
    let error = assert_kind(&html, HtmlErrorKind::UnexpectedElement);
    assert_span_slice(&html, error.html_span(), &image_wrapper("inside.png"));

    let caption_self_closed = format!(
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\"/>{}</div>",
        image_wrapper("a.png")
    );
    let html = wrapper("root", 1, "Title", &caption_self_closed);
    let error = assert_kind(&html, HtmlErrorKind::EmptyCaption);
    assert_span_slice(
        &html,
        error.html_span(),
        r#"<h4 role="figure" class="figure tc"/>"#,
    );

    let empty_caption = format!(
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">  </h4><h4 role=\"figure\" class=\"figure tc\"/>{}</div>",
        image_wrapper("a.png")
    );
    let html = wrapper("root", 1, "Title", &empty_caption);
    let error = assert_kind(&html, HtmlErrorKind::EmptyCaption);
    assert_span_slice(
        &html,
        error.html_span(),
        r#"<h4 role="figure" class="figure tc">  </h4>"#,
    );

    let missing_placeholder = wrapper(
        "root",
        1,
        "Title",
        &format!(
            "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Caption</h4>{}</div>",
            image_wrapper("a.png")
        ),
    );
    let error = assert_kind(&missing_placeholder, HtmlErrorKind::MissingPlaceholder);
    assert_span_slice(
        &missing_placeholder,
        error.html_span(),
        &image_wrapper("a.png"),
    );

    let missing_caption = wrapper(
        "root",
        1,
        "Title",
        &format!(
            "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\">{}</div>",
            image_wrapper("a.png")
        ),
    );
    let error = assert_kind(&missing_caption, HtmlErrorKind::MissingCaption);
    assert_span_slice(&missing_caption, error.html_span(), &image_wrapper("a.png"));

    let no_parts = wrapper("root", 1, "Title", &group("t", "Caption", &[]));
    let error = assert_kind(&no_parts, HtmlErrorKind::EmptyImageTable);
    assert_span_slice(&no_parts, error.html_span(), &group("t", "Caption", &[]));
}

#[test]
fn normalize_entities_once_with_variable_length_mapping() {
    let normalized = normalize_text("A&amp;B&#x5F26;&#38;#x5F26;", 0).unwrap();
    assert_eq!(normalized.text(), "A&B弦&#x5F26;");
    assert_eq!(normalized.as_str(), normalized.text());
    assert_eq!(normalized.len(), normalized.text().len());
    assert!(!normalized.is_empty());

    let raw = "A&amp;B&#x5F26;&#38;#x5F26;";
    let segment_repr: Vec<_> = normalized
        .segments()
        .iter()
        .map(|segment| {
            (
                segment.kind(),
                &raw[segment.html().start()..segment.html().end()],
                &normalized.text()[segment.logical().start()..segment.logical().end()],
            )
        })
        .collect();
    assert_eq!(
        segment_repr,
        vec![
            (TextSegmentKind::Literal, "A", "A"),
            (TextSegmentKind::Entity, "&amp;", "&"),
            (TextSegmentKind::Literal, "B", "B"),
            (TextSegmentKind::Entity, "&#x5F26;", "弦"),
            (TextSegmentKind::Entity, "&#38;", "&"),
            (TextSegmentKind::Literal, "#x5F26;", "#x5F26;"),
        ]
    );

    let entity_html = normalized.segments()[3].html();
    assert_eq!(entity_html.len(), 8);
    let entity_logical = normalized.segments()[3].logical();
    assert_eq!(entity_logical.len(), 3);
    assert_eq!(
        normalized.logical_range_for_html(entity_html),
        Some(entity_logical)
    );
    assert_eq!(
        normalized.html_span_for_logical(entity_logical),
        Some(entity_html)
    );
    assert_eq!(
        normalized.logical_range_for_html(SourceSpan::new(6, 15).unwrap()),
        Some(LogicalRange::new(2, 6).unwrap())
    );
    assert_eq!(
        normalized.logical_range_for_html(SourceSpan::new(7, 10).unwrap()),
        None
    );
    assert_eq!(
        normalized.logical_range_for_html(SourceSpan::new(0, 1).unwrap()),
        Some(LogicalRange::new(0, 1).unwrap())
    );
    assert_eq!(
        normalized.html_span_for_logical(LogicalRange::new(0, 1).unwrap()),
        Some(SourceSpan::new(0, 1).unwrap())
    );
    assert_eq!(
        normalized.html_span_for_logical(LogicalRange::new(3, 4).unwrap()),
        None
    );
    assert_eq!(
        normalized.logical_range_for_html(SourceSpan::new(0, 0).unwrap()),
        None
    );
    assert_eq!(normalize_text("", 5).unwrap().segments().len(), 0);

    let shifted = normalize_text("x&amp;y", 20).unwrap();
    assert_eq!(shifted.text(), "x&y");
    assert_eq!(
        shifted.segments()[0].html(),
        SourceSpan::new(20, 21).unwrap()
    );
    assert_eq!(
        shifted.segments()[1].html(),
        SourceSpan::new(21, 26).unwrap()
    );
    assert_eq!(
        shifted.segments()[2].html(),
        SourceSpan::new(26, 27).unwrap()
    );

    let all_named = normalize_text("&lt;&gt;&quot;&apos;&amp;&#65;&#x41;&#X1F600;", 0).unwrap();
    assert_eq!(all_named.text(), "<>\"'&AA😀");
}

#[test]
fn normalization_rejects_bad_references_controls_and_overflow() {
    let cases = [
        ("&amp", NormalizeErrorKind::UnclosedEntity, "&amp"),
        ("ok&nbsp;", NormalizeErrorKind::UnknownNamedEntity, "&nbsp;"),
        ("&AMP;", NormalizeErrorKind::UnknownNamedEntity, "&AMP;"),
        ("&;", NormalizeErrorKind::EmptyEntity, "&;"),
        ("&#;", NormalizeErrorKind::InvalidNumericEntity, "&#;"),
        ("&#x;", NormalizeErrorKind::InvalidNumericEntity, "&#x;"),
        ("&#xZZ;", NormalizeErrorKind::InvalidNumericEntity, "&#xZZ;"),
        ("&#12x;", NormalizeErrorKind::InvalidNumericEntity, "&#12x;"),
        (
            "&#999999999999999999999;",
            NormalizeErrorKind::InvalidNumericEntity,
            "&#999999999999999999999;",
        ),
        (
            "&#x110000;",
            NormalizeErrorKind::InvalidCodePoint,
            "&#x110000;",
        ),
        ("&#0;", NormalizeErrorKind::InvalidCodePoint, "&#0;"),
        ("&#xD800;", NormalizeErrorKind::InvalidCodePoint, "&#xD800;"),
        ("&#31;", NormalizeErrorKind::InvalidCodePoint, "&#31;"),
        ("a\u{0}b", NormalizeErrorKind::RawControlCharacter, "\u{0}"),
        (
            "a\u{7f}b",
            NormalizeErrorKind::RawControlCharacter,
            "\u{7f}",
        ),
        (
            "a\u{85}b",
            NormalizeErrorKind::RawControlCharacter,
            "\u{85}",
        ),
    ];
    for (raw, expected_kind, expected_slice) in cases {
        let error = normalize_text(raw, 3).unwrap_err();
        assert_eq!(error.kind(), expected_kind, "input: {raw:?}");
        let raw_slice = &raw[error.span().start() - 3..error.span().end() - 3];
        assert_eq!(raw_slice, expected_slice, "input: {raw:?}");
    }
    let overflow = normalize_text("x", usize::MAX).unwrap_err();
    assert_eq!(overflow.kind(), NormalizeErrorKind::SpanOverflow);
    assert_eq!(
        overflow.span(),
        SourceSpan::new(usize::MAX, usize::MAX).unwrap()
    );
}

#[test]
fn section_hierarchy_keys_and_heading_attributes_are_strict() {
    // Class token order and attribute order are not significant, and raw keys
    // keep leading zeros.
    let reordered = format!(
        r#"<div data-id="04" class="Content ChapterWrap"><h1 class=" Chapter ">First</h1>{}</div><div class="ChapterWrap  Content" data-id="031"><h2 class="Chapter">Second</h2>{}</div>"#,
        paragraph("07", "one"),
        paragraph("7", "two")
    );
    let doc = parse_html_ok(&reordered);
    assert_eq!(doc.sections().len(), 2);
    assert_eq!(doc.sections()[0].level(), 1);
    assert_eq!(doc.sections()[1].level(), 2);
    assert_eq!(doc.sections()[1].parent(), Some(0));
    assert_eq!(doc.sections()[1].key(), "031");
    assert_eq!(doc.node("p3037").unwrap().key(), "07");
    assert_eq!(doc.node("p37").unwrap().key(), "7");
    assert_eq!(doc.section_by_key("04").unwrap().id().as_str(), "s3034");

    // A section key and a block key may share the same raw key because their
    // content ID prefixes differ.
    let same_raw_key = wrapper("k", 1, "First", &paragraph("k", "body"));
    let doc = parse_html_ok(&same_raw_key);
    assert!(doc.node("s6b").is_some());
    assert!(doc.node("p6b").is_some());

    let first_h2 = wrapper("root", 2, "Title", "");
    let error = assert_kind(&first_h2, HtmlErrorKind::FirstSectionNotLevelOne);
    assert_span_slice(
        &first_h2,
        error.html_span(),
        r#"<h2 class="Chapter">Title</h2>"#,
    );

    let two_roots = format!(
        "{}{}",
        wrapper("a", 1, "One", ""),
        wrapper("b", 1, "Two", "")
    );
    let error = assert_kind(&two_roots, HtmlErrorKind::MultipleMainHeadings);
    assert_span_slice(
        &two_roots,
        error.html_span(),
        r#"<h1 class="Chapter">Two</h1>"#,
    );

    let skipped = format!(
        "{}{}",
        wrapper("a", 1, "One", ""),
        wrapper("b", 3, "Three", "")
    );
    let error = assert_kind(&skipped, HtmlErrorKind::SkippedHeadingLevel);
    assert_span_slice(
        &skipped,
        error.html_span(),
        r#"<h3 class="Chapter">Three</h3>"#,
    );

    let duplicate_sections = format!(
        "{}{}",
        wrapper("same", 1, "One", ""),
        wrapper("same", 2, "Two", "")
    );
    let error = assert_kind(&duplicate_sections, HtmlErrorKind::DuplicateKey);
    assert_span_slice(&duplicate_sections, error.html_span(), "same");

    let duplicate_paragraphs = wrapper(
        "root",
        1,
        "Title",
        &format!("{}{}", paragraph("dup", "one"), paragraph("dup", "two")),
    );
    let error = assert_kind(&duplicate_paragraphs, HtmlErrorKind::DuplicateKey);
    assert_span_slice(&duplicate_paragraphs, error.html_span(), "dup");

    let duplicate_across_blocks = wrapper(
        "root",
        1,
        "Title",
        &format!(
            "{}{}",
            paragraph("shared", "one"),
            group("shared", "Caption", &["a.png"])
        ),
    );
    let error = assert_kind(&duplicate_across_blocks, HtmlErrorKind::DuplicateKey);
    assert_span_slice(&duplicate_across_blocks, error.html_span(), "shared");

    let empty_section_key = wrapper("", 1, "Title", "");
    let error = assert_kind(&empty_section_key, HtmlErrorKind::InvalidKey);
    assert_span_slice(&empty_section_key, error.html_span(), r#"data-id="""#);

    let empty_block_key = wrapper("root", 1, "Title", &paragraph("", "body"));
    let error = assert_kind(&empty_block_key, HtmlErrorKind::InvalidKey);
    assert_span_slice(&empty_block_key, error.html_span(), r#"id="""#);

    let no_heading = r#"<div class="ChapterWrap Content" data-id="root"></div>"#;
    let error = assert_kind(no_heading, HtmlErrorKind::MissingSectionHeading);
    assert_span_slice(no_heading, error.html_span(), no_heading);

    let block_before_heading = format!(
        r#"<div class="ChapterWrap Content" data-id="root">{}<h1 class="Chapter">Title</h1></div>"#,
        paragraph("p", "body")
    );
    let error = assert_kind(&block_before_heading, HtmlErrorKind::MissingSectionHeading);
    assert_span_slice(
        &block_before_heading,
        error.html_span(),
        &paragraph("p", "body"),
    );

    let second_heading = wrapper(
        "root",
        1,
        "Title",
        &format!(
            r#"<h2 class="Chapter">Again</h2>{}"#,
            paragraph("p", "body")
        ),
    );
    let error = assert_kind(&second_heading, HtmlErrorKind::UnexpectedElement);
    assert_span_slice(
        &second_heading,
        error.html_span(),
        r#"<h2 class="Chapter">Again</h2>"#,
    );

    let empty_title = wrapper("root", 1, "  \n", "");
    let error = assert_kind(&empty_title, HtmlErrorKind::EmptyTitle);
    assert_span_slice(
        &empty_title,
        error.html_span(),
        "<h1 class=\"Chapter\">  \n</h1>",
    );

    for (html, expected_kind, expected_slice) in [
        (
            r#"<div class="ChapterWrap" data-id="root"><h1 class="Chapter">T</h1></div>"#,
            HtmlErrorKind::InvalidAttributeValue,
            r#"class="ChapterWrap""#,
        ),
        (
            r#"<div class="ChapterWrap Content Extra" data-id="root"><h1 class="Chapter">T</h1></div>"#,
            HtmlErrorKind::InvalidAttributeValue,
            r#"class="ChapterWrap Content Extra""#,
        ),
        (
            r#"<div class="ChapterWrap ChapterWrap" data-id="root"><h1 class="Chapter">T</h1></div>"#,
            HtmlErrorKind::InvalidAttributeValue,
            r#"class="ChapterWrap ChapterWrap""#,
        ),
        (
            r#"<div class="ChapterWrap Content" data-id="root"><h1 class="Other">T</h1></div>"#,
            HtmlErrorKind::InvalidAttributeValue,
            r#"class="Other""#,
        ),
        (
            r#"<div class="ChapterWrap Content" data-id="root"><h1>T</h1></div>"#,
            HtmlErrorKind::MissingAttribute,
            r#"<h1>"#,
        ),
        (
            r#"<div class="ChapterWrap Content"><h1 class="Chapter">T</h1></div>"#,
            HtmlErrorKind::MissingAttribute,
            r#"<div class="ChapterWrap Content">"#,
        ),
        (
            r#"<div class="ChapterWrap Content" data-id="root" anchor=""><h1 class="Chapter">T</h1></div>"#,
            HtmlErrorKind::UnexpectedAttribute,
            r#"anchor="""#,
        ),
        (
            r#"<div class="ChapterWrap Content" data-id="root"/>"#,
            HtmlErrorKind::InvalidSelfClosing,
            r#"<div class="ChapterWrap Content" data-id="root"/>"#,
        ),
    ] {
        let error = assert_kind(html, expected_kind);
        assert_span_slice(html, error.html_span(), expected_slice);
    }

    let root_and_child = format!(
        "{}{}",
        wrapper("root", 1, "T", ""),
        wrapper("child", 2, "T2", "")
    );
    assert!(parse_html(&root_and_child).is_ok());

    let duplicate_section_second = format!(
        "{}{}",
        wrapper("root", 1, "T", ""),
        wrapper("root", 2, "T2", "")
    );
    let error = assert_kind(&duplicate_section_second, HtmlErrorKind::DuplicateKey);
    assert_span_slice(&duplicate_section_second, error.html_span(), "root");
}

#[test]
fn paragraphs_preserve_text_and_validate_attributes() {
    let text = "中 文   space\t&#x5F26; &amp; $100 #tag &lt;b&gt;literal?&#x3C;b&#x3E;";
    let body = format!(r#"<p id="007" anchor="">{text}</p>"#);
    let html = wrapper("root", 1, "T", &body);
    let doc = parse_html_ok(&html);
    let paragraph_node = doc.node("p303037").unwrap().as_paragraph().unwrap();
    assert_eq!(paragraph_node.key(), "007");
    assert_eq!(
        paragraph_node.logical_text().text,
        "中 文   space\t弦 & $100 #tag <b>literal?<b>"
    );
    let Inline::Text {
        text: inline_text, ..
    } = &paragraph_node.content()[0]
    else {
        panic!("plain text inline expected");
    };
    assert_eq!(inline_text, &paragraph_node.logical_text().text);

    // Chinese and ASCII spaces inside a paragraph are kept exactly.
    let spaces = wrapper("root", 1, "T", &paragraph("p", "甲 乙 A  B"));
    let doc = parse_html_ok(&spaces);
    assert_eq!(
        doc.node("p70")
            .unwrap()
            .as_paragraph()
            .unwrap()
            .logical_text()
            .text,
        "甲 乙 A  B"
    );

    let missing_anchor = wrapper("root", 1, "T", r#"<p id="p">x</p>"#);
    let error = assert_kind(&missing_anchor, HtmlErrorKind::MissingAttribute);
    assert_span_slice(&missing_anchor, error.html_span(), r#"<p id="p">"#);

    let nonempty_anchor = wrapper("root", 1, "T", r#"<p id="p" anchor="x">x</p>"#);
    let error = assert_kind(&nonempty_anchor, HtmlErrorKind::InvalidAttributeValue);
    assert_span_slice(&nonempty_anchor, error.html_span(), r#"anchor="x""#);

    let missing_id = wrapper("root", 1, "T", r#"<p anchor="">x</p>"#);
    let error = assert_kind(&missing_id, HtmlErrorKind::MissingAttribute);
    assert_span_slice(&missing_id, error.html_span(), r#"<p anchor="">"#);

    let extra_attr = wrapper("root", 1, "T", r#"<p id="p" anchor="" role="x">x</p>"#);
    let error = assert_kind(&extra_attr, HtmlErrorKind::UnexpectedAttribute);
    assert_span_slice(&extra_attr, error.html_span(), r#"role="x""#);

    let empty_paragraph = wrapper("root", 1, "T", "<p id=\"p\" anchor=\"\"> \n\t </p>");
    let error = assert_kind(&empty_paragraph, HtmlErrorKind::EmptyParagraph);
    assert!(slice(&empty_paragraph, error.html_span()).starts_with(r#"<p id="p" anchor="">"#));

    let entity_error = wrapper("root", 1, "T", &paragraph("p", "before &nbsp; after"));
    let error = assert_kind(
        &entity_error,
        HtmlErrorKind::Entity(NormalizeErrorKind::UnknownNamedEntity),
    );
    assert_span_slice(&entity_error, error.html_span(), "&nbsp;");

    let self_closing_p = wrapper("root", 1, "T", r#"<p id="p" anchor=""/>"#);
    let error = assert_kind(&self_closing_p, HtmlErrorKind::InvalidSelfClosing);
    assert_span_slice(
        &self_closing_p,
        error.html_span(),
        r#"<p id="p" anchor=""/>"#,
    );

    let nested_element = wrapper(
        "root",
        1,
        "T",
        r#"<p id="p" anchor="">a<span>b</span>c</p>"#,
    );
    let error = assert_kind(&nested_element, HtmlErrorKind::UnknownElement);
    assert_span_slice(&nested_element, error.html_span(), "<span>");

    let whitespace_between_blocks = wrapper(
        "root",
        1,
        "T",
        &format!(
            " \n {} \t {} \n",
            paragraph("a", "one"),
            paragraph("b", "two")
        ),
    );
    let doc = parse_html_ok(&whitespace_between_blocks);
    assert_eq!(doc.sections()[0].blocks().len(), 2);
}

#[test]
fn image_sources_optional_attributes_and_orphan_errors_are_bounded() {
    let base = |img_attrs: &str| {
        wrapper(
            "root",
            1,
            "T",
            &format!(
                "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"true\"><img {img_attrs}/></div></div>"
            ),
        )
    };

    for (attrs, expected_path) in [
        (r#"src="" data-src="a.png" type="table""#, "a.png"),
        (r#"src="b.png" data-src="" type="table""#, "b.png"),
        (
            r#"src="same.png" data-src="same.png" type="table""#,
            "same.png",
        ),
        (
            r#"src="" data-src="c.png" type="table" display="" placement="" class="ignored""#,
            "",
        ),
    ] {
        if expected_path.is_empty() {
            let html = base(attrs);
            let error = assert_kind(&html, HtmlErrorKind::UnexpectedAttribute);
            assert_span_slice(&html, error.html_span(), r#"class="ignored""#);
            continue;
        }
        let html = base(attrs);
        let doc = parse_html_ok(&html);
        let table = doc.walk().find_map(|node| node.as_image_table()).unwrap();
        assert_eq!(table.parts()[0].path().as_str(), expected_path);
    }

    let optional_empty = base(r#"src="" data-src="a.png" type="table" display="" placement="""#);
    assert!(parse_html(&optional_empty).is_ok());

    let both_empty = base(r#"src="" data-src="" type="table""#);
    let error = assert_kind(&both_empty, HtmlErrorKind::EmptyImageSource);
    assert!(slice(&both_empty, error.html_span()).contains(r#"src="""#));
    assert!(slice(&both_empty, error.html_span()).contains(r#"data-src="""#));

    let conflict = base(r#"src="a.png" data-src="b.png" type="table""#);
    let error = assert_kind(&conflict, HtmlErrorKind::ConflictingImageSource);
    assert!(slice(&conflict, error.html_span()).contains(r#"src="a.png""#));
    assert!(slice(&conflict, error.html_span()).contains(r#"data-src="b.png""#));

    for (attrs, expected_slice) in [
        (
            r#"src="a.png" data-src="a.png" type="table" display="wide""#,
            r#"display="wide""#,
        ),
        (
            r#"src="a.png" data-src="a.png" type="table" placement="top""#,
            r#"placement="top""#,
        ),
        (
            r#"src="a.png" data-src="a.png" type="figure""#,
            r#"type="figure""#,
        ),
        (
            r#"src="a.png" type="table""#,
            r#"<img src="a.png" type="table"/>"#,
        ),
        (
            r#"data-src="a.png" type="table""#,
            r#"<img data-src="a.png" type="table"/>"#,
        ),
        (
            r##"src="a.png" data-src="a.png""##,
            r#"<img src="a.png" data-src="a.png"/>"#,
        ),
        (
            r#"src="a.png" data-src="a.png" type="table" extra="x""#,
            r#"extra="x""#,
        ),
    ] {
        let html = base(attrs);
        let expected_kind = match attrs {
            value if value.contains("display=") || value.contains("placement=") => {
                HtmlErrorKind::NonEmptyOptionalAttribute
            }
            value if value.contains("type=\"figure\"") => HtmlErrorKind::InvalidAttributeValue,
            value if value.contains("extra=") => HtmlErrorKind::UnknownAttribute,
            _ => HtmlErrorKind::MissingAttribute,
        };
        let error = assert_kind(&html, expected_kind);
        assert_span_slice(&html, error.html_span(), expected_slice);
    }

    for path in [
        "../secret.png",
        "/abs.png",
        "tables//a.png",
        "tables/a.png/",
        "tables/.hidden.png",
        "https://example.com/a.png",
        "a\\b.png",
        "a b.png",
    ] {
        let html = base(&format!(r#"src="" data-src="{path}" type="table""#));
        let error = assert_kind(&html, HtmlErrorKind::InvalidImagePath);
        assert_eq!(
            slice(&html, error.html_span()),
            format!(r#"data-src="{path}""#)
        );
    }

    let wrong_marker = wrapper(
        "root",
        1,
        "T",
        &format!(
            "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"false\">{}</div></div>",
            r#"<img src="" data-src="a.png" type="table"/>"#
        ),
    );
    let error = assert_kind(&wrong_marker, HtmlErrorKind::InvalidAttributeValue);
    assert_span_slice(&wrong_marker, error.html_span(), r#"data-image="false""#);

    let wrapper_missing_img = wrapper(
        "root",
        1,
        "T",
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"true\"></div></div>",
    );
    let error = assert_kind(&wrapper_missing_img, HtmlErrorKind::MissingImage);
    assert_span_slice(
        &wrapper_missing_img,
        error.html_span(),
        r#"<div data-image="true"></div>"#,
    );

    let two_images = wrapper(
        "root",
        1,
        "T",
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"true\"><img src=\"\" data-src=\"a.png\" type=\"table\"/><img src=\"\" data-src=\"b.png\" type=\"table\"/></div></div>",
    );
    let error = assert_kind(&two_images, HtmlErrorKind::UnexpectedElement);
    assert_span_slice(
        &two_images,
        error.html_span(),
        r#"<img src="" data-src="b.png" type="table"/>"#,
    );

    let nonempty_wrapper_text = wrapper(
        "root",
        1,
        "T",
        &format!(
            "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"true\">text{}</div></div>",
            r#"<img src="" data-src="a.png" type="table"/>"#
        ),
    );
    let error = assert_kind(&nonempty_wrapper_text, HtmlErrorKind::UnexpectedText);
    assert_span_slice(&nonempty_wrapper_text, error.html_span(), "text");

    let orphan_group_img = wrapper(
        "root",
        1,
        "T",
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><img src=\"\" data-src=\"a.png\" type=\"table\"/></div>",
    );
    let error = assert_kind(&orphan_group_img, HtmlErrorKind::OrphanImage);
    assert_span_slice(
        &orphan_group_img,
        error.html_span(),
        r#"<img src="" data-src="a.png" type="table"/>"#,
    );

    let orphan_wrapper_img = wrapper(
        "root",
        1,
        "T",
        r#"<img src="" data-src="a.png" type="table"/>"#,
    );
    let error = assert_kind(&orphan_wrapper_img, HtmlErrorKind::OrphanImage);
    assert_span_slice(
        &orphan_wrapper_img,
        error.html_span(),
        r#"<img src="" data-src="a.png" type="table"/>"#,
    );

    let orphan_paragraph_img = wrapper(
        "root",
        1,
        "T",
        r#"<p id="p" anchor="">x<img src="" data-src="a.png" type="table"/></p>"#,
    );
    let error = assert_kind(&orphan_paragraph_img, HtmlErrorKind::OrphanImage);
    assert_span_slice(
        &orphan_paragraph_img,
        error.html_span(),
        r#"<img src="" data-src="a.png" type="table"/>"#,
    );

    let orphan_caption_img = wrapper(
        "root",
        1,
        "T",
        r#"<div role="section" class="section figure-center" id="t" anchor=""><h4 role="figure" class="figure tc">Cap<img src="" data-src="a.png" type="table"/></h4><h4 role="figure" class="figure tc"/><div data-image="true"><img src="" data-src="a.png" type="table"/></div></div>"#,
    );
    let error = assert_kind(&orphan_caption_img, HtmlErrorKind::OrphanImage);
    assert_span_slice(
        &orphan_caption_img,
        error.html_span(),
        r#"<img src="" data-src="a.png" type="table"/>"#,
    );

    let self_closing_image_wrapper = wrapper(
        "root",
        1,
        "T",
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"true\"/></div>",
    );
    let error = assert_kind(
        &self_closing_image_wrapper,
        HtmlErrorKind::InvalidSelfClosing,
    );
    assert_span_slice(
        &self_closing_image_wrapper,
        error.html_span(),
        r#"<div data-image="true"/>"#,
    );

    let bad_group_attrs = [
        (
            "<div class=\"section figure-center\" id=\"t\" anchor=\"\">",
            HtmlErrorKind::MissingAttribute,
            "<div class=\"section figure-center\" id=\"t\" anchor=\"\">",
        ),
        (
            "<div role=\"figure\" class=\"section figure-center\" id=\"t\" anchor=\"\">",
            HtmlErrorKind::InvalidAttributeValue,
            "role=\"figure\"",
        ),
        (
            "<div role=\"section\" class=\"section\" id=\"t\" anchor=\"\">",
            HtmlErrorKind::InvalidAttributeValue,
            "class=\"section\"",
        ),
        (
            "<div role=\"section\" class=\"section figure-center\" id=\"t\">",
            HtmlErrorKind::MissingAttribute,
            "<div role=\"section\" class=\"section figure-center\" id=\"t\">",
        ),
        (
            "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"x\">",
            HtmlErrorKind::InvalidAttributeValue,
            "anchor=\"x\"",
        ),
    ];
    for (open, expected_kind, expected_slice) in bad_group_attrs {
        let html = wrapper(
            "root",
            1,
            "T",
            &format!(
                "{open}<h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/>{}</div>",
                image_wrapper("a.png")
            ),
        );
        let error = assert_kind(&html, expected_kind);
        assert_span_slice(&html, error.html_span(), expected_slice);
    }

    let bad_h4_attrs = [
        (
            "<h4 role=\"figure\" class=\"figure\">Cap</h4>",
            HtmlErrorKind::InvalidAttributeValue,
            "class=\"figure\"",
        ),
        (
            "<h4 class=\"figure tc\">Cap</h4>",
            HtmlErrorKind::MissingAttribute,
            "<h4 class=\"figure tc\">",
        ),
        (
            "<h4 role=\"wrong\" class=\"figure tc\">Cap</h4>",
            HtmlErrorKind::InvalidAttributeValue,
            "role=\"wrong\"",
        ),
    ];
    for (caption_open, expected_kind, expected_slice) in bad_h4_attrs {
        let html = wrapper(
            "root",
            1,
            "T",
            &format!(
                "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\">{caption_open}<h4 role=\"figure\" class=\"figure tc\"/>{}</div>",
                image_wrapper("a.png")
            ),
        );
        let error = assert_kind(&html, expected_kind);
        assert_span_slice(&html, error.html_span(), expected_slice);
    }
}

#[test]
fn unsafe_markup_attributes_nesting_and_locations_are_rejected() {
    for (markup, expected_kind, expected_slice) in [
        (
            "<!-- comment -->",
            HtmlErrorKind::UnsupportedMarkup,
            "<!-- comment -->",
        ),
        (
            "<!DOCTYPE html>",
            HtmlErrorKind::UnsupportedMarkup,
            "<!DOCTYPE html>",
        ),
        (
            "<?xml version=\"1.0\"?>",
            HtmlErrorKind::UnsupportedMarkup,
            "<?xml version=\"1.0\"?>",
        ),
        (
            "<![CDATA[text]]>",
            HtmlErrorKind::UnsupportedMarkup,
            "<![CDATA[text]]>",
        ),
    ] {
        let html = format!("{markup}{}", minimal());
        let error = assert_kind(&html, expected_kind);
        assert_span_slice(&html, error.html_span(), expected_slice);
    }

    for (tag, body) in [
        ("script", "alert(1)"),
        ("style", "body { color: red }"),
        ("iframe", "x"),
        ("object", "x"),
        ("embed", ""),
    ] {
        let html = wrapper("root", 1, "T", &format!("<{tag}>{body}</{tag}>"));
        let error = assert_kind(&html, HtmlErrorKind::ActiveMarkup);
        assert!(slice(&html, error.html_span()).starts_with(&format!("<{tag}>")));
    }

    let uppercase_script = wrapper("root", 1, "T", "<SCRIPT>alert(1)</SCRIPT>");
    let error = assert_kind(&uppercase_script, HtmlErrorKind::ActiveMarkup);
    assert_span_slice(&uppercase_script, error.html_span(), "<SCRIPT>");

    for tag in ["section", "span", "video", "audio"] {
        let html = wrapper("root", 1, "T", &format!("<{tag}></{tag}>"));
        let error = assert_kind(&html, HtmlErrorKind::UnknownElement);
        assert!(slice(&html, error.html_span()).starts_with(&format!("<{tag}>")));
    }

    let style_attr = wrapper(
        "root",
        1,
        "T",
        r#"<p id="p" anchor="" style="color:red">x</p>"#,
    );
    let error = assert_kind(&style_attr, HtmlErrorKind::StyleAttribute);
    assert_span_slice(&style_attr, error.html_span(), r#"style="color:red""#);

    let event_attr = wrapper(
        "root",
        1,
        "T",
        r#"<p id="p" anchor="" onclick="run()">x</p>"#,
    );
    let error = assert_kind(&event_attr, HtmlErrorKind::EventAttribute);
    assert_span_slice(&event_attr, error.html_span(), r#"onclick="run()""#);

    let mixed_case_event = wrapper(
        "root",
        1,
        "T",
        r#"<p id="p" anchor="" onClick="run()">x</p>"#,
    );
    assert_kind(&mixed_case_event, HtmlErrorKind::EventAttribute);

    let external_img = wrapper(
        "root",
        1,
        "T",
        "<div role=\"section\" class=\"section figure-center\" id=\"t\" anchor=\"\"><h4 role=\"figure\" class=\"figure tc\">Cap</h4><h4 role=\"figure\" class=\"figure tc\"/><div data-image=\"true\"><img src=\"\" data-src=\"a.png\" type=\"table\" href=\"https://example.com\"/></div></div>",
    );
    let error = assert_kind(&external_img, HtmlErrorKind::ExternalLinkAttribute);
    assert_span_slice(
        &external_img,
        error.html_span(),
        r#"href="https://example.com""#,
    );

    let external_link = wrapper("root", 1, "T", r#"<a href="https://example.com">x</a>"#);
    let error = assert_kind(&external_link, HtmlErrorKind::ExternalLinkAttribute);
    assert_span_slice(
        &external_link,
        error.html_span(),
        r#"href="https://example.com""#,
    );

    let unknown_attr = wrapper("root", 1, "T", r#"<p id="p" anchor="" title="x">x</p>"#);
    let error = assert_kind(&unknown_attr, HtmlErrorKind::UnknownAttribute);
    assert_span_slice(&unknown_attr, error.html_span(), r#"title="x""#);

    let duplicate_attr = wrapper("root", 1, "T", r#"<p id="p" id="q" anchor="">x</p>"#);
    let error = assert_kind(&duplicate_attr, HtmlErrorKind::DuplicateAttribute);
    assert_span_slice(&duplicate_attr, error.html_span(), r#"id="q""#);

    let mismatched = wrapper("root", 1, "T", r#"<p id="p" anchor="">x</div>"#);
    let error = assert_kind(&mismatched, HtmlErrorKind::MismatchedClosingTag);
    assert_span_slice(&mismatched, error.html_span(), "</div>");

    let stray_close = format!("{}</div>", minimal());
    let error = assert_kind(&stray_close, HtmlErrorKind::UnexpectedClosingTag);
    assert_span_slice(&stray_close, error.html_span(), "</div>");

    let unclosed_paragraph = r#"<div class="ChapterWrap Content" data-id="root"><h1 class="Chapter">T</h1><p id="p" anchor="">x"#;
    let error = assert_kind(unclosed_paragraph, HtmlErrorKind::UnclosedElement);
    assert_span_slice(
        unclosed_paragraph,
        error.html_span(),
        r#"<p id="p" anchor="">"#,
    );

    let unclosed_wrapper =
        r#"<div class="ChapterWrap Content" data-id="root"><h1 class="Chapter">T</h1>"#;
    let error = assert_kind(unclosed_wrapper, HtmlErrorKind::UnclosedElement);
    assert_span_slice(
        unclosed_wrapper,
        error.html_span(),
        r#"<div class="ChapterWrap Content" data-id="root">"#,
    );

    let root_text = format!(" prefix {}", minimal());
    let error = assert_kind(&root_text, HtmlErrorKind::UnexpectedText);
    assert_span_slice(&root_text, error.html_span(), " prefix ");

    let wrapper_text = wrapper("root", 1, "T", "stray");
    let error = assert_kind(&wrapper_text, HtmlErrorKind::UnexpectedText);
    assert_span_slice(&wrapper_text, error.html_span(), "stray");

    let root_heading = r#"<h1 class="Chapter">T</h1>"#;
    let error = assert_kind(root_heading, HtmlErrorKind::UnexpectedElement);
    assert_span_slice(root_heading, error.html_span(), root_heading);

    let whitespace_only = " \n\t ";
    let error = assert_kind(whitespace_only, HtmlErrorKind::EmptyDocument);
    assert_eq!(error.html_span(), SourceSpan::new(0, 0).unwrap());
    assert_eq!(error.input_span(), SourceSpan::new(0, 0).unwrap());

    let nested_wrapper = wrapper("root", 1, "T", &wrapper("inner", 2, "Inner", ""));
    let error = assert_kind(&nested_wrapper, HtmlErrorKind::UnexpectedElement);
    assert_span_slice(
        &nested_wrapper,
        error.html_span(),
        &wrapper("inner", 2, "Inner", ""),
    );

    let no_heading_inside = wrapper(
        "root",
        1,
        "T",
        "<div class=\"ChapterWrap Content\" data-id=\"inner\"></div>",
    );
    assert!(parse_html(&no_heading_inside).is_err());

    let unknown_div_block = wrapper("root", 1, "T", r#"<div class="other">x</div>"#);
    let error = assert_kind(&unknown_div_block, HtmlErrorKind::UnexpectedElement);
    assert_span_slice(
        &unknown_div_block,
        error.html_span(),
        r#"<div class="other">x</div>"#,
    );

    let control_html = wrapper("root", 1, "T", &paragraph("p", "a\u{0}b"));
    let error = assert_kind(&control_html, HtmlErrorKind::ControlCharacter);
    assert_eq!(slice(&control_html, error.html_span()), "\u{0}");

    let control_in_tag = "<div class=\"ChapterWrap Content\" data-id=\"root\"><h1 class=\"Chapter\">T</h1><p id=\"p\"\u{b} anchor=\"\">x</p></div>";
    let error = assert_kind(control_in_tag, HtmlErrorKind::ControlCharacter);
    assert_eq!(slice(control_in_tag, error.html_span()), "\u{b}");

    let malformed_quote =
        wrapper("root", 1, "T", r#"<p id="p" anchor="">x</p>"#).replacen(r#"id="p""#, "id=p", 1);
    assert_kind(&malformed_quote, HtmlErrorKind::InvalidToken);

    let abrupt_end = r#"<div class="ChapterWrap Content" data-id="root"><h1 class="Chapter">T</h1><p id="p" anchor="""#;
    let error = assert_kind(abrupt_end, HtmlErrorKind::UnexpectedEnd);
    assert!(error.html_span().end() == abrupt_end.len());

    let bare_lt = wrapper("root", 1, "T", &paragraph("p", "a < b"));
    let error = assert_kind(&bare_lt, HtmlErrorKind::InvalidToken);
    assert_span_slice(&bare_lt, error.html_span(), "< ");

    let message = error.to_string();
    assert!(message.contains("HTML bytes"));
    assert!(message.contains("input bytes"));
    assert!(!message.contains("a < b"));

    // The wrapper body is not echoed by error formatting.
    let secret = "SECRET_BODY_DO_NOT_ECHO";
    let secret_error = html_error(&format!("{}<script>{secret}</script>", minimal()));
    assert!(!secret_error.to_string().contains(secret));
    assert!(!format!("{:?}", secret_error.kind()).contains(secret));
}

#[test]
fn json_errors_map_html_spans_back_to_escaped_raw_input() {
    let bad = wrapper("root", 1, "T", r#"<p id="p">x</p>"#);
    let json = wrap_json(&bad);
    let error = parse_chapter(&json, InputFormat::JsonStrict).unwrap_err();
    let ChapterImportError::Html(html_error) = error else {
        panic!("expected HTML error");
    };
    let expected_html = r#"<p id="p">"#;
    assert_eq!(*html_error.kind(), HtmlErrorKind::MissingAttribute);
    assert_eq!(
        &bad[html_error.html_span().start()..html_error.html_span().end()],
        expected_html
    );
    let raw = std::str::from_utf8(&json).unwrap();
    let input_span = html_error.input_span();
    assert_eq!(
        &raw[input_span.start()..input_span.end()],
        json_escape(expected_html)
    );
    assert_ne!(input_span.start(), html_error.html_span().start());

    let bad_entity = wrapper("root", 1, "T", &paragraph("p", "before &nbsp; after"));
    let json = wrap_json(&bad_entity);
    let error = parse_chapter(&json, InputFormat::JsonStrict).unwrap_err();
    let ChapterImportError::Html(html_error) = error else {
        panic!("expected HTML error");
    };
    assert_eq!(
        *html_error.kind(),
        HtmlErrorKind::Entity(NormalizeErrorKind::UnknownNamedEntity)
    );
    let raw = std::str::from_utf8(&json).unwrap();
    assert_eq!(
        &raw[html_error.input_span().start()..html_error.input_span().end()],
        "&nbsp;"
    );

    let decoded = decode(&json, InputFormat::JsonStrict).unwrap();
    let mapped = decoded
        .source_map()
        .source_span(html_error.html_span())
        .unwrap();
    assert_eq!(mapped, html_error.input_span());

    let unicode_bad = wrapper("root", 1, "T", &paragraph("p", "a<中"));
    let json = String::from_utf8(wrap_json(&unicode_bad))
        .unwrap()
        .replace('中', "\\u4e2d")
        .into_bytes();
    let error = parse_chapter(&json, InputFormat::JsonStrict).unwrap_err();
    let ChapterImportError::Html(html_error) = error else {
        panic!("expected HTML error");
    };
    assert_eq!(*html_error.kind(), HtmlErrorKind::InvalidToken);
    let raw = std::str::from_utf8(&json).unwrap();
    assert_eq!(
        &raw[html_error.input_span().start()..html_error.input_span().end()],
        "<\\u4e2d"
    );
    assert_eq!(
        &unicode_bad[html_error.html_span().start()..html_error.html_span().end()],
        "<中"
    );

    let bad_crlf = wrapper("root", 1, "T", "<p\nid=\"p\">x</p>");
    let json = String::from_utf8(wrap_json(&bad_crlf))
        .unwrap()
        .replace("\\n", "\r\n")
        .into_bytes();
    let error = parse_chapter(&json, InputFormat::JsonContentNewlines).unwrap_err();
    let ChapterImportError::Html(html_error) = error else {
        panic!("expected HTML error");
    };
    assert_eq!(*html_error.kind(), HtmlErrorKind::MissingAttribute);
    assert_eq!(
        &bad_crlf[html_error.html_span().start()..html_error.html_span().end()],
        "<p\nid=\"p\">"
    );
    let raw = std::str::from_utf8(&json).unwrap();
    assert_eq!(
        &raw[html_error.input_span().start()..html_error.input_span().end()],
        "<p\r\nid=\\\"p\\\">"
    );

    let decode_error = parse_chapter(b"not json", InputFormat::JsonStrict).unwrap_err();
    assert!(matches!(decode_error, ChapterImportError::Decode(_)));
    assert!(!decode_error.to_string().is_empty());
}

#[test]
fn limits_accept_exact_boundaries_and_reject_one_over() {
    assert_eq!(DEFAULT_MAX_HTML_DEPTH, 16);
    assert_eq!(DEFAULT_MAX_HTML_TOKENS, 100_000);
    assert_eq!(DEFAULT_MAX_HTML_ATTRIBUTES_PER_ELEMENT, 16);
    assert_eq!(DEFAULT_MAX_HTML_ATTRIBUTE_BYTES, 4_096);
    assert_eq!(DEFAULT_MAX_HTML_TEXT_BYTES, 16 * 1024 * 1024);
    assert_eq!(DEFAULT_MAX_CHAPTER_PARTS_PER_GROUP, 32);
    assert_eq!(DEFAULT_MAX_CHAPTER_IMAGE_REFERENCES, 4_096);
    assert_eq!(DEFAULT_MAX_CHAPTER_KEY_BYTES, 128);
    let default_limits = HtmlLimits::default();
    assert_eq!(default_limits.max_sections, 4_096);
    assert_eq!(default_limits.max_blocks, 50_000);

    // Depth: 16 nested wrappers pass the tree-depth budget (and later fail
    // structure), while the 17th nested start tag is rejected before a tree
    // element is created.
    let nested = |depth: usize| {
        let mut html = String::new();
        for index in 0..depth {
            html.push_str(&format!(
                r#"<div class="ChapterWrap Content" data-id="d{index}">"#
            ));
        }
        for _ in 0..depth {
            html.push_str("</div>");
        }
        html
    };
    let depth16 = nested(16);
    let error = parse_html(&depth16).unwrap_err();
    assert!(
        !matches!(error.kind(), HtmlErrorKind::Limit(HtmlLimitKind::Depth)),
        "depth 16 must fit: {error:?}"
    );
    assert_eq!(*error.kind(), HtmlErrorKind::MissingSectionHeading);
    let depth17 = nested(17);
    let error = assert_kind(&depth17, HtmlErrorKind::Limit(HtmlLimitKind::Depth));
    assert_span_slice(
        &depth17,
        error.html_span(),
        r#"<div class="ChapterWrap Content" data-id="d16">"#,
    );

    // Attributes per element: 16 unknown attributes fit the token budget and
    // are rejected by name; the 17th is rejected by the attribute budget.
    let unknown_attrs = |count: usize| {
        let mut attrs = String::new();
        for index in 0..count {
            attrs.push_str(&format!(r#" a{index}="v""#));
        }
        wrapper(
            "root",
            1,
            "T",
            &format!(r#"<p id="p" anchor=""{attrs}>x</p>"#),
        )
    };
    let attrs16 = unknown_attrs(14);
    let error = assert_kind(&attrs16, HtmlErrorKind::UnknownAttribute);
    assert_span_slice(&attrs16, error.html_span(), r#"a0="v""#);
    let attrs17 = unknown_attrs(15);
    let error = assert_kind(
        &attrs17,
        HtmlErrorKind::Limit(HtmlLimitKind::AttributesPerElement),
    );
    assert_span_slice(&attrs17, error.html_span(), r#"a14="v""#);

    // Attribute value bytes: a 4096-byte image path fits; 4097 is refused
    // before storing the attribute.
    let long_path = |bytes: usize| {
        let name_len = bytes - ".png".len();
        format!("{}.png", "a".repeat(name_len))
    };
    let path4096 = long_path(4_096);
    let html = wrapper("root", 1, "T", &group("t", "Cap", &[path4096.as_str()]));
    let doc = parse_html_ok(&html);
    let table = doc.walk().find_map(|node| node.as_image_table()).unwrap();
    assert_eq!(table.parts()[0].path().as_str().len(), 4_096);
    let path4097 = long_path(4_097);
    let html = wrapper("root", 1, "T", &group("t", "Cap", &[path4097.as_str()]));
    let error = assert_kind(&html, HtmlErrorKind::Limit(HtmlLimitKind::AttributeBytes));
    assert_span_slice(
        &html,
        error.html_span(),
        &format!(r#"data-src="{path4097}""#),
    );

    // Key bytes: 128 accepted, 129 rejected at the raw value span.
    let key128 = "k".repeat(128);
    let html = wrapper(&key128, 1, "T", "");
    let doc = parse_html_ok(&html);
    assert_eq!(doc.sections()[0].key().len(), 128);
    let key129 = "k".repeat(129);
    let html = wrapper(&key129, 1, "T", "");
    let error = assert_kind(&html, HtmlErrorKind::Limit(HtmlLimitKind::KeyBytes));
    assert_span_slice(&html, error.html_span(), &key129);

    // Section count: 4096 accepted, 4097 rejected.
    let sections_html = |count: usize| {
        let mut html = String::new();
        for index in 0..count {
            let level = if index == 0 { 1 } else { 2 };
            html.push_str(&wrapper(&format!("s{index}"), level, "T", ""));
        }
        html
    };
    let sections4096 = sections_html(4_096);
    let doc = parse_html_ok(&sections4096);
    assert_eq!(doc.sections().len(), 4_096);
    for index in 1..doc.sections().len() {
        assert_eq!(doc.sections()[index].parent(), Some(0));
    }
    let sections4097 = sections_html(4_097);
    let error = assert_kind(&sections4097, HtmlErrorKind::Limit(HtmlLimitKind::Sections));
    let expected_wrapper = wrapper("s4096", 2, "T", "");
    assert_span_slice(&sections4097, error.html_span(), &expected_wrapper);

    // Token count: 5 tokens per wrapper+heading plus 3 per paragraph. Two
    // sections (first h1, second h2) with 33,330 paragraphs = 100,000 tokens.
    let token_paragraphs_html = |paragraphs: usize| {
        let mut html = String::with_capacity(paragraphs * 32 + 256);
        html.push_str(
            r#"<div class="ChapterWrap Content" data-id="s0"><h1 class="Chapter">A</h1>"#,
        );
        html.push_str(&paragraph("p0", "x"));
        html.push_str("</div>");
        html.push_str(
            r#"<div class="ChapterWrap Content" data-id="s1"><h2 class="Chapter">B</h2>"#,
        );
        for index in 1..paragraphs {
            html.push_str(&paragraph(&format!("p{index}"), "x"));
        }
        html.push_str("</div>");
        html
    };
    let tokens_exact = token_paragraphs_html(33_330);
    let doc = parse_html_ok(&tokens_exact);
    assert_eq!(doc.sections().len(), 2);
    assert_eq!(doc.sections()[0].blocks().len(), 1);
    assert_eq!(doc.sections()[1].blocks().len(), 33_329);
    let tokens_over = token_paragraphs_html(33_331);
    let error = assert_kind(&tokens_over, HtmlErrorKind::Limit(HtmlLimitKind::Tokens));
    assert_eq!(slice(&tokens_over, error.html_span()), "x");
    assert_eq!(error.html_span().start(), {
        let last = paragraph("p33330", "x");
        tokens_over.rfind(&last).unwrap() + last.find('x').unwrap()
    });

    // Block count: default 50,000 accepted, 50,001 rejected, with the token
    // budget raised only enough to reach the block boundary.
    let blocks_html = |count: usize| {
        let mut html = String::with_capacity(count * 32 + 128);
        html.push_str(r#"<div class="ChapterWrap Content" data-id="s"><h1 class="Chapter">T</h1>"#);
        for index in 0..count {
            html.push_str(&paragraph(&format!("p{index}"), "x"));
        }
        html.push_str("</div>");
        html
    };
    let block_limits = HtmlLimits {
        max_tokens: 200_000,
        ..HtmlLimits::default()
    };
    let blocks_50000 = blocks_html(50_000);
    let doc = parse_html_with_limits(&blocks_50000, &block_limits).unwrap();
    assert_eq!(doc.sections()[0].blocks().len(), 50_000);
    let blocks_50001 = blocks_html(50_001);
    let error = parse_html_with_limits(&blocks_50001, &block_limits).unwrap_err();
    assert_eq!(*error.kind(), HtmlErrorKind::Limit(HtmlLimitKind::Blocks));
    assert_span_slice(&blocks_50001, error.html_span(), &paragraph("p50000", "x"));

    // Parts per group: 32 accepted, 33 rejected at the 33rd wrapper span.
    let paths32: Vec<String> = (0..32).map(|index| format!("p{index}.png")).collect();
    let path_refs32: Vec<&str> = paths32.iter().map(String::as_str).collect();
    let html32 = wrapper("root", 1, "T", &group("t", "Cap", &path_refs32));
    let doc = parse_html_ok(&html32);
    let table = doc.walk().find_map(|node| node.as_image_table()).unwrap();
    assert_eq!(table.parts().len(), 32);
    let mut paths33 = path_refs32.clone();
    paths33.push("p32.png");
    let html33 = wrapper("root", 1, "T", &group("t", "Cap", &paths33));
    let error = assert_kind(&html33, HtmlErrorKind::Limit(HtmlLimitKind::PartsPerGroup));
    assert_span_slice(&html33, error.html_span(), &image_wrapper("p32.png"));

    // Image references per chapter: 4096 accepted, 4097 rejected.
    let images_html = |groups: usize| {
        let mut html = String::with_capacity(groups * 3_500 + 128);
        html.push_str(r#"<div class="ChapterWrap Content" data-id="s"><h1 class="Chapter">T</h1>"#);
        for group_index in 0..groups {
            let whole_groups = group_index < 128;
            let count = if whole_groups { 32 } else { 1 };
            let key = format!("g{group_index}");
            let mut group_html = format!(
                r#"<div role="section" class="section figure-center" id="{key}" anchor=""><h4 role="figure" class="figure tc">Cap {group_index}</h4><h4 role="figure" class="figure tc"/>"#
            );
            for _ in 0..count {
                group_html.push_str(
                    r#"<div data-image="true"><img src="" data-src="a.png" type="table"/></div>"#,
                );
            }
            group_html.push_str("</div>");
            html.push_str(&group_html);
        }
        html.push_str("</div>");
        html
    };
    let images4096 = images_html(128);
    let doc = parse_html_ok(&images4096);
    assert_eq!(doc.image_references().count(), 4_096);
    let images4097 = images_html(129);
    let error = assert_kind(
        &images4097,
        HtmlErrorKind::Limit(HtmlLimitKind::ImageReferences),
    );
    assert!(slice(&images4097, error.html_span()).starts_with(r#"<div data-image="true">"#));
    let first_overflow = images4097
        .rfind(r#"<div role="section""#)
        .expect("last group present");
    let part_offset = images4097[first_overflow..]
        .find(r#"<div data-image="true">"#)
        .unwrap()
        + first_overflow;
    assert_eq!(error.html_span().start(), part_offset);

    // Cumulative decoded text budget: a small custom exact boundary.
    let text_limits = HtmlLimits {
        max_text_bytes: 8,
        ..HtmlLimits::default()
    };
    let text_exact = wrapper("root", 1, "T", &paragraph("p", "1234567"));
    let doc = parse_html_with_limits(&text_exact, &text_limits).unwrap();
    assert_eq!(
        doc.node("p70")
            .unwrap()
            .as_paragraph()
            .unwrap()
            .logical_text()
            .text,
        "1234567"
    );
    let text_over = wrapper("root", 1, "T", &paragraph("p", "12345678"));
    let error = parse_html_with_limits(&text_over, &text_limits).unwrap_err();
    assert_eq!(
        *error.kind(),
        HtmlErrorKind::Limit(HtmlLimitKind::TextBytes)
    );
    assert!(error.html_span().end() <= text_over.len());

    // Extreme limits must not overflow counters or checks.
    let unbounded = HtmlLimits {
        max_depth: usize::MAX,
        max_tokens: usize::MAX,
        max_attributes_per_element: usize::MAX,
        max_attribute_bytes: usize::MAX,
        max_text_bytes: usize::MAX,
        max_sections: usize::MAX,
        max_blocks: usize::MAX,
        max_key_bytes: usize::MAX,
        max_parts_per_group: usize::MAX,
        max_image_references: usize::MAX,
    };
    let fixture = parse_html_with_limits(std::str::from_utf8(HTML).unwrap(), &unbounded).unwrap();
    assert_eq!(fixture.sections().len(), 7);
    assert_eq!(fixture.walk().count(), 39);
    let zero_tokens = HtmlLimits {
        max_tokens: 0,
        ..HtmlLimits::default()
    };
    let error = parse_html_with_limits(&minimal(), &zero_tokens).unwrap_err();
    assert_eq!(*error.kind(), HtmlErrorKind::Limit(HtmlLimitKind::Tokens));
    assert_eq!(error.html_span(), SourceSpan::new(0, 1).unwrap());
}
