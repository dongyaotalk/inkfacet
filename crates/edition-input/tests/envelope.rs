use inkfacet_edition_input::{
    DEFAULT_MAX_CONTENT_BYTES, DEFAULT_MAX_JSON_DEPTH, DEFAULT_MAX_SOURCE_BYTES,
    DEFAULT_MAX_SPAN_MAP_BYTES, DecodeError, ErrorKind, Field, InputFormat, LimitKind, Limits,
    MapRangeError, MapSegment, NewlineWarning, SegmentKind, SourceSpan, decode, decode_with_limits,
};

const CHAPTER_HTML: &[u8] = include_bytes!("../../../examples/edition/chapter-html/chapter.html");
const CHAPTER_JSON: &[u8] = include_bytes!("../../../examples/edition/chapter-html/chapter.json");
const MULTILINE: &[u8] = include_bytes!("../../../examples/edition/chapter-html/multiline.txt");

const CONTENT_KEY: &str = r#""Data":{"Data":{"Content":""#;

fn span(start: usize, end: usize) -> SourceSpan {
    SourceSpan::new(start, end).expect("valid span")
}

fn wrap(content_json: &str) -> String {
    format!(
        r#"{{"Code":200,"Error":null,"IsMult":false,"Data":{{"Data":{{"Content":"{content_json}","CataParaCount":0}}}}}}"#
    )
}

fn content_start(source: &str) -> usize {
    source.find(CONTENT_KEY).expect("content key present") + CONTENT_KEY.len()
}

fn big_source(total_len: usize) -> Vec<u8> {
    let prefix = br#"{"Code":200,"Error":null,"IsMult":false,"Meta":""#;
    let suffix = br#"","Data":{"Data":{"Content":"x","CataParaCount":0}}}"#;
    let mut source = Vec::with_capacity(total_len);
    source.extend_from_slice(prefix);
    let pad = total_len - prefix.len() - suffix.len();
    source.resize(source.len() + pad, b'a');
    source.extend_from_slice(suffix);
    assert_eq!(source.len(), total_len);
    source
}

fn padded_content(content_len: usize) -> (Vec<u8>, usize) {
    let prefix = br#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":""#;
    let suffix = br#"","CataParaCount":0}}}"#;
    let mut source = Vec::with_capacity(prefix.len() + content_len + suffix.len());
    source.extend_from_slice(prefix);
    let start = source.len();
    source.resize(start + content_len, b'a');
    source.extend_from_slice(suffix);
    (source, start)
}

fn escaped_content(count: usize) -> (Vec<u8>, usize) {
    let prefix = br#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":""#;
    let suffix = br#"","CataParaCount":0}}}"#;
    let mut source = Vec::with_capacity(prefix.len() + count * 2 + suffix.len());
    source.extend_from_slice(prefix);
    let start = source.len();
    for _ in 0..count {
        source.extend_from_slice(b"\\n");
    }
    source.extend_from_slice(suffix);
    (source, start)
}

fn crlf_content(count: usize) -> (Vec<u8>, usize) {
    let prefix = br#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":""#;
    let suffix = br#"","CataParaCount":0}}}"#;
    let mut source = Vec::with_capacity(prefix.len() + count * 2 + suffix.len());
    source.extend_from_slice(prefix);
    let start = source.len();
    for _ in 0..count {
        source.extend_from_slice(b"\r\n");
    }
    source.extend_from_slice(suffix);
    (source, start)
}

#[test]
fn strict_fixture_decodes_exact_html_and_tiles_source_map() {
    let decoded = decode(CHAPTER_JSON, InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.format(), InputFormat::JsonStrict);
    assert_eq!(decoded.content_bytes(), CHAPTER_HTML);
    assert_eq!(decoded.content().len(), 5245);
    assert_eq!(decoded.newline_warning(), None);
    let envelope = decoded.envelope().expect("envelope metadata");
    assert_eq!(envelope.cata_para_count, 0);
    assert_eq!(envelope.content_source, span(67, 5628));

    let map = decoded.source_map();
    assert_eq!(map.decoded_len(), 5245);
    assert_eq!(map.source_len(), CHAPTER_JSON.len());
    assert_eq!(
        map.accounted_bytes(),
        map.segments().len() * MapSegment::ACCOUNTED_BYTES
    );
    assert!(map.accounted_bytes() <= DEFAULT_MAX_SPAN_MAP_BYTES);

    let mut escapes = 0;
    let mut next_decoded = 0;
    let mut next_source = 67;
    for segment in map.segments() {
        assert_eq!(segment.decoded().start(), next_decoded);
        assert_eq!(segment.source().start(), next_source);
        assert_eq!(
            map.source_span(segment.decoded()).unwrap(),
            segment.source()
        );
        match segment.kind() {
            SegmentKind::Literal => {
                assert_eq!(segment.decoded().len(), segment.source().len());
                assert_eq!(
                    &CHAPTER_JSON[segment.source().start()..segment.source().end()],
                    &CHAPTER_HTML[segment.decoded().start()..segment.decoded().end()]
                );
            }
            SegmentKind::Escape => {
                escapes += 1;
                assert_eq!(CHAPTER_JSON[segment.source().start()], b'\\');
                assert_eq!(segment.decoded().len(), 1);
                assert_eq!(segment.source().len(), 2);
            }
            SegmentKind::NormalizedCrlf => panic!("strict fixture has no normalized CRLF"),
        }
        next_decoded = segment.decoded().end();
        next_source = segment.source().end();
    }
    assert_eq!(next_decoded, 5245);
    assert_eq!(next_source, 5628);
    assert_eq!(escapes, 250 + 66);
    assert_eq!(map.source_span(span(0, 5245)).unwrap(), span(67, 5628));
    assert_eq!(
        map.source_span(span(5245, 5246)),
        Err(MapRangeError::OutOfBounds { offset: 5246 })
    );
    assert_eq!(
        map.source_span(span(5245, 5245)),
        Err(MapRangeError::EmptyRange)
    );
}

