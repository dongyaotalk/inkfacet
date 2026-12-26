use inkfacet_content::{
    BinaryOp, Block, ContentId, Error, ErrorKind, FormulaExpr, GroupDelimiter, ImagePath, Inline,
    MAX_FORMULA_BYTES, MAX_FORMULA_DEPTH, MAX_POINT_LABELS, MathFunction, UnaryOp, parse,
};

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

fn check_formula(expression: &str, accepted: bool) {
    let line = format!("$$ {expression} $$ {{#eq alt=\"说明\"}}");
    let source = document_with_block(&line);
    match parse(&source) {
        Ok(_) => assert!(accepted, "unexpectedly accepted {} bytes", expression.len()),
        Err(error) => {
            assert!(!accepted, "rejected {} bytes: {error}", expression.len());
            assert_eq!(error.kind, ErrorKind::InvalidFormula);
            assert_eq!(error.span.slice(&source), Some(line.as_str()));
        }
    }
}

#[test]
fn formula_height_counts_left_chains_and_combined_subtrees() {
    for (depth, accepted) in [(32, true), (33, false)] {
        for op in ["+", "*", "-", "/"] {
            check_formula(&format!("x{}", format!("{op}x").repeat(depth)), accepted);
        }
        check_formula(&format!("x*y{}", "+z".repeat(depth - 1)), accepted);
        check_formula(&format!("{}x_i", "-".repeat(depth - 1)), accepted);
        check_formula(
            &format!("{}x{}", "{".repeat(depth), "}".repeat(depth)),
            accepted,
        );
    }
    for pair in ["+x", "*x", "+x*y"] {
        check_formula(&format!("x{}", pair.repeat(4000)), false);
    }
}

#[test]
fn formula_source_budget_includes_internal_whitespace() {
    let exact = format!("a+{}b", " ".repeat(16 * 1024 - 3));
    check_formula(&exact, true);
    check_formula(&format!("{exact}1"), false);
}

#[test]
fn formula_node_budget_is_independent_of_height() {
    // Nine doublings give 512 leaves and 511 fraction nodes.
    let mut tree = "x".to_string();
    for _ in 0..9 {
        tree = format!("frac({tree},{tree})");
    }
    check_formula(&format!("-{tree}"), true);
    check_formula(&format!("--{tree}"), false);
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
    let square = |name: &str| FormulaExpr::Script {
        base: Box::new(FormulaExpr::Identifier(name.to_string())),
        sub: None,
        sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
    };
    assert_eq!(
        formula.expr,
        FormulaExpr::Binary {
            op: BinaryOp::Equal,
            left: Box::new(FormulaExpr::Binary {
                op: BinaryOp::Add,
                left: Box::new(square("a")),
                right: Box::new(square("b")),
            }),
            right: Box::new(square("c")),
        }
    );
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
    let second = document.section("end").expect("second section");
    assert_eq!(document.sections.len(), 2);
    assert_eq!(second.blocks.len(), 3);
    let Block::Formula(root) = &first.blocks[1] else {
        panic!("expected root formula");
    };
    assert_eq!(
        root.expr,
        FormulaExpr::Binary {
            op: BinaryOp::LessEqual,
            left: Box::new(FormulaExpr::Sqrt(Box::new(FormulaExpr::Binary {
                op: BinaryOp::Add,
                left: Box::new(FormulaExpr::Script {
                    base: Box::new(FormulaExpr::Identifier("x".to_string())),
                    sub: None,
                    sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
                }),
                right: Box::new(FormulaExpr::Script {
                    base: Box::new(FormulaExpr::Identifier("y".to_string())),
                    sub: None,
                    sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
                }),
            }))),
            right: Box::new(FormulaExpr::Number("10".to_string())),
        }
    );
    let Block::Formula(more) = &second.blocks[1] else {
        panic!("expected comparison formula");
    };
    assert_eq!(
        more.expr,
        FormulaExpr::Binary {
            op: BinaryOp::GreaterEqual,
            left: Box::new(FormulaExpr::Binary {
                op: BinaryOp::Add,
                left: Box::new(FormulaExpr::Script {
                    base: Box::new(FormulaExpr::Identifier("x".to_string())),
                    sub: Some(Box::new(FormulaExpr::Number("1".to_string()))),
                    sup: None,
                }),
                right: Box::new(FormulaExpr::Binary {
                    op: BinaryOp::Divide,
                    left: Box::new(FormulaExpr::Group {
                        delimiter: GroupDelimiter::Braces,
                        expr: Box::new(FormulaExpr::Script {
                            base: Box::new(FormulaExpr::Identifier("x".to_string())),
                            sub: None,
                            sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
                        }),
                    }),
                    right: Box::new(FormulaExpr::Number("2".to_string())),
                }),
            }),
            right: Box::new(FormulaExpr::Number("0".to_string())),
        }
    );
}

