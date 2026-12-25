use inkfacet_content::{Block, ContentId, Error, ErrorKind, ImagePath, Inline, parse};

const IDENTICAL_SENTENCE: &str = "同一句话在版面里出现两次，身份却由作者显式指定。";

const SAMPLE: &str = r#"## 第一节 缘起 {#sec-intro}

同一句话在版面里出现两次，身份却由作者显式指定。[第二节的推导](#sec-proof)给出了图与公式。 {#p-open}

:::note {#note-terms}
注释只出现一次，并回指[第一节的起点](#sec-intro)。
:::

![弦与弦心距示意图](images/chord.png) {#fig-chord}

## 第二节 推导 {#sec-proof}

$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt="a squared plus b squared equals c squared"}

同一句话在版面里出现两次，身份却由作者显式指定。[第一节](#sec-intro)解释了为什么两处同文各有编号。 {#p-close}
"#;

fn parse_error(source: &str) -> Error {
    parse(source).expect_err("expected the document to be rejected")
}

fn document_with_block(block: &str) -> String {
    format!("## 标题 {{#sec}}\n\n{block}\n")
}

fn assert_syntax_error(source: &str) {
    let error = parse_error(source);
    assert!(
        matches!(error.kind, ErrorKind::Syntax { .. }),
        "expected syntax error, got {error}"
    );
    assert!(
        error.span.slice(source).is_some(),
        "span must be a UTF-8 slice"
    );
}

#[test]
fn parses_original_chinese_sample_with_explicit_stable_ids_and_spans() {
    let document = parse(SAMPLE).expect("sample should parse");
    assert_eq!(document.sections.len(), 2);

    let intro = document.section("sec-intro").expect("first section");
    assert_eq!(intro.id.as_str(), "sec-intro");
    assert_eq!(intro.title, "第一节 缘起");
    assert_eq!(intro.blocks.len(), 3);
    let intro_span = intro.span.slice(SAMPLE).expect("section span");
    assert!(intro_span.starts_with("## 第一节 缘起 {#sec-intro}"));
    assert!(intro_span.ends_with("![弦与弦心距示意图](images/chord.png) {#fig-chord}"));

    let Block::Paragraph(first_paragraph) = &intro.blocks[0] else {
        panic!("first block should be a paragraph");
    };
    assert_eq!(first_paragraph.id.as_str(), "p-open");
    let first_text = match &first_paragraph.content[0] {
        Inline::Text { text, span } => {
            assert_eq!(text, IDENTICAL_SENTENCE);
            assert_eq!(span.slice(SAMPLE), Some(IDENTICAL_SENTENCE));
            assert_eq!(span.len(), IDENTICAL_SENTENCE.len());
            span
        }
        other => panic!("expected text, got {other:?}"),
    };
    let first_reference = match &first_paragraph.content[1] {
        Inline::Reference {
            label,
            target,
            span,
        } => {
            assert_eq!(label, "第二节的推导");
            assert_eq!(target.as_str(), "sec-proof");
            assert_eq!(span.slice(SAMPLE), Some("[第二节的推导](#sec-proof)"));
            span
        }
        other => panic!("expected reference, got {other:?}"),
    };
    let tail = match &first_paragraph.content[2] {
        Inline::Text { text, span } => {
            assert_eq!(text, "给出了图与公式。");
            assert_eq!(span.slice(SAMPLE), Some(text.as_str()));
            span
        }
        other => panic!("expected trailing text, got {other:?}"),
    };
    assert!(first_text.end <= first_reference.start);
    assert!(first_reference.end <= tail.start);
    let first_span = first_paragraph.span.slice(SAMPLE).expect("paragraph span");
    assert!(first_span.starts_with(IDENTICAL_SENTENCE));
    assert!(first_span.ends_with("{#p-open}"));

    let Block::Note(note) = &intro.blocks[1] else {
        panic!("second block should be a note");
    };
    assert_eq!(note.id.as_str(), "note-terms");
    let note_span = note.span.slice(SAMPLE).expect("note span");
    assert!(note_span.starts_with(":::note {#note-terms}"));
    assert!(note_span.ends_with(":::"));
    let Inline::Reference {
        label,
        target,
        span: note_ref_span,
    } = &note.content[1]
    else {
        panic!("note should contain a reference");
    };
    assert_eq!(label, "第一节的起点");
    assert_eq!(target.as_str(), "sec-intro");
    assert_eq!(
        note_ref_span.slice(SAMPLE),
        Some("[第一节的起点](#sec-intro)")
    );

    let Block::Figure(figure) = &intro.blocks[2] else {
        panic!("third block should be a figure");
    };
    assert_eq!(figure.id.as_str(), "fig-chord");
    assert_eq!(figure.alt, "弦与弦心距示意图");
    assert_eq!(figure.path.as_str(), "images/chord.png");
    assert_eq!(
        figure.span.slice(SAMPLE),
        Some("![弦与弦心距示意图](images/chord.png) {#fig-chord}")
    );

    let proof = document.section("sec-proof").expect("second section");
    assert_eq!(proof.id.as_str(), "sec-proof");
    assert_eq!(proof.title, "第二节 推导");
    assert_eq!(proof.blocks.len(), 2);
    let proof_span = proof.span.slice(SAMPLE).expect("second section span");
    assert!(proof_span.starts_with("## 第二节 推导 {#sec-proof}"));
    assert!(proof_span.ends_with("{#p-close}"));

    let Block::Formula(formula) = &proof.blocks[0] else {
        panic!("first block of second section should be a formula");
    };
    assert_eq!(formula.id.as_str(), "eq-pythagoras");
    assert_eq!(formula.source, "a^2 + b^2 = c^2");
    assert_eq!(formula.alt, "a squared plus b squared equals c squared");
    assert_eq!(
        formula.span.slice(SAMPLE),
        Some(
            "$$ a^2 + b^2 = c^2 $$ {#eq-pythagoras alt=\"a squared plus b squared equals c squared\"}"
        )
    );

    let Block::Paragraph(second_paragraph) = &proof.blocks[1] else {
        panic!("second block of second section should be a paragraph");
    };
    assert_eq!(second_paragraph.id.as_str(), "p-close");
    assert_eq!(&second_paragraph.id, proof.blocks[1].id());
    let second_text = match &second_paragraph.content[0] {
        Inline::Text { text, span } => {
            assert_eq!(text, IDENTICAL_SENTENCE);
            assert_eq!(span.slice(SAMPLE), Some(IDENTICAL_SENTENCE));
            span
        }
        other => panic!("expected identical text, got {other:?}"),
    };
    assert_ne!(first_paragraph.id, second_paragraph.id);
    assert!(first_text.end <= second_text.start);
    assert_eq!(first_text.slice(SAMPLE), second_text.slice(SAMPLE));
    assert!(second_paragraph.span.slice(SAMPLE).is_some_and(|slice| {
        slice.starts_with(IDENTICAL_SENTENCE) && slice.ends_with("{#p-close}")
    }));
    let Inline::Reference {
        label,
        target,
        span: back_reference_span,
    } = &second_paragraph.content[1]
    else {
        panic!("second paragraph should refer back to the first section");
    };
    assert_eq!(label, "第一节");
    assert_eq!(target.as_str(), "sec-intro");
    assert_eq!(
        back_reference_span.slice(SAMPLE),
        Some("[第一节](#sec-intro)")
    );
    let second_tail = match &second_paragraph.content[2] {
        Inline::Text { text, span } => {
            assert_eq!(text, "解释了为什么两处同文各有编号。");
            assert_eq!(span.slice(SAMPLE), Some(text.as_str()));
            span
        }
        other => panic!("expected trailing text, got {other:?}"),
    };
    assert!(second_text.end <= back_reference_span.start);
    assert!(back_reference_span.end <= second_tail.start);

    assert_eq!(SAMPLE.matches(IDENTICAL_SENTENCE).count(), 2);
}

#[test]
fn content_ids_and_image_paths_are_validated_directly() {
    for valid in ["a", "sec-1", "fig_chord", "A1"] {
        let id = ContentId::new(valid).expect("valid ID");
        assert_eq!(id.as_str(), valid);
        assert_eq!(valid.parse::<ContentId>().expect("FromStr").as_str(), valid);
    }
    for invalid in ["", "1sec", "-sec", "sec one", "sec/one", "sec.one", "中文"] {
        assert!(
            ContentId::new(invalid).is_err(),
            "{invalid:?} must be rejected"
        );
    }

    assert_eq!(
        ImagePath::new("images/chord_01.png")
            .expect("controlled relative path")
            .as_str(),
        "images/chord_01.png"
    );
    for invalid in [
        "",
        "/absolute.png",
        "../escape.png",
        "images/../escape.png",
        "images/./plate.png",
        "images//plate.png",
        "images\\plate.png",
        "https://example.com/plate.png",
        "C:/plate.png",
        "images/plate.png?raw=1",
        "images/.hidden/plate.png",
        "images/ /plate.png",
    ] {
        assert!(
            ImagePath::new(invalid).is_err(),
            "{invalid:?} must be rejected"
        );
    }
}

#[test]
fn accepts_forward_references_and_additional_restricted_formula_forms() {
    let source = r#"## 第一节 {#start}

前向引用见[结论](#end)。 {#p-start}

$$ sqrt(x^2 + y^2) <= 10 $$ {#eq-root alt="两数平方和的开方不超过十"}

## 第二节 {#end}

$$ S = 1/2 * b * h $$ {#eq-area alt="面积等于二分之一底乘高"}

$$ x_1 + {x^2} / 2 >= 0 $$ {#eq-more alt="x 下标一加 x 平方除以二大于等于零"}

结尾段。 {#p-end}
"#;
    let document = parse(source).expect("forward reference and formulas should parse");
    let first = document.section("start").expect("first section");
    let Block::Paragraph(paragraph) = &first.blocks[0] else {
        panic!("expected paragraph");
    };
    let Inline::Reference { target, .. } = &paragraph.content[1] else {
        panic!("expected forward reference");
    };
    assert_eq!(target.as_str(), "end");
    assert_eq!(document.sections.len(), 2);
    assert_eq!(document.sections[1].blocks.len(), 3);
}

#[test]
fn rejects_missing_ids_for_each_semantic_element() {
    let cases = [
        ("## 没有编号\n".to_string(), "section"),
        (document_with_block("没有显式编号的段落。"), "paragraph"),
        (document_with_block(":::note\n注释正文。\n:::"), "note"),
        (document_with_block("![图](images/plate.png)"), "figure"),
        (document_with_block("$$ x + 1 $$"), "formula"),
    ];
    for (source, element) in cases {
        let error = parse_error(&source);
        assert!(
            matches!(
                &error.kind,
                ErrorKind::MissingId { element: got } if *got == element
            ),
            "expected missing {element} ID, got {error}"
        );
        assert!(error.span.slice(&source).is_some());
    }
}

#[test]
fn rejects_invalid_ids() {
    let cases = [
        ("## 标题 {#1bad}\n".to_string(), "1bad"),
        (document_with_block("正文没有井号 {p-one}"), "p-one"),
        (document_with_block("正文含空格 {#bad id}"), "bad id"),
        (document_with_block("$$ x $$ {#1eq alt=\"说明\"}"), "1eq"),
        (
            document_with_block("前文[引用](#bad target)后文。 {#p}"),
            "bad target",
        ),
    ];
    for (source, value) in cases {
        let error = parse_error(&source);
        assert!(
            matches!(&error.kind, ErrorKind::InvalidId { value: got } if got == value),
            "expected invalid ID {value:?}, got {error}"
        );
        assert!(error.span.slice(&source).is_some());
    }
}

#[test]
fn rejects_duplicate_ids_including_across_elements() {
    let source = "## 标题 {#sec}\n\n第一段。 {#dup}\n\n第二段。 {#dup}\n";
    let error = parse_error(source);
    match &error.kind {
        ErrorKind::DuplicateId { id } => assert_eq!(id.as_str(), "dup"),
        other => panic!("expected duplicate ID, got {other:?}"),
    }
    assert!(
        error
            .span
            .slice(source)
            .is_some_and(|slice| slice.starts_with("第二段。"))
    );

    let source = "## 标题 {#shared}\n\n![图](images/plate.png) {#shared}\n";
    let error = parse_error(source);
    assert!(
        matches!(&error.kind, ErrorKind::DuplicateId { id } if id.as_str() == "shared"),
        "got {error}"
    );
    assert!(
        error
            .span
            .slice(source)
            .is_some_and(|slice| slice.starts_with("![图]"))
    );
}

#[test]
fn rejects_dangling_references_even_when_target_is_a_paragraph() {
    let source = "## 标题 {#sec}\n\n前文[不存在的节](#sec-missing)后文。 {#p}\n";
    let error = parse_error(source);
    match &error.kind {
        ErrorKind::DanglingReference { target } => {
            assert_eq!(target.as_str(), "sec-missing");
        }
        other => panic!("expected dangling reference, got {other:?}"),
    }
    assert_eq!(error.span.slice(source), Some("[不存在的节](#sec-missing)"));

    let source = "## 标题 {#sec}\n\n见[某个段落](#p-target)。 {#p-target}\n";
    let error = parse_error(source);
    assert!(
        matches!(
            &error.kind,
            ErrorKind::DanglingReference { target } if target.as_str() == "p-target"
        ),
        "references must resolve to sections, got {error}"
    );

    let source = "## 标题 {#sec}\n\n:::note {#n}\n注释中的[坏引用](#ghost)。\n:::\n";
    let error = parse_error(source);
    assert!(
        matches!(
            &error.kind,
            ErrorKind::DanglingReference { target } if target.as_str() == "ghost"
        ),
        "note references must also resolve, got {error}"
    );
}

#[test]
fn rejects_unsafe_image_paths() {
    let unsafe_paths = [
        "",
        "../secret.png",
        "images/../secret.png",
        "images/./plate.png",
        "images./plate.png",
        "images/.hidden/plate.png",
        "/etc/passwd.png",
        "images\\plate.png",
        "C:/plate.png",
        "https://example.com/plate.png",
        "images//plate.png",
        "images/plate.png?raw=1",
        "images/plate.png#frag",
        "images/ /plate.png",
    ];
    for path in unsafe_paths {
        let source = document_with_block(&format!("![图]({path}) {{#fig}}"));
        let error = parse_error(&source);
        assert!(
            matches!(&error.kind, ErrorKind::UnsafeImagePath { path: got } if got == path),
            "expected unsafe path {path:?}, got {error}"
        );
        assert!(error.span.slice(&source).is_some());
    }
}

#[test]
fn rejects_invalid_restricted_formulas_and_missing_alt_text() {
    for expression in [
        "a +",
        "(a + b",
        "a ^",
        "a b",
        "\\frac{a}{b}",
        "x @ y",
        "x..y",
        "sqrt()",
        "x ≤ 1",
    ] {
        let source = document_with_block(&format!("$$ {expression} $$ {{#eq alt=\"说明\"}}"));
        let error = parse_error(&source);
        assert!(
            matches!(error.kind, ErrorKind::InvalidFormula),
            "expression {expression:?} should be invalid, got {error}"
        );
        assert!(error.span.slice(&source).is_some());
    }

    let source = document_with_block("$$ $$ {#eq alt=\"说明\"}");
    assert!(matches!(
        parse_error(&source).kind,
        ErrorKind::InvalidFormula
    ));

    for attributes in ["{#eq}", "{#eq alt=\"\"}", "{#eq alt=\"   \"}"] {
        let source = document_with_block(&format!("$$ x + 1 $$ {attributes}"));
        let error = parse_error(&source);
        assert!(
            matches!(error.kind, ErrorKind::MissingFormulaAlt),
            "expected missing alt for {attributes}, got {error}"
        );
    }

    let source = document_with_block("$$ x + 1 $$ {#eq title=\"说明\"}");
    assert_syntax_error(&source);

    let source = document_with_block("$$ x + 1 $$ {eq alt=\"说明\"}");
    assert!(matches!(
        parse_error(&source).kind,
        ErrorKind::InvalidId { .. }
    ));
}

#[test]
fn rejects_malformed_blocks_and_references() {
    assert_syntax_error("");
    assert_syntax_error("只有正文。 {#p}\n");
    assert_syntax_error("## {#sec}\n");
    assert_syntax_error(&document_with_block(":::note {#n}\n注释正文。"));
    assert_syntax_error(&document_with_block(":::note {#n}\n\n:::"));
    assert_syntax_error(&document_with_block("普通段落 {#p}\n:::"));
    assert_syntax_error(&document_with_block("前文[残缺 {#p}"));
    assert_syntax_error(&document_with_block("[](#sec) {#p}"));
    assert_syntax_error(&document_with_block("[文字](sec) {#p}"));
    assert_syntax_error(&document_with_block("![图](images/plate.png {#fig}"));
    assert_syntax_error(&document_with_block("![ ](images/plate.png) {#fig}"));
    assert_syntax_error(&document_with_block("$$ x {#eq alt=\"说明\"}"));
}

#[test]
fn multiline_crlf_text_keeps_exact_byte_spans() {
    let source =
        "## 标题 {#sec}\r\n\r\n第一行\r\n第二行[后节](#next)\r\n{#pid}\r\n\r\n## 后节 {#next}\r\n";
    let document = parse(source).expect("CRLF document should parse");
    let paragraph = match &document.sections[0].blocks[0] {
        Block::Paragraph(paragraph) => paragraph,
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert_eq!(paragraph.id.as_str(), "pid");
    let Inline::Text { text, span } = &paragraph.content[0] else {
        panic!("expected leading multiline text");
    };
    assert_eq!(text, "第一行\r\n第二行");
    assert_eq!(span.slice(source), Some(text.as_str()));
    let Inline::Reference { span, .. } = &paragraph.content[1] else {
        panic!("expected reference");
    };
    assert_eq!(span.slice(source), Some("[后节](#next)"));
    let paragraph_slice = paragraph.span.slice(source).expect("paragraph span");
    assert!(paragraph_slice.starts_with("第一行"));
    assert!(paragraph_slice.ends_with("{#pid}"));
    assert!(document.section("next").is_some());
}