#[test]
fn multiline_compatibility_is_explicit_and_reports_first_interval() {
    let strict = decode(MULTILINE, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(strict.kind(), ErrorKind::RawNewline);
    assert_eq!(strict.offset(), 177);

    let decoded = decode(MULTILINE, InputFormat::JsonContentNewlines).unwrap();
    assert_eq!(decoded.format(), InputFormat::JsonContentNewlines);
    assert_eq!(decoded.content_bytes(), CHAPTER_HTML);
    assert_eq!(
        decoded.newline_warning(),
        Some(NewlineWarning {
            count: 22,
            first: span(177, 178)
        })
    );
    let envelope = decoded.envelope().unwrap();
    assert_eq!(envelope.cata_para_count, 0);
    assert_eq!(envelope.content_source, span(67, 5606));
    let map = decoded.source_map();
    assert_eq!(map.decoded_len(), 5245);
    assert_eq!(map.source_len(), MULTILINE.len());
    assert_eq!(map.source_span(span(0, 5245)).unwrap(), span(67, 5606));

    let decoded_offset = map
        .segments()
        .iter()
        .find_map(|segment| {
            let source = segment.source();
            let decoded = segment.decoded();
            if decoded.len() == source.len() && source.start() <= 177 && 177 < source.end() {
                Some(decoded.start() + (177 - source.start()))
            } else {
                None
            }
        })
        .expect("first raw newline has a literal mapping");
    assert_eq!(
        map.source_span(span(decoded_offset, decoded_offset + 1))
            .unwrap(),
        span(177, 178)
    );

    let strict_fixture = decode(CHAPTER_JSON, InputFormat::JsonStrict).unwrap();
    assert_eq!(strict_fixture.newline_warning(), None);
}

#[test]
fn raw_html_fragment_is_identity_and_never_guessed() {
    let decoded = decode(CHAPTER_HTML, InputFormat::HtmlFragment).unwrap();
    assert_eq!(decoded.format(), InputFormat::HtmlFragment);
    assert_eq!(decoded.content_bytes(), CHAPTER_HTML);
    assert_eq!(decoded.envelope(), None);
    assert_eq!(decoded.newline_warning(), None);
    let map = decoded.source_map();
    assert_eq!(map.segments().len(), 1);
    let segment = map.segments()[0];
    assert_eq!(segment.kind(), SegmentKind::Literal);
    assert_eq!(segment.decoded(), span(0, 5245));
    assert_eq!(segment.source(), span(0, 5245));
    assert_eq!(map.accounted_bytes(), MapSegment::ACCOUNTED_BYTES);

    let raw_json = decode(CHAPTER_JSON, InputFormat::HtmlFragment).unwrap();
    assert_eq!(raw_json.content_bytes(), CHAPTER_JSON);

    let err = decode(CHAPTER_HTML, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidField(Field::Envelope));
    assert_eq!(err.offset(), 0);

    let fragment = b"<p>a\r\nb\nc</p>";
    let decoded = decode(fragment, InputFormat::HtmlFragment).unwrap();
    assert_eq!(decoded.content_bytes(), fragment);
    assert_eq!(decoded.newline_warning(), None);
    assert_eq!(
        decoded.source_map().source_span(span(3, 8)).unwrap(),
        span(3, 8)
    );
}

#[test]
fn content_newlines_only_inside_content_and_only_lf_or_crlf() {
    let source = wrap("A\r\nB\r\nC\nD");
    let inner = content_start(&source);
    let decoded = decode(source.as_bytes(), InputFormat::JsonContentNewlines).unwrap();
    assert_eq!(decoded.content(), "A\nB\nC\nD");
    assert_eq!(
        decoded.newline_warning(),
        Some(NewlineWarning {
            count: 3,
            first: span(inner + 1, inner + 3)
        })
    );
    let map = decoded.source_map();
    let kinds: Vec<SegmentKind> = map.segments().iter().map(MapSegment::kind).collect();
    assert_eq!(
        kinds,
        vec![
            SegmentKind::Literal,
            SegmentKind::NormalizedCrlf,
            SegmentKind::Literal,
            SegmentKind::NormalizedCrlf,
            SegmentKind::Literal
        ]
    );
    assert_eq!(
        map.source_span(span(1, 2)).unwrap(),
        span(inner + 1, inner + 3)
    );
    assert_eq!(
        map.source_span(span(3, 4)).unwrap(),
        span(inner + 4, inner + 6)
    );
    assert_eq!(
        map.source_span(span(5, 6)).unwrap(),
        span(inner + 7, inner + 8)
    );
    assert_eq!(map.source_span(span(0, 7)).unwrap(), span(inner, inner + 9));

    let strict = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(strict.kind(), ErrorKind::RawNewline);
    assert_eq!(strict.offset(), inner + 1);

    let bare_source = wrap("A\rB");
    let bare_inner = content_start(&bare_source);
    let bare = decode(bare_source.as_bytes(), InputFormat::JsonContentNewlines).unwrap_err();
    assert_eq!(bare.kind(), ErrorKind::BareCarriageReturn);
    assert_eq!(bare.offset(), bare_inner + 1);
    let bare_strict = decode(bare_source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(bare_strict.kind(), ErrorKind::RawNewline);

    let meta_newline = "{\"Code\":200,\"Error\":null,\"IsMult\":false,\"Meta\":\"a\nb\",\"Data\":{\"Data\":{\"Content\":\"ok\",\"CataParaCount\":0}}}";
    let err = decode(meta_newline.as_bytes(), InputFormat::JsonContentNewlines).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::RawNewline);
    assert_eq!(err.offset(), meta_newline.find('\n').unwrap());

    let key_newline = "{\"Code\":200,\"Error\":null,\"IsMult\":false,\"a\nb\":1,\"Data\":{\"Data\":{\"Content\":\"ok\",\"CataParaCount\":0}}}";
    let err = decode(key_newline.as_bytes(), InputFormat::JsonContentNewlines).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::RawNewline);
    assert_eq!(err.offset(), key_newline.find('\n').unwrap());

    let meta_crlf = "{\"Code\":200,\"Error\":null,\"IsMult\":false,\"Meta\":\"a\r\nb\",\"Data\":{\"Data\":{\"Content\":\"ok\",\"CataParaCount\":0}}}";
    let err = decode(meta_crlf.as_bytes(), InputFormat::JsonContentNewlines).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::RawNewline);
    assert_eq!(err.offset(), meta_crlf.find('\r').unwrap());

    let tab_source = wrap("A\tB");
    let tab_inner = content_start(&tab_source);
    let err = decode(tab_source.as_bytes(), InputFormat::JsonContentNewlines).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ControlCharacter(9));
    assert_eq!(err.offset(), tab_inner + 1);

    let escaped = decode(wrap(r"A\nB\rC\u000AD").as_bytes(), InputFormat::JsonStrict).unwrap();
    assert_eq!(escaped.content(), "A\nB\rC\nD");
    assert_eq!(escaped.newline_warning(), None);
    assert_eq!(
        escaped
            .source_map()
            .segments()
            .iter()
            .filter(|s| s.kind() == SegmentKind::Escape)
            .count(),
        3
    );

    let escaped_crlf =
        decode(wrap(r"A\r\nB").as_bytes(), InputFormat::JsonContentNewlines).unwrap();
    assert_eq!(escaped_crlf.content(), "A\r\nB");
    assert_eq!(escaped_crlf.newline_warning(), None);
}