fn collect_math_functions(expr: &FormulaExpr, found: &mut Vec<MathFunction>) {
    match expr {
        FormulaExpr::Number(_) | FormulaExpr::Identifier(_) => {}
        FormulaExpr::Unary { operand, .. } => collect_math_functions(operand, found),
        FormulaExpr::Binary { left, right, .. } => {
            collect_math_functions(left, found);
            collect_math_functions(right, found);
        }
        FormulaExpr::Script { base, sub, sup } => {
            collect_math_functions(base, found);
            if let Some(sub) = sub {
                collect_math_functions(sub, found);
            }
            if let Some(sup) = sup {
                collect_math_functions(sup, found);
            }
        }
        FormulaExpr::Group { expr, .. } | FormulaExpr::Sqrt(expr) => {
            collect_math_functions(expr, found);
        }
        FormulaExpr::Fraction {
            numerator,
            denominator,
        } => {
            collect_math_functions(numerator, found);
            collect_math_functions(denominator, found);
        }
        FormulaExpr::Function { name, argument } => {
            found.push(*name);
            collect_math_functions(argument, found);
        }
        FormulaExpr::RelationChain { terms, .. } => {
            for term in terms {
                collect_math_functions(term, found);
            }
        }
        FormulaExpr::Apply { argument, .. } => collect_math_functions(argument, found),
        FormulaExpr::Sum {
            lower, upper, body, ..
        } => {
            collect_math_functions(lower, found);
            collect_math_functions(upper, found);
            collect_math_functions(body, found);
        }
        FormulaExpr::Points(_) => {}
    }
}