#[test]
fn escapes_quotes_backslashes_and_literal_backslash_n_have_exact_ranges() {
    let raw_content = r#"q\"b\\s\/f\b\f\n\r\tx\\ny"#;
    let source = wrap(raw_content);
    let inner = content_start(&source);
    let decoded = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content(), "q\"b\\s/f\u{0008}\u{000C}\n\r\tx\\ny");
    assert_eq!(
        decoded.source_map().source_span(span(0, 1)).unwrap(),
        span(inner, inner + 1)
    );
    assert_eq!(
        decoded.source_map().source_span(span(1, 2)).unwrap(),
        span(inner + 1, inner + 3)
    );

    let map = decoded.source_map();
    let escape_sources: Vec<&[u8]> = map
        .segments()
        .iter()
        .filter(|segment| segment.kind() == SegmentKind::Escape)
        .map(|segment| &source.as_bytes()[segment.source().start()..segment.source().end()])
        .collect();
    assert_eq!(
        escape_sources,
        vec![
            b"\\\"".as_slice(),
            b"\\\\".as_slice(),
            b"\\/".as_slice(),
            b"\\b".as_slice(),
            b"\\f".as_slice(),
            b"\\n".as_slice(),
            b"\\r".as_slice(),
            b"\\t".as_slice(),
            b"\\\\".as_slice(),
        ]
    );
    for segment in map.segments() {
        assert_eq!(
            map.source_span(segment.decoded()).unwrap(),
            segment.source()
        );
    }
}

#[test]
fn supplementary_characters_and_surrogates_have_exact_ranges() {
    let raw_content = "A\\uD83D\\uDE00B\\u00E9C\u{1F600}D";
    let source = wrap(raw_content);
    let inner = content_start(&source);
    let decoded = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content(), "A\u{1F600}B\u{00E9}C\u{1F600}D");
    let map = decoded.source_map();

    let surrogate_span = map.source_span(span(1, 5)).unwrap();
    assert_eq!(surrogate_span, span(inner + 1, inner + 13));
    assert_eq!(
        &source.as_bytes()[surrogate_span.start()..surrogate_span.end()],
        b"\\uD83D\\uDE00"
    );
    let bmp_span = map.source_span(span(6, 8)).unwrap();
    assert_eq!(bmp_span, span(inner + 14, inner + 20));
    assert_eq!(
        &source.as_bytes()[bmp_span.start()..bmp_span.end()],
        b"\\u00E9"
    );
    let literal_emoji = map.source_span(span(9, 13)).unwrap();
    assert_eq!(literal_emoji, span(inner + 21, inner + 25));
    assert_eq!(
        &source.as_bytes()[literal_emoji.start()..literal_emoji.end()],
        "\u{1F600}".as_bytes()
    );
    assert_eq!(
        map.source_span(span(10, 12)).unwrap(),
        span(inner + 22, inner + 24)
    );

    assert_eq!(
        map.source_span(span(2, 5)),
        Err(MapRangeError::SplitsSegment { offset: 2 })
    );
    assert_eq!(
        map.source_span(span(1, 4)),
        Err(MapRangeError::SplitsSegment { offset: 4 })
    );
    assert_eq!(
        map.source_span(span(6, 7)),
        Err(MapRangeError::SplitsSegment { offset: 7 })
    );
    assert_eq!(
        map.source_span(span(13, 15)),
        Err(MapRangeError::OutOfBounds { offset: 15 })
    );
    assert_eq!(
        map.source_span(span(14, 15)),
        Err(MapRangeError::OutOfBounds { offset: 15 })
    );

    for bad in [
        wrap(r"\uD83D"),
        wrap(r"\uDE00"),
        wrap(r"\uD83D\u0041"),
        wrap(r"\uD83Dx"),
    ] {
        let err = decode(bad.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LoneSurrogate, "input: {bad}");
    }
    let invalid_hex = decode(wrap(r"\u12G4").as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(invalid_hex.kind(), ErrorKind::InvalidUnicodeEscape);
    let truncated = decode(
        b"{\"Code\":200,\"Error\":null,\"IsMult\":false,\"Data\":{\"Data\":{\"Content\":\"\\u12",
        InputFormat::JsonStrict,
    )
    .unwrap_err();
    assert_eq!(truncated.kind(), ErrorKind::UnexpectedEnd);
}

#[test]
fn duplicate_keys_paths_and_ambiguous_content_paths_are_explicit() {
    let valid_meta = r#"{"Meta":{"Code":500,"Content":"fake","Data":{"Data":{"Content":"also-fake","CataParaCount":9}}},"Code":200,"Error":null,"IsMult":false,"Content":"root-fake","Data":{"Meta":["x",{"Data":{"Data":{"Content":"nested-fake"}}}],"Data":{"Extra":{"Content":"inner-fake"},"Content":"real","CataParaCount":0}}}"#;
    let decoded = decode(valid_meta.as_bytes(), InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content(), "real");

    let missing_real_content = r#"{"Code":200,"Error":null,"IsMult":false,"Meta":{"Data":{"Data":{"Content":"fake"}}},"Data":{"Data":{"CataParaCount":0}}}"#;
    let err = decode(missing_real_content.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::MissingField(Field::Content));

    let missing_real_data = r#"{"Code":200,"Error":null,"IsMult":false,"Meta":{"Data":{"Data":{"Content":"fake","CataParaCount":0}}}}"#;
    let err = decode(missing_real_data.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::MissingField(Field::Data));

    let duplicate_root = r#"{"Code":200,"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","CataParaCount":0}}}"#;
    let err = decode(duplicate_root.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DuplicateKey);
    assert_eq!(err.offset(), duplicate_root.rfind("\"Code\"").unwrap());

    let duplicate_escaped_key = r#"{"Code":200,"Cod\u0065":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","CataParaCount":0}}}"#;
    let err = decode(duplicate_escaped_key.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DuplicateKey);

    let duplicate_content = r#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","Content":"again","CataParaCount":0}}}"#;
    let err = decode(duplicate_content.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DuplicateKey);
    assert_eq!(
        err.offset(),
        duplicate_content.rfind("\"Content\"").unwrap()
    );

    let duplicate_nested = r#"{"Meta":{"a":1,"a":2},"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","CataParaCount":0}}}"#;
    let err = decode(duplicate_nested.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DuplicateKey);
    assert_eq!(err.offset(), duplicate_nested.rfind("\"a\"").unwrap());
}