#[test]
fn lowers_restricted_formulas_into_typed_owned_ast() {
    let source = r#"## 公式 {#sec-formulas}

$$ sqrt(r^2 - d^2) $$ {#eq-root alt="半径与弦心距"}

$$ frac(a_1 + a_2, 2) $$ {#eq-mean alt="平均值"}

$$ x_i^2 $$ {#eq-sub-sup alt="下标后上标"}

$$ x^2_i $$ {#eq-sup-sub alt="上标后下标"}

$$ sin(x) + cos(x) + tan(x) + log(x) + ln(x) + exp(x) + abs(x) $$ {#eq-functions alt="函数"}

$$ -x + +2.5 * (a - b) $$ {#eq-unary alt="符号与小数"}
"#;
    let document = parse(source).expect("all restricted AST forms should parse");
    let blocks = &document
        .section("sec-formulas")
        .expect("formula section")
        .blocks;
    let formulas: Vec<_> = blocks
        .iter()
        .map(|block| match block {
            Block::Formula(formula) => formula,
            other => panic!("expected formula, got {other:?}"),
        })
        .collect();
    assert_eq!(formulas.len(), 6);
    assert_eq!(formulas[0].source, "sqrt(r^2 - d^2)");
    assert_eq!(
        formulas[0].expr,
        FormulaExpr::Sqrt(Box::new(FormulaExpr::Binary {
            op: BinaryOp::Subtract,
            left: Box::new(FormulaExpr::Script {
                base: Box::new(FormulaExpr::Identifier("r".to_string())),
                sub: None,
                sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
            }),
            right: Box::new(FormulaExpr::Script {
                base: Box::new(FormulaExpr::Identifier("d".to_string())),
                sub: None,
                sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
            }),
        }))
    );

    let subscripted_a = || FormulaExpr::Script {
        base: Box::new(FormulaExpr::Identifier("a".to_string())),
        sub: Some(Box::new(FormulaExpr::Number("1".to_string()))),
        sup: None,
    };
    let subscripted_a_two = FormulaExpr::Script {
        base: Box::new(FormulaExpr::Identifier("a".to_string())),
        sub: Some(Box::new(FormulaExpr::Number("2".to_string()))),
        sup: None,
    };
    assert_eq!(
        formulas[1].expr,
        FormulaExpr::Fraction {
            numerator: Box::new(FormulaExpr::Binary {
                op: BinaryOp::Add,
                left: Box::new(subscripted_a()),
                right: Box::new(subscripted_a_two),
            }),
            denominator: Box::new(FormulaExpr::Number("2".to_string())),
        }
    );

    let combined_script = FormulaExpr::Script {
        base: Box::new(FormulaExpr::Identifier("x".to_string())),
        sub: Some(Box::new(FormulaExpr::Identifier("i".to_string()))),
        sup: Some(Box::new(FormulaExpr::Number("2".to_string()))),
    };
    assert_eq!(formulas[2].expr, combined_script);
    assert_eq!(formulas[3].expr, combined_script);

    let mut functions = Vec::new();
    collect_math_functions(&formulas[4].expr, &mut functions);
    assert_eq!(
        functions,
        [
            MathFunction::Sin,
            MathFunction::Cos,
            MathFunction::Tan,
            MathFunction::Log,
            MathFunction::Ln,
            MathFunction::Exp,
            MathFunction::Abs,
        ]
    );

    assert_eq!(
        formulas[5].expr,
        FormulaExpr::Binary {
            op: BinaryOp::Add,
            left: Box::new(FormulaExpr::Unary {
                op: UnaryOp::Minus,
                operand: Box::new(FormulaExpr::Identifier("x".to_string())),
            }),
            right: Box::new(FormulaExpr::Binary {
                op: BinaryOp::Multiply,
                left: Box::new(FormulaExpr::Unary {
                    op: UnaryOp::Plus,
                    operand: Box::new(FormulaExpr::Number("2.5".to_string())),
                }),
                right: Box::new(FormulaExpr::Group {
                    delimiter: GroupDelimiter::Parentheses,
                    expr: Box::new(FormulaExpr::Binary {
                        op: BinaryOp::Subtract,
                        left: Box::new(FormulaExpr::Identifier("a".to_string())),
                        right: Box::new(FormulaExpr::Identifier("b".to_string())),
                    }),
                }),
            }),
        }
    );
}

#[test]
fn accepts_controlled_chains_applications_sums_and_points() {
    let source = r#"## 扩展 {#sec-extended}

几何中的点记为 $points(O, M, B)$，并注意 $0 < e < h$。 {#p-extended}

$$ r = frac((L/2)^2 + h^2, 2 * h) = frac(L^2, 8 * h) + frac(h, 2) $$ {#eq-chain alt="连续等式"}

$$ 0 < e < h $$ {#eq-order alt="连续比较"}

$$ apply(r, h + e) - apply(r, h) $$ {#eq-apply alt="函数记号"}

$$ sum(i, 1, n, (y_i - apply(y, x_i))^2) $$ {#eq-sum alt="求和"}

$$ points(O, M, B) $$ {#eq-points alt="点名"}

$$ a <= b <= c $$ {#eq-chain-le alt="小于等于链"}
"#;
    let document = parse(source).expect("extended restricted formulas parse");
    let section = document.section("sec-extended").expect("section");
    let Block::Paragraph(paragraph) = &section.blocks[0] else {
        panic!("expected paragraph");
    };
    let Inline::Math {
        source: points_source,
        alt: points_alt,
        expr: points_expr,
        span: points_span,
    } = &paragraph.content[1]
    else {
        panic!("expected inline points sequence");
    };
    assert_eq!(points_source, "points(O, M, B)");
    assert_eq!(points_alt, "点 O、点 M、点 B");
    assert_eq!(
        points_expr,
        &FormulaExpr::Points(vec!["O".into(), "M".into(), "B".into()])
    );
    assert_eq!(points_span.slice(source), Some("$points(O, M, B)$"));
    let Inline::Math {
        source: order_source,
        alt: order_alt,
        expr: order_expr,
        ..
    } = &paragraph.content[3]
    else {
        panic!("expected inline relation chain");
    };
    assert_eq!(order_source, "0 < e < h");
    assert_eq!(order_alt, "0 小于 e 小于 h");
    assert!(matches!(
        order_expr,
        FormulaExpr::RelationChain { terms, relations }
            if terms.len() == 3 && relations == &[BinaryOp::Less, BinaryOp::Less]
    ));

    let blocks = &section.blocks[1..];
    let formulas: Vec<_> = blocks
        .iter()
        .map(|block| match block {
            Block::Formula(formula) => formula,
            other => panic!("expected formula, got {other:?}"),
        })
        .collect();
    assert_eq!(formulas.len(), 6);
    let FormulaExpr::RelationChain { terms, relations } = &formulas[0].expr else {
        panic!("expected equality chain");
    };
    assert_eq!(terms.len(), 3);
    assert_eq!(relations, &[BinaryOp::Equal, BinaryOp::Equal]);
    assert_eq!(terms[0], FormulaExpr::Identifier("r".into()));
    assert!(matches!(
        &formulas[1].expr,
        FormulaExpr::RelationChain { terms, relations }
            if terms.len() == 3 && relations == &[BinaryOp::Less, BinaryOp::Less]
    ));
    let FormulaExpr::Binary {
        op: BinaryOp::Subtract,
        left,
        right,
    } = &formulas[2].expr
    else {
        panic!("expected subtraction of applications");
    };
    assert_eq!(
        left.as_ref(),
        &FormulaExpr::Apply {
            function: "r".into(),
            argument: Box::new(FormulaExpr::Binary {
                op: BinaryOp::Add,
                left: Box::new(FormulaExpr::Identifier("h".into())),
                right: Box::new(FormulaExpr::Identifier("e".into())),
            }),
        }
    );
    assert_eq!(
        right.as_ref(),
        &FormulaExpr::Apply {
            function: "r".into(),
            argument: Box::new(FormulaExpr::Identifier("h".into())),
        }
    );
    let FormulaExpr::Sum {
        index,
        lower,
        upper,
        body,
    } = &formulas[3].expr
    else {
        panic!("expected summation");
    };
    assert_eq!(index, "i");
    assert_eq!(lower.as_ref(), &FormulaExpr::Number("1".into()));
    assert_eq!(upper.as_ref(), &FormulaExpr::Identifier("n".into()));
    assert!(matches!(
        body.as_ref(),
        FormulaExpr::Script { base, sub: None, sup: Some(sup) }
            if matches!(base.as_ref(), FormulaExpr::Group { .. })
                && sup.as_ref() == &FormulaExpr::Number("2".into())
    ));
    assert_eq!(
        formulas[4].expr,
        FormulaExpr::Points(vec!["O".into(), "M".into(), "B".into()])
    );
    assert!(matches!(
        &formulas[5].expr,
        FormulaExpr::RelationChain { terms, relations }
            if terms.len() == 3
                && relations == &[BinaryOp::LessEqual, BinaryOp::LessEqual]
    ));
}

#[test]
fn rejects_unknown_functions_wrong_arity_duplicate_scripts_and_excess_depth() {
    for expression in [
        "unknown(x)",
        "y(x)",
        "sqrt(x, y)",
        "sqrt()",
        "frac(x)",
        "frac(x, y, z)",
        "frac(, x)",
        "sin()",
        "sin(x, y)",
        "x_i_j",
        "x^2^3",
        "x_i^",
        "1.",
        ".5",
        "x = y < z",
        "a <= b < c",
        "a < b > c",
        "apply(sin, x)",
        "apply(1, x)",
        "apply(y)",
        "apply(y, x, z)",
        "sum(i, 1, n)",
        "sum(i, 1, n, x, y)",
        "sum(1, 1, n, x)",
        "sum(ii, 1, n, x_i)",
        "sum(i, i, n, x_i)",
        "sum(i, 1, n, x)",
        "sum(i, 1, n, x_j)",
        "points(O)",
        "points()",
        "points(O, m)",
        "points(O, MB)",
    ] {
        let source = document_with_block(&format!("$$ {expression} $$ {{#eq alt=\"说明\"}}"));
        let error = parse_error(&source);
        assert!(
            matches!(error.kind, ErrorKind::InvalidFormula),
            "expression {expression:?} should be rejected, got {error}"
        );
    }

    let accepted = format!(
        "$$ {}x{} $$ {{#eq alt=\"说明\"}}",
        "(".repeat(MAX_FORMULA_DEPTH),
        ")".repeat(MAX_FORMULA_DEPTH)
    );
    parse(&document_with_block(&accepted)).expect("maximum nesting depth is accepted");

    for expression in [
        format!(
            "{}x{}",
            "(".repeat(MAX_FORMULA_DEPTH + 1),
            ")".repeat(MAX_FORMULA_DEPTH + 1)
        ),
        format!("{}x", "-".repeat(MAX_FORMULA_DEPTH + 1)),
        format!(
            "{}x{}",
            "sqrt(".repeat(MAX_FORMULA_DEPTH + 1),
            ")".repeat(MAX_FORMULA_DEPTH + 1)
        ),
    ] {
        let source = document_with_block(&format!("$$ {expression} $$ {{#eq alt=\"说明\"}}"));
        let error = parse_error(&source);
        assert!(
            matches!(error.kind, ErrorKind::InvalidFormula),
            "excessively deep expression {expression:?} should be rejected, got {error}"
        );
    }
}

#[test]
fn extended_formula_parameter_and_budget_limits_hold() {
    let labels: Vec<String> = (0..MAX_POINT_LABELS)
        .map(|index| char::from(b'A' + index as u8).to_string())
        .collect();
    check_formula(&format!("points({})", labels.join(", ")), true);
    let mut too_many = labels.clone();
    too_many.push("Q".into());
    check_formula(&format!("points({})", too_many.join(", ")), false);

    for (depth, accepted) in [(MAX_FORMULA_DEPTH, true), (MAX_FORMULA_DEPTH + 1, false)] {
        check_formula(
            &format!("{}y{}", "apply(y, ".repeat(depth), ")".repeat(depth)),
            accepted,
        );
        check_formula(
            &format!("{}i{}", "sum(i, 1, n, ".repeat(depth), ")".repeat(depth)),
            accepted,
        );
    }
    let accepted_chain = vec!["x"; 1023].join(" = ");
    let rejected_chain = vec!["x"; 1024].join(" = ");
    check_formula(&accepted_chain, true);
    check_formula(&rejected_chain, false);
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

const INLINE_SAMPLE: &str = r#"## 第一节 弦长 {#sec-intro}

把弦长记成 $L$，把弓高记成 $h$。[第二节](#sec-proof)中的 $r-h$ 与 $x_i$ 相邻。 {#p-inline}

:::note {#note-inline}
当 $x_i$ 与 $r-h$ 同时出现，$x_i^2$ 仍保持 $x_i$ 不变。 [第一节](#sec-intro)
:::

## 第二节 式子 {#sec-proof}

末段。 {#p-end}
"#;

#[test]
fn parses_inline_math_in_paragraphs_and_notes_with_exact_spans_and_accessible_names() {
    let document = parse(INLINE_SAMPLE).expect("inline math sample parses");
    let section = document.section("sec-intro").expect("section");
    let Block::Paragraph(paragraph) = &section.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.id.as_str(), "p-inline");
    assert_eq!(paragraph.content.len(), 11);

    let Inline::Math {
        source,
        alt,
        expr,
        span,
    } = &paragraph.content[1]
    else {
        panic!("expected first inline math, got {:?}", paragraph.content[1]);
    };
    assert_eq!(source, "L");
    assert_eq!(alt, "L");
    assert_eq!(expr, &FormulaExpr::Identifier("L".to_string()));
    assert_eq!(span.slice(INLINE_SAMPLE), Some("$L$"));

    let Inline::Text {
        text,
        span: text_span,
    } = &paragraph.content[2]
    else {
        panic!("expected text between inline formulas");
    };
    assert_eq!(text, "，把弓高记成 ");
    assert_eq!(text_span.slice(INLINE_SAMPLE), Some(text.as_str()));

    let Inline::Math {
        source, alt, span, ..
    } = &paragraph.content[3]
    else {
        panic!("expected second inline math");
    };
    assert_eq!(source, "h");
    assert_eq!(alt, "h");
    assert_eq!(span.slice(INLINE_SAMPLE), Some("$h$"));

    let Inline::Reference { label, span, .. } = &paragraph.content[5] else {
        panic!("expected reference between text and math");
    };
    assert_eq!(label, "第二节");
    assert_eq!(span.slice(INLINE_SAMPLE), Some("[第二节](#sec-proof)"));

    let Inline::Math {
        source,
        alt,
        expr,
        span,
    } = &paragraph.content[7]
    else {
        panic!("expected subtraction math");
    };
    assert_eq!(source, "r-h");
    assert_eq!(alt, "r 减 h");
    assert_eq!(span.slice(INLINE_SAMPLE), Some("$r-h$"));
    assert_eq!(
        expr,
        &FormulaExpr::Binary {
            op: BinaryOp::Subtract,
            left: Box::new(FormulaExpr::Identifier("r".to_string())),
            right: Box::new(FormulaExpr::Identifier("h".to_string())),
        }
    );

    let Inline::Text { text, .. } = &paragraph.content[8] else {
        panic!("expected text between subtraction and subscript");
    };
    assert_eq!(text, " 与 ");
    let Inline::Math {
        source,
        alt,
        expr,
        span,
    } = &paragraph.content[9]
    else {
        panic!("expected subscript math");
    };
    assert_eq!(source, "x_i");
    assert_eq!(alt, "x_i");
    assert_eq!(span.slice(INLINE_SAMPLE), Some("$x_i$"));
    assert_eq!(
        expr,
        &FormulaExpr::Script {
            base: Box::new(FormulaExpr::Identifier("x".to_string())),
            sub: Some(Box::new(FormulaExpr::Identifier("i".to_string()))),
            sup: None,
        }
    );
    let Inline::Text { text, .. } = &paragraph.content[10] else {
        panic!("expected trailing text after math");
    };
    assert_eq!(text, " 相邻。");
    assert!(
        paragraph
            .span
            .slice(INLINE_SAMPLE)
            .is_some_and(|slice| slice.ends_with("{#p-inline}"))
    );

    let Block::Note(note) = &section.blocks[1] else {
        panic!("expected note");
    };
    assert_eq!(note.id.as_str(), "note-inline");
    let formulas: Vec<_> = note
        .content
        .iter()
        .filter_map(|inline| match inline {
            Inline::Math {
                source, alt, span, ..
            } => Some((source.as_str(), alt.as_str(), *span)),
            _ => None,
        })
        .collect();
    assert_eq!(formulas.len(), 4);
    assert_eq!(formulas[0].0, "x_i");
    assert_eq!(formulas[0].1, "x_i");
    assert_eq!(formulas[0].2.slice(INLINE_SAMPLE), Some("$x_i$"));
    assert_eq!(formulas[1].0, "r-h");
    assert_eq!(formulas[1].1, "r 减 h");
    assert_eq!(formulas[1].2.slice(INLINE_SAMPLE), Some("$r-h$"));
    assert_eq!(formulas[2].0, "x_i^2");
    assert_eq!(formulas[2].1, "x_i^2");
    assert_eq!(formulas[2].2.slice(INLINE_SAMPLE), Some("$x_i^2$"));
    assert_eq!(formulas[3].0, "x_i");
    assert_eq!(formulas[3].2.slice(INLINE_SAMPLE), Some("$x_i$"));
    assert!(matches!(
        note.content.last(),
        Some(Inline::Reference { label, .. }) if label == "第一节"
    ));
}

#[test]
fn inline_math_escapes_dollars_keeps_currency_and_does_not_touch_reference_labels() {
    let escaped = "## 标题 {#sec}\n\n价格 \\$5 与 \\$10，公式 $L$。 {#p}\n";
    let document = parse(escaped).expect("escaped dollars parse");
    let Block::Paragraph(paragraph) = &document.sections[0].blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.content.len(), 3);
    let Inline::Text { text, span } = &paragraph.content[0] else {
        panic!("expected decoded text before math");
    };
    assert_eq!(text, "价格 $5 与 $10，公式 ");
    assert_eq!(span.slice(escaped), Some("价格 \\$5 与 \\$10，公式 "));
    let Inline::Math {
        source, alt, span, ..
    } = &paragraph.content[1]
    else {
        panic!("expected inline math after escaped dollars");
    };
    assert_eq!(source, "L");
    assert_eq!(alt, "L");
    assert_eq!(span.slice(escaped), Some("$L$"));
    assert!(matches!(&paragraph.content[2], Inline::Text { text, .. } if text == "。"));

    let currency_source =
        "## 标题 {#sec}\n\n价格 $5 与 $10 元，另有 $1,000.50 元，公式 $5$。 {#p}\n";
    let document = parse(currency_source).expect("currency text parses");
    let Block::Paragraph(paragraph) = &document.sections[0].blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.content.len(), 3);
    let Inline::Text { text, span } = &paragraph.content[0] else {
        panic!("expected ordinary monetary text");
    };
    assert_eq!(text, "价格 $5 与 $10 元，另有 $1,000.50 元，公式 ");
    assert_eq!(
        span.slice(currency_source),
        Some("价格 $5 与 $10 元，另有 $1,000.50 元，公式 ")
    );
    let Inline::Math { source, alt, .. } = &paragraph.content[1] else {
        panic!("expected explicitly delimited numeric math");
    };
    assert_eq!(source, "5");
    assert_eq!(alt, "5");
    assert!(matches!(&paragraph.content[2], Inline::Text { text, .. } if text == "。"));

    let reference_source = "## 标题 {#sec}\n\n前文[价格 $5$](#sec)后 $  x_i  $。 {#p}\n";
    let document = parse(reference_source).expect("reference labels and padded math parse");
    let Block::Paragraph(paragraph) = &document.sections[0].blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(paragraph.content.len(), 5);
    assert!(matches!(&paragraph.content[0], Inline::Text { text, .. } if text == "前文"));
    let Inline::Reference { label, span, .. } = &paragraph.content[1] else {
        panic!("expected reference second");
    };
    assert_eq!(label, "价格 $5$");
    assert_eq!(span.slice(reference_source), Some("[价格 $5$](#sec)"));
    let Inline::Text { text, .. } = &paragraph.content[2] else {
        panic!("expected text before padded math");
    };
    assert_eq!(text, "后 ");
    let Inline::Math {
        source, alt, span, ..
    } = &paragraph.content[3]
    else {
        panic!("expected padded inline math");
    };
    assert_eq!(source, "x_i");
    assert_eq!(alt, "x_i");
    assert_eq!(span.slice(reference_source), Some("$  x_i  $"));
    assert!(matches!(&paragraph.content[4], Inline::Text { text, .. } if text == "。"));
}

#[test]
fn rejects_malformed_inline_math_delimiters_and_respects_expression_budgets() {
    let syntax_cases = [
        "前文 $x 后文。 {#p}",
        "前文 $ 后文。 {#p}",
        "前文 $$x$$ 后文。 {#p}",
        "前文 $$ 后文。 {#p}",
    ];
    for block in syntax_cases {
        let source = document_with_block(block);
        let error = parse_error(&source);
        assert!(
            matches!(error.kind, ErrorKind::Syntax { .. }),
            "expected syntax error for {block:?}, got {error}"
        );
        assert!(error.span.slice(&source).is_some());
    }

    let invalid_cases = [
        "前文 $ $ 后文。 {#p}",
        "前文 $a +$ 后文。 {#p}",
        "前文 $x_i_j$ 后文。 {#p}",
        "前文 $x$2 后文。 {#p}",
        "前文 $5 + $ 后文。 {#p}",
    ];
    for block in invalid_cases {
        let source = document_with_block(block);
        let error = parse_error(&source);
        assert_eq!(
            error.kind,
            ErrorKind::InvalidFormula,
            "expected invalid formula for {block:?}, got {error}"
        );
        assert!(error.span.slice(&source).is_some());
    }
    let source = document_with_block("前文 $ $ 后文。 {#p}");
    let error = parse_error(&source);
    assert_eq!(error.span.slice(&source), Some("$ $"));

    let exact = format!("a+{}b", " ".repeat(MAX_FORMULA_BYTES - 3));
    let accepted = document_with_block(&format!("前文 $ {exact} $ 后文。 {{#p}}"));
    parse(&accepted).expect("exact inline source byte budget is accepted");
    let over = format!("{exact}1");
    let rejected = document_with_block(&format!("前文 $ {over} $ 后文。 {{#p}}"));
    let error = parse_error(&rejected);
    assert_eq!(error.kind, ErrorKind::InvalidFormula);
    assert_eq!(
        error.span.slice(&rejected),
        Some(format!("$ {over} $").as_str())
    );

    for (depth, accepted) in [(MAX_FORMULA_DEPTH, true), (MAX_FORMULA_DEPTH + 1, false)] {
        let expression = format!("{}x{}", "{".repeat(depth), "}".repeat(depth));
        let source = document_with_block(&format!("前文 ${expression}$ 后文。 {{#p}}"));
        match parse(&source) {
            Ok(_) => assert!(accepted, "depth {depth} should be rejected"),
            Err(error) => {
                assert!(!accepted, "depth {depth} should be accepted: {error}");
                assert_eq!(error.kind, ErrorKind::InvalidFormula);
            }
        }
    }

    let mut tree = "x".to_string();
    for _ in 0..9 {
        tree = format!("frac({tree},{tree})");
    }
    parse(&document_with_block(&format!(
        "前文 $-{tree}$ 后文。 {{#p}}"
    )))
    .expect("inline node budget includes boundary");
    let error = parse_error(&document_with_block(&format!(
        "前文 $--{tree}$ 后文。 {{#p}}"
    )));
    assert_eq!(error.kind, ErrorKind::InvalidFormula);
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