#[test]
fn response_state_and_field_validation() {
    fn with_root_fields(code: &str, error: &str, is_mult: &str, tail: &str) -> String {
        format!("{{{code},{error},{is_mult},{tail}}}")
    }
    let ok_tail = r#""Data":{"Data":{"Content":"x","CataParaCount":0}}"#;
    let ok_prefix = r#""Code":200,"Error":null,"IsMult":false"#;

    let valid = with_root_fields(
        r#""Code":200"#,
        r#""Error":null"#,
        r#""IsMult":false"#,
        ok_tail,
    );
    assert!(decode(valid.as_bytes(), InputFormat::JsonStrict).is_ok());

    for (code, expected) in [
        (
            r#""Code":500"#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (
            r#""Code":200.0"#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (
            r#""Code":2e2"#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (
            r#""Code":"200""#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (
            r#""Code":null"#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (
            r#""Code":-200"#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (
            r#""Code":true"#.to_owned(),
            ErrorKind::InvalidField(Field::Code),
        ),
        (r#""Code":0200"#.to_owned(), ErrorKind::InvalidNumber),
    ] {
        let source = format!("{{{code},\"Error\":null,\"IsMult\":false,{ok_tail}}}");
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), expected, "source: {source}");
    }

    for (error, expected) in [
        (
            r#""Error":"none""#.to_owned(),
            ErrorKind::InvalidField(Field::Error),
        ),
        (
            r#""Error":false"#.to_owned(),
            ErrorKind::InvalidField(Field::Error),
        ),
        (
            r#""Error":0"#.to_owned(),
            ErrorKind::InvalidField(Field::Error),
        ),
        (
            r#""Error":{}"#.to_owned(),
            ErrorKind::InvalidField(Field::Error),
        ),
        (
            r#""Error":true"#.to_owned(),
            ErrorKind::InvalidField(Field::Error),
        ),
    ] {
        let source = format!("{{\"Code\":200,{error},\"IsMult\":false,{ok_tail}}}");
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), expected, "source: {source}");
    }

    for (is_mult, expected) in [
        (
            r#""IsMult":true"#.to_owned(),
            ErrorKind::InvalidField(Field::IsMult),
        ),
        (
            r#""IsMult":1"#.to_owned(),
            ErrorKind::InvalidField(Field::IsMult),
        ),
        (
            r#""IsMult":"false""#.to_owned(),
            ErrorKind::InvalidField(Field::IsMult),
        ),
        (
            r#""IsMult":null"#.to_owned(),
            ErrorKind::InvalidField(Field::IsMult),
        ),
    ] {
        let source = format!("{{\"Code\":200,\"Error\":null,{is_mult},{ok_tail}}}");
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), expected, "source: {source}");
    }

    let missing_code = format!("{{\"Error\":null,\"IsMult\":false,{ok_tail}}}");
    assert_eq!(
        decode(missing_code.as_bytes(), InputFormat::JsonStrict)
            .unwrap_err()
            .kind(),
        ErrorKind::MissingField(Field::Code)
    );
    let missing_error = format!("{{\"Code\":200,\"IsMult\":false,{ok_tail}}}");
    assert_eq!(
        decode(missing_error.as_bytes(), InputFormat::JsonStrict)
            .unwrap_err()
            .kind(),
        ErrorKind::MissingField(Field::Error)
    );
    let missing_mult = format!("{{\"Code\":200,\"Error\":null,{ok_tail}}}");
    assert_eq!(
        decode(missing_mult.as_bytes(), InputFormat::JsonStrict)
            .unwrap_err()
            .kind(),
        ErrorKind::MissingField(Field::IsMult)
    );

    for data in [
        r#""Data":null"#,
        r#""Data":[]"#,
        r#""Data":"x""#,
        r#""Data":{}"#,
    ] {
        let source = format!("{{{ok_prefix},{data}}}");
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        let expected = if data == r#""Data":{}"# {
            ErrorKind::MissingField(Field::NestedData)
        } else {
            ErrorKind::InvalidField(Field::Data)
        };
        assert_eq!(err.kind(), expected, "source: {source}");
    }

    for (payload, expected) in [
        (r#""Data":null"#, ErrorKind::InvalidField(Field::NestedData)),
        (r#""Data":[]"#, ErrorKind::InvalidField(Field::NestedData)),
        (r#""Data":{}"#, ErrorKind::MissingField(Field::Content)),
    ] {
        let source = format!("{{{ok_prefix},\"Data\":{{{payload}}}}}");
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), expected, "source: {source}");
    }

    for (content, expected) in [
        (
            r#""Content":null"#.to_owned(),
            ErrorKind::InvalidField(Field::Content),
        ),
        (
            r#""Content":123"#.to_owned(),
            ErrorKind::InvalidField(Field::Content),
        ),
        (
            r#""Content":[]"#.to_owned(),
            ErrorKind::InvalidField(Field::Content),
        ),
        (
            r#""Content":true"#.to_owned(),
            ErrorKind::InvalidField(Field::Content),
        ),
        (r#""Content":"""#.to_owned(), ErrorKind::EmptyContent),
    ] {
        let source = format!(
            "{{\"Code\":200,\"Error\":null,\"IsMult\":false,\"Data\":{{\"Data\":{{{content},\"CataParaCount\":0}}}}}}"
        );
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), expected, "source: {source}");
    }

    for (cata, expected) in [
        (
            r#""CataParaCount":1"#.to_owned(),
            ErrorKind::InvalidField(Field::CataParaCount),
        ),
        (
            r#""CataParaCount":0.0"#.to_owned(),
            ErrorKind::InvalidField(Field::CataParaCount),
        ),
        (
            r#""CataParaCount":-1"#.to_owned(),
            ErrorKind::InvalidField(Field::CataParaCount),
        ),
        (
            r#""CataParaCount":"0""#.to_owned(),
            ErrorKind::InvalidField(Field::CataParaCount),
        ),
        (
            r#""CataParaCount":null"#.to_owned(),
            ErrorKind::InvalidField(Field::CataParaCount),
        ),
    ] {
        let source = format!(
            "{{\"Code\":200,\"Error\":null,\"IsMult\":false,\"Data\":{{\"Data\":{{\"Content\":\"x\",{cata}}}}}}}"
        );
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(err.kind(), expected, "source: {source}");
    }
    let missing_content =
        r#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"CataParaCount":0}}}"#;
    assert_eq!(
        decode(missing_content.as_bytes(), InputFormat::JsonStrict)
            .unwrap_err()
            .kind(),
        ErrorKind::MissingField(Field::Content)
    );
    let missing_cata =
        r#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"x"}}}"#;
    assert_eq!(
        decode(missing_cata.as_bytes(), InputFormat::JsonStrict)
            .unwrap_err()
            .kind(),
        ErrorKind::MissingField(Field::CataParaCount)
    );

    for root in ["[]", "\"x\"", "123", "null", "true"] {
        let err = decode(root.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert_eq!(
            err.kind(),
            ErrorKind::InvalidField(Field::Envelope),
            "root: {root}"
        );
    }
    assert_eq!(
        decode(b"", InputFormat::JsonStrict).unwrap_err().kind(),
        ErrorKind::EmptyInput
    );
    assert_eq!(
        decode(b" \r\n\t", InputFormat::JsonStrict)
            .unwrap_err()
            .kind(),
        ErrorKind::UnexpectedEnd
    );

    let metadata = r#"{"Meta":["s",1.5e-3,true,null,{"nested":[1,2]}],"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Extra":123.5,"Content":"ok","CataParaCount":0}}}"#;
    let decoded = decode(metadata.as_bytes(), InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content(), "ok");
}

#[test]
fn json_syntax_trailing_data_and_invalid_escapes() {
    let valid = wrap("ok");
    let valid_with_ws = format!(" \r\n\t{valid}\r\n ");
    assert!(decode(valid_with_ws.as_bytes(), InputFormat::JsonStrict).is_ok());

    let trailing_value = format!("{valid} {{}}");
    let err = decode(trailing_value.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TrailingData);
    assert_eq!(err.offset(), valid.len() + 1);

    let trailing_text = format!("{valid}x");
    let err = decode(trailing_text.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TrailingData);
    assert_eq!(err.offset(), valid.len());

    let trailing_comma = r#"{"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","CataParaCount":0,}}}"#;
    let err = decode(trailing_comma.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::UnexpectedByte);

    let missing_colon = r#"{"Code" 200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","CataParaCount":0}}}"#;
    let err = decode(missing_colon.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::UnexpectedByte);

    let bad_literal = r#"{"Code":200,"Error":null,"IsMult":false,"Meta":tru,"Data":{"Data":{"Content":"ok","CataParaCount":0}}}"#;
    let err = decode(bad_literal.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidLiteral);

    for bad_number in ["01", "1.", "1e", "-"] {
        let source = format!(
            r#"{{"Code":200,"Error":null,"IsMult":false,"Meta":{bad_number},"Data":{{"Data":{{"Content":"ok","CataParaCount":0}}}}}}"#
        );
        let err = decode(source.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert!(
            matches!(
                err.kind(),
                ErrorKind::InvalidNumber | ErrorKind::UnexpectedEnd
            ),
            "number {bad_number}: {:?}",
            err.kind()
        );
    }

    for bad_escape in [wrap(r"\x"), wrap(r"\u12"), wrap(r"\u12G4")] {
        let err = decode(bad_escape.as_bytes(), InputFormat::JsonStrict).unwrap_err();
        assert!(
            matches!(
                err.kind(),
                ErrorKind::InvalidEscape
                    | ErrorKind::InvalidUnicodeEscape
                    | ErrorKind::UnexpectedEnd
            ),
            "input: {bad_escape} -> {:?}",
            err.kind()
        );
    }
    let truncated_escape =
        b"{\"Code\":200,\"Error\":null,\"IsMult\":false,\"Data\":{\"Data\":{\"Content\":\"abc\\";
    let err = decode(truncated_escape, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::UnexpectedEnd);

    let unterminated = format!("{valid}\"");
    let err = decode(unterminated.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TrailingData);
}

#[test]
fn json_depth_limit_counts_root_and_nested_containers() {
    let allowed_arrays = DEFAULT_MAX_JSON_DEPTH - 1;
    let allowed_nested = format!(
        "{}0{}",
        "[".repeat(allowed_arrays),
        "]".repeat(allowed_arrays)
    );
    let allowed = format!(
        r#"{{"Code":200,"Error":null,"IsMult":false,"Meta":{allowed_nested},"Data":{{"Data":{{"Content":"ok","CataParaCount":0}}}}}}"#
    );
    assert!(decode(allowed.as_bytes(), InputFormat::JsonStrict).is_ok());

    let rejected_arrays = DEFAULT_MAX_JSON_DEPTH;
    let rejected_nested = format!(
        "{}0{}",
        "[".repeat(rejected_arrays),
        "]".repeat(rejected_arrays)
    );
    let rejected = format!(
        r#"{{"Code":200,"Error":null,"IsMult":false,"Meta":{rejected_nested},"Data":{{"Data":{{"Content":"ok","CataParaCount":0}}}}}}"#
    );
    let err = decode(rejected.as_bytes(), InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::JsonDepth));
    let first_array = rejected.find('[').unwrap();
    assert_eq!(err.offset(), first_array + rejected_arrays - 1);

    let limits = Limits {
        max_json_depth: 3,
        ..Limits::default()
    };
    assert!(decode_with_limits(wrap("ok").as_bytes(), InputFormat::JsonStrict, &limits).is_ok());
    let over = r#"{"Meta":[[[]]],"Code":200,"Error":null,"IsMult":false,"Data":{"Data":{"Content":"ok","CataParaCount":0}}}"#;
    let err = decode_with_limits(over.as_bytes(), InputFormat::JsonStrict, &limits).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::JsonDepth));
    assert_eq!(err.offset(), over.find("[[[").unwrap() + 2);

    let shallow = Limits {
        max_json_depth: 2,
        ..Limits::default()
    };
    let source = wrap("ok");
    let err = decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &shallow).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::JsonDepth));
    assert_eq!(
        err.offset(),
        source.find(CONTENT_KEY).unwrap() + CONTENT_KEY.rfind('{').unwrap()
    );

    let zero = Limits {
        max_json_depth: 0,
        ..Limits::default()
    };
    let err =
        decode_with_limits(wrap("ok").as_bytes(), InputFormat::JsonStrict, &zero).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::JsonDepth));
    assert_eq!(err.offset(), 0);
}

#[test]
fn default_limits_match_the_contract() {
    assert_eq!(DEFAULT_MAX_SOURCE_BYTES, 64 * 1024 * 1024);
    assert_eq!(DEFAULT_MAX_CONTENT_BYTES, 16 * 1024 * 1024);
    assert_eq!(DEFAULT_MAX_SPAN_MAP_BYTES, 32 * 1024 * 1024);
    assert_eq!(DEFAULT_MAX_JSON_DEPTH, 32);
    assert_eq!(MapSegment::ACCOUNTED_BYTES, 32);
    let limits = Limits::default();
    assert_eq!(limits.max_source_bytes, DEFAULT_MAX_SOURCE_BYTES);
    assert_eq!(limits.max_content_bytes, DEFAULT_MAX_CONTENT_BYTES);
    assert_eq!(limits.max_span_map_bytes, DEFAULT_MAX_SPAN_MAP_BYTES);
    assert_eq!(limits.max_json_depth, DEFAULT_MAX_JSON_DEPTH);
}

#[test]
fn source_limit_checks_length_before_utf8_and_accepts_exact_default() {
    let custom = Limits {
        max_source_bytes: 10,
        ..Limits::default()
    };
    assert!(decode_with_limits(b"0123456789", InputFormat::HtmlFragment, &custom).is_ok());
    let invalid_over = [0xFFu8; 11];
    let err = decode_with_limits(&invalid_over, InputFormat::HtmlFragment, &custom).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SourceBytes));
    assert_eq!(err.offset(), 10);

    let exact = big_source(DEFAULT_MAX_SOURCE_BYTES);
    let decoded = decode(&exact, InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content(), "x");
    drop(exact);

    let over = big_source(DEFAULT_MAX_SOURCE_BYTES + 1);
    let err = decode(&over, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SourceBytes));
    assert_eq!(err.offset(), DEFAULT_MAX_SOURCE_BYTES);
}

#[test]
fn content_limit_boundaries_use_default_and_small_budgets() {
    let (exact_source, content_at) = padded_content(DEFAULT_MAX_CONTENT_BYTES);
    let decoded = decode(&exact_source, InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content().len(), DEFAULT_MAX_CONTENT_BYTES);
    assert_eq!(decoded.source_map().segments().len(), 1);
    drop(exact_source);

    let (over_source, over_at) = padded_content(DEFAULT_MAX_CONTENT_BYTES + 1);
    let err = decode(&over_source, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::ContentBytes));
    assert_eq!(err.offset(), over_at + DEFAULT_MAX_CONTENT_BYTES);
    assert_eq!(content_at, over_at);
    drop(over_source);

    let small = Limits {
        max_content_bytes: 4,
        ..Limits::default()
    };
    let source = wrap(r"ab\u00E9");
    let decoded = decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &small).unwrap();
    assert_eq!(decoded.content(), "ab\u{00E9}");
    assert_eq!(decoded.content().len(), 4);

    let source = wrap(r"ab\u00E9c");
    let inner = content_start(&source);
    let err = decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &small).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::ContentBytes));
    assert_eq!(err.offset(), inner + 8);

    let fragment_limits = Limits {
        max_content_bytes: 5,
        ..Limits::default()
    };
    let err =
        decode_with_limits(b"123456", InputFormat::HtmlFragment, &fragment_limits).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::ContentBytes));
    assert_eq!(err.offset(), 5);
}

#[test]
fn span_map_budget_accepts_exact_32_mib_and_rejects_one_more() {
    let max_segments = DEFAULT_MAX_SPAN_MAP_BYTES / MapSegment::ACCOUNTED_BYTES;
    assert_eq!(max_segments, 1_048_576);

    let (source, content_at) = escaped_content(max_segments);
    let decoded = decode(&source, InputFormat::JsonStrict).unwrap();
    assert_eq!(decoded.content().len(), max_segments);
    assert_eq!(decoded.source_map().segments().len(), max_segments);
    assert_eq!(
        decoded.source_map().accounted_bytes(),
        DEFAULT_MAX_SPAN_MAP_BYTES
    );
    drop(decoded);
    drop(source);

    let (over_source, over_at) = escaped_content(max_segments + 1);
    let err = decode(&over_source, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SpanMapBytes));
    assert_eq!(err.offset(), over_at + max_segments * 2);
    assert_eq!(content_at, over_at);
    drop(over_source);

    let (crlf_source, crlf_at) = crlf_content(max_segments);
    let decoded = decode(&crlf_source, InputFormat::JsonContentNewlines).unwrap();
    assert_eq!(decoded.content().len(), max_segments);
    assert_eq!(decoded.source_map().segments().len(), max_segments);
    assert_eq!(
        decoded.source_map().accounted_bytes(),
        DEFAULT_MAX_SPAN_MAP_BYTES
    );
    assert_eq!(decoded.newline_warning().unwrap().count, max_segments);
    drop(decoded);
    drop(crlf_source);

    let (crlf_over, crlf_over_at) = crlf_content(max_segments + 1);
    let err = decode(&crlf_over, InputFormat::JsonContentNewlines).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SpanMapBytes));
    assert_eq!(err.offset(), crlf_over_at + max_segments * 2);
    assert_eq!(crlf_at, crlf_over_at);
}

#[test]
fn small_map_budgets_and_extreme_limits_do_not_overflow() {
    let two_segments = Limits {
        max_span_map_bytes: 64,
        ..Limits::default()
    };
    let source = wrap(r"a\n");
    let decoded =
        decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &two_segments).unwrap();
    assert_eq!(decoded.content(), "a\n");
    assert_eq!(decoded.source_map().segments().len(), 2);
    assert_eq!(decoded.source_map().accounted_bytes(), 64);

    let source = wrap(r"a\nb");
    let err =
        decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &two_segments).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SpanMapBytes));

    let zero_map = Limits {
        max_span_map_bytes: 0,
        ..Limits::default()
    };
    let source = wrap("a");
    let err =
        decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &zero_map).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SpanMapBytes));
    assert_eq!(err.offset(), content_start(&source));
    let err = decode_with_limits(b"abc", InputFormat::HtmlFragment, &zero_map).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Limit(LimitKind::SpanMapBytes));
    assert_eq!(err.offset(), 0);

    let extreme = Limits {
        max_source_bytes: usize::MAX,
        max_content_bytes: usize::MAX,
        max_span_map_bytes: usize::MAX,
        max_json_depth: usize::MAX,
    };
    let source = wrap(r"a\nb");
    let decoded = decode_with_limits(source.as_bytes(), InputFormat::JsonStrict, &extreme).unwrap();
    assert_eq!(decoded.content(), "a\nb");
    assert_eq!(
        decoded.source_map().source_span(span(0, usize::MAX)),
        Err(MapRangeError::OutOfBounds { offset: usize::MAX })
    );
    assert_eq!(SourceSpan::new(5, 4), None);
    assert_eq!(span(5, 5).len(), 0);
    assert!(span(5, 5).is_empty());
}

#[test]
fn raw_fragment_utf8_and_empty_input_errors() {
    assert_eq!(
        decode(b"", InputFormat::HtmlFragment).unwrap_err().kind(),
        ErrorKind::EmptyInput
    );
    let invalid = b"<p>\xFF</p>";
    let err = decode(invalid, InputFormat::HtmlFragment).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidUtf8);
    assert_eq!(err.offset(), 3);

    let source = wrap("ok");
    let invalid_json = source.as_bytes().to_vec();
    assert!(decode(&invalid_json, InputFormat::JsonStrict).is_ok());
    let mut broken = invalid_json.clone();
    let marker = broken.iter().position(|&b| b == b'o').unwrap();
    broken[marker] = 0xFF;
    let err = decode(&broken, InputFormat::JsonStrict).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidUtf8);
    assert_eq!(err.offset(), marker);
}

#[test]
fn errors_never_echo_input_bodies() {
    let marker = "TOPSECRET";
    let long_marker = "TOPSECRET".repeat(80);
    let cases: Vec<(Vec<u8>, InputFormat)> = vec![
        (
            format!(r#"{{"Code":200,"Error":null,"IsMult":false,"Data":{{"Data":{{"Content":"{long_marker}","Content":"dup","CataParaCount":0}}}}}}"#).into_bytes(),
            InputFormat::JsonStrict,
        ),
        (
            format!(r#"{{"Code":"{long_marker}","Error":null,"IsMult":false,"Data":{{"Data":{{"Content":"ok","CataParaCount":0}}}}}}"#).into_bytes(),
            InputFormat::JsonStrict,
        ),
        (
            wrap(&format!("{long_marker}\nrest")).into_bytes(),
            InputFormat::JsonStrict,
        ),
        (
            format!("{}{long_marker}", wrap("ok")).into_bytes(),
            InputFormat::JsonStrict,
        ),
        (
            wrap(&format!("{long_marker}\\uD83D")).into_bytes(),
            InputFormat::JsonStrict,
        ),
    ];
    for (input, format) in cases {
        let err: DecodeError = decode(&input, format).unwrap_err();
        let text = err.to_string();
        assert!(!text.contains(marker), "error echoed input: {text}");
        assert!(text.len() < 120, "error message too long: {text}");
        assert!(text.contains("byte"));
    }
}
