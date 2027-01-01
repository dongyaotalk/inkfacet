use inkfacet_content::{
    BuiltinVersion, EditionError, EditionKind, EmbeddedImage, EmbeddedPng, ImagePath,
    LayoutProfile, LayoutRecipe, RecipeErrorKind, RecipeField, RecipeId, ResolvedRecipe, StyleRole,
    Theme, emit_html, emit_html_with_images, emit_recipe_html, emit_recipe_html_with_images,
    emit_recipe_html_with_pngs, parse, resolve_builtin, resolve_recipe_with_defaults,
};
use std::collections::HashMap;

const MARK_PNG_BASE64: &str = concat!(
    "iVBORw0KGgoAAAANSUhEUgAAAAwAAAAMCAYAAABWdVznAAAATElEQVR4nJWRyQ0AIAzDEiZjtI7G",
    "ZvChokI9wO+4Z4PDFAwEMAtT0FPBq8xL4tMYciRWYUUlvoSt9N8Bm68dMim8kieVf7CSFw6FjAU4",
    "tyBNPK5jwgAAAABJRU5ErkJggg=="
);
const BRIDGE: &str = include_str!("../../../examples/edition/bridge.md");
const CHORD: &str = include_str!("../../../examples/edition/chord-note.md");
const SAMPLE: &str = "\
## 标题 {#sec-main}

正文。 {#p-one}

:::note {#note-one}
注释。 {#p-note}
:::

![图注](mark.png) {#fig-one}

$$ x + 1 $$ {#eq-one alt=\"x 加 1\"}
";

fn reading() -> ResolvedRecipe {
    resolve_builtin(BuiltinVersion::ReadingV1).unwrap()
}

fn compact() -> ResolvedRecipe {
    resolve_builtin(BuiltinVersion::CompactV1).unwrap()
}

fn custom() -> ResolvedRecipe {
    let recipe = LayoutRecipe::new(
        RecipeId::new("my-handout").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::BodySizeCpt, 1125)
    .with(RecipeField::BodyFirstLineCem, 175)
    .with(RecipeField::BodySpaceAfterCem, 0)
    .with(RecipeField::WebMeasureEm, 39);
    resolve_recipe_with_defaults(&recipe).unwrap()
}

fn paper_only() -> ResolvedRecipe {
    let recipe = LayoutRecipe::new(
        RecipeId::new("paper-only").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::PrintPageWidthCpt, 60_000)
    .with(RecipeField::PrintPageHeightCpt, 90_000)
    .with(RecipeField::PrintMarginCpt, 5_000)
    .with(RecipeField::PrintColumns, 2);
    resolve_recipe_with_defaults(&recipe).unwrap()
}

fn sample() -> inkfacet_content::Document {
    parse(SAMPLE).expect("sample document")
}

fn rule<'a>(html: &'a str, selector: &str) -> &'a str {
    let prefix = format!("{selector} {{");
    html.lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("missing CSS rule {selector:?}"))
}

fn declaration<'a>(rule: &'a str, property: &str) -> &'a str {
    let needle = format!("{property}: ");
    let start = rule
        .find(&needle)
        .unwrap_or_else(|| panic!("missing {property:?} in {rule:?}"))
        + needle.len();
    let end = rule[start..]
        .find(';')
        .unwrap_or_else(|| panic!("unterminated {property:?} in {rule:?}"))
        + start;
    &rule[start..end]
}

fn assert_length(html: &str, selector: &str, property: &str, unit: &str, expected: f64) {
    let text = declaration(rule(html, selector), property);
    let number = text
        .strip_suffix(unit)
        .unwrap_or_else(|| panic!("{selector} {property} {text:?} is not in {unit:?}"));
    let actual: f64 = number
        .parse()
        .unwrap_or_else(|_| panic!("{selector} {property} {text:?} is not numeric"));
    assert!(
        (actual - expected).abs() < 1e-5,
        "{selector} {property}: expected {expected}{unit}, got {text}"
    );
}

fn ratio(size_cpt: i64, body_cpt: i64) -> f64 {
    size_cpt as f64 / body_cpt as f64
}

fn body_suffix(html: &str) -> &str {
    html.split_once("<body>\n")
        .unwrap_or_else(|| panic!("missing body element"))
        .1
}

fn markdown_with_image() -> HashMap<ImagePath, EmbeddedImage> {
    HashMap::from([(
        ImagePath::new("mark.png").unwrap(),
        EmbeddedImage::Png(EmbeddedPng::from_base64(MARK_PNG_BASE64.to_string()).unwrap()),
    )])
}

#[test]
fn recipe_web_geometry_and_roles_match_the_frozen_contract() {
    let document = sample();
    let theme = Theme::default();
    let profile = LayoutProfile::web(960);
    for (recipe, body_rem, measure, heading_cpt, caption_cpt, note_cpt) in [
        (reading(), 1.0, 36, 1800, 950, 1000),
        (compact(), 0.875, 44, 1600, 850, 875),
        (custom(), 0.9375, 39, 1800, 950, 938),
    ] {
        let edition = emit_recipe_html(&document, &theme, &profile, &recipe, 1.0).unwrap();
        let html = &edition.source;
        let css = html.split("</style>").next().unwrap();
        assert!(!css.contains("pt;"), "recipe CSS must not use point sizes");
        assert!(
            css.lines().all(|line| !line.contains("font-size:")
                || (!line.contains("pt;") && !line.contains("px;")))
        );
        let main = rule(html, "main");
        assert_eq!(declaration(main, "box-sizing"), "border-box");
        assert_eq!(declaration(main, "width"), "100%");
        assert_eq!(declaration(main, "max-width"), format!("{measure}em"));
        assert_eq!(declaration(main, "padding"), "2rem 1.25rem 4rem");
        assert_length(html, "body", "font-size", "rem", body_rem);
        let body_cpt = recipe.roles().style(StyleRole::Body).size_cpt;
        assert_eq!(body_cpt, (body_rem * 1200.0) as i32);
        assert_length(
            html,
            "h2",
            "font-size",
            "em",
            ratio(i64::from(heading_cpt), i64::from(body_cpt)),
        );
        let caption = rule(html, "figcaption");
        assert_length(
            html,
            "figcaption",
            "font-size",
            "em",
            ratio(i64::from(caption_cpt), i64::from(body_cpt)),
        );
        assert_length(
            html,
            ".note",
            "font-size",
            "em",
            ratio(i64::from(note_cpt), i64::from(body_cpt)),
        );
        assert_length(
            html,
            ".formula-alt",
            "font-size",
            "em",
            ratio(i64::from(note_cpt), i64::from(body_cpt)),
        );
        assert_length(html, ".formula math", "font-size", "em", 1.0);
        assert_eq!(
            declaration(rule(html, "math[display=\"inline\"]"), "font-size"),
            "1em"
        );
        let body_style = recipe.roles().style(StyleRole::Body);
        assert_length(
            html,
            "section > p",
            "text-indent",
            "em",
            f64::from(body_style.first_line_cem) / 100.0,
        );
        assert_length(
            html,
            "section > p + p",
            "margin-top",
            "em",
            f64::from(body_style.space_after_cem) / 100.0,
        );
        assert_eq!(declaration(rule(html, "p"), "margin"), "0");
        for selector in [
            "h2",
            "figcaption",
            ".note",
            ".formula",
            ".formula-alt",
            "section > p + p",
        ] {
            assert!(
                !rule(html, selector).contains("text-indent"),
                "{selector} must not inherit the body first-line indent"
            );
        }
        assert!(!rule(html, "h2").contains("margin-top"));
        assert!(!caption.contains("margin-top: 0.65em"));
        assert_eq!(edition.layout.edition, EditionKind::SemanticHtml);
        assert_eq!(edition.layout.profile, profile);
        assert_eq!(edition.layout.theme, theme);
    }
}

#[test]
fn recipe_web_scale_scales_only_the_body_rem() {
    let document = sample();
    let theme = Theme::default();
    let profile = LayoutProfile::web(960);
    for (recipe, base_rem, measure, heading_cpt, note_cpt) in [
        (reading(), 1.0, 36, 1800, 1000),
        (compact(), 0.875, 44, 1600, 875),
        (custom(), 0.9375, 39, 1800, 938),
    ] {
        let body_cpt = recipe.roles().style(StyleRole::Body).size_cpt;
        for scale in [1.0_f32, 1.5, 2.0] {
            let edition = emit_recipe_html(&document, &theme, &profile, &recipe, scale).unwrap();
            let html = &edition.source;
            let scale = f64::from(scale);
            assert_length(html, "body", "font-size", "rem", base_rem * scale);
            assert_eq!(
                declaration(rule(html, "main"), "max-width"),
                format!("{measure}em")
            );
            assert_length(
                html,
                "h2",
                "font-size",
                "em",
                ratio(i64::from(heading_cpt), i64::from(body_cpt)),
            );
            assert_length(
                html,
                ".note",
                "font-size",
                "em",
                ratio(i64::from(note_cpt), i64::from(body_cpt)),
            );
        }
    }
}

#[test]
fn recipe_web_is_paper_and_theme_size_independent_and_keeps_legacy_markup() {
    let document = sample();
    let theme = Theme::default();
    let profile = LayoutProfile::web(960);
    let recipe = reading();
    let base = emit_recipe_html(&document, &theme, &profile, &recipe, 1.0).unwrap();
    let paper = emit_recipe_html(&document, &theme, &profile, &paper_only(), 1.0).unwrap();
    assert_eq!(
        base.source, paper.source,
        "print geometry changed Web bytes"
    );
    assert_eq!(base.layout, paper.layout);

    let other_sizes = Theme {
        body_size_pt: 31.0,
        heading_size_pt: 57.0,
        note_size_pt: 44.0,
        ..Theme::default()
    };
    let resized = emit_recipe_html(&document, &other_sizes, &profile, &recipe, 1.0).unwrap();
    assert_eq!(
        base.source, resized.source,
        "Theme point sizes leaked into recipe Web CSS"
    );
    assert_ne!(base.layout, resized.layout);

    let narrow =
        emit_recipe_html(&document, &theme, &LayoutProfile::web(320), &recipe, 1.0).unwrap();
    let wide =
        emit_recipe_html(&document, &theme, &LayoutProfile::web(1440), &recipe, 1.0).unwrap();
    assert_eq!(base.source, narrow.source);
    assert_eq!(base.source, wide.source);

    let legacy = emit_html(&document, &theme, &profile).unwrap();
    assert!(legacy.source.contains("max-width: 960px"));
    assert!(legacy.source.contains("font-size: 12pt"));
    assert_eq!(body_suffix(&base.source), body_suffix(&legacy.source));
    assert_eq!(base.layout, legacy.layout);
}

#[test]
fn recipe_web_escapes_fonts_and_preserves_math_notes_links_and_media() {
    let bridge = parse(BRIDGE).expect("bridge parses");
    let chord = parse(CHORD).expect("chord parses");
    let hostile = Theme {
        body_family: "x\"; background: red; }</style><script>".to_string(),
        heading_family: "y\"; color: red; }</style><script>".to_string(),
        formula_family: "z\"; font-size: 99px; }</style><script>".to_string(),
        ..Theme::default()
    };
    let legacy_bridge = emit_html(&bridge, &hostile, &LayoutProfile::web(960)).unwrap();
    for recipe in [reading(), compact(), custom()] {
        for scale in [1.0_f32, 1.5, 2.0] {
            let edition =
                emit_recipe_html(&bridge, &hostile, &LayoutProfile::web(960), &recipe, scale)
                    .unwrap();
            let html = &edition.source;
            let css = html.split("</style>").next().unwrap();
            assert_eq!(html.matches("<math display=\"inline\"").count(), 18);
            assert_eq!(html.matches("<math display=\"block\"").count(), 5);
            assert_eq!(html.matches("class=\"formula\"").count(), 5);
            assert_eq!(html.matches("class=\"formula-alt\"").count(), 5);
            assert_eq!(html.matches("<img").count(), 0);
            assert!(css.contains(r#""x\"; background: red; }\3c /style\3e \3c script\3e ""#));
            assert!(css.contains(r#""y\"; color: red; }\3c /style\3e \3c script\3e ""#));
            assert!(css.contains(r#""z\"; font-size: 99px; }\3c /style\3e \3c script\3e ""#));
            assert!(!html.contains("</style><script>"));
            assert_eq!(body_suffix(html), body_suffix(&legacy_bridge.source));
            for line in html
                .lines()
                .filter(|line| line.starts_with("<figure ") && line.contains("class=\"formula\""))
            {
                assert!(line.contains("tabindex=\"0\""));
                assert!(line.contains("<math display=\"block\""));
                assert!(line.contains("aria-label="));
            }
        }
    }

    let images = markdown_with_image();
    let recipe = reading();
    let edition = emit_recipe_html_with_images(
        &chord,
        &Theme::default(),
        &LayoutProfile::web(960),
        &recipe,
        1.0,
        &images,
        usize::MAX,
    )
    .unwrap();
    let html = &edition.source;
    assert!(html.contains(
        "<details id=\"note-measure\" class=\"note\" data-content-id=\"note-measure\"><summary>注释</summary><p>量弦心距时，尺要与弦垂直。</p></details>"
    ));
    assert!(html.contains(&format!(
        "src=\"data:image/png;base64,{MARK_PNG_BASE64}\" alt=\"弦中点 M 的标记\""
    )));
    assert!(html.contains("href=\"#sec-formula\" tabindex=\"0\">第二节</a>"));
    assert!(html.contains("href=\"#sec-chord\" tabindex=\"0\">第一节</a>"));
    assert_eq!(html.matches("先求半弦长，再求弦长。").count(), 2);
    assert!(html.contains("<p id=\"p-open\" data-content-id=\"p-open\">"));
    assert!(html.contains("<p id=\"p-close\" data-content-id=\"p-close\">"));
    assert_eq!(html.matches("<math display=\"block\"").count(), 1);
    assert_eq!(html.matches("<math display=\"inline\"").count(), 0);
    assert_eq!(
        declaration(rule(html, "figcaption"), "font-size"),
        "0.791667em"
    );
    assert_eq!(declaration(rule(html, ".note"), "font-size"), "0.833333em");
    assert_eq!(
        declaration(rule(html, ".formula-alt"), "font-size"),
        "0.833333em"
    );

    let legacy = emit_html_with_images(
        &chord,
        &Theme::default(),
        &LayoutProfile::web(960),
        &images,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(body_suffix(html), body_suffix(&legacy.source));
    assert_eq!(edition.layout, legacy.layout);

    let pngs = HashMap::from([(
        ImagePath::new("mark.png").unwrap(),
        EmbeddedPng::from_base64(MARK_PNG_BASE64.to_string()).unwrap(),
    )]);
    let via_pngs = emit_recipe_html_with_pngs(
        &chord,
        &Theme::default(),
        &LayoutProfile::web(960),
        &recipe,
        1.0,
        &pngs,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(via_pngs, edition);

    let exact = edition.source.len();
    let bounded = emit_recipe_html_with_images(
        &chord,
        &Theme::default(),
        &LayoutProfile::web(960),
        &recipe,
        1.0,
        &images,
        exact,
    )
    .unwrap();
    assert_eq!(bounded.source, edition.source);
    assert_eq!(
        emit_recipe_html_with_images(
            &chord,
            &Theme::default(),
            &LayoutProfile::web(960),
            &recipe,
            1.0,
            &images,
            exact - 1,
        )
        .unwrap_err(),
        EditionError::HtmlTooLarge { limit: exact - 1 }
    );
}

#[test]
fn recipe_web_rejects_invalid_scale_profiles_and_recipe_values() {
    let document = sample();
    let theme = Theme::default();
    let profile = LayoutProfile::web(960);
    let recipe = reading();
    for scale in [0.0_f32, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let error = emit_recipe_html(&document, &theme, &profile, &recipe, scale).unwrap_err();
        assert!(
            matches!(
                error,
                EditionError::InvalidConfig {
                    field: "web_scale",
                    ..
                }
            ),
            "scale {scale:?} gave {error:?}"
        );
    }
    assert_eq!(
        emit_recipe_html(
            &document,
            &theme,
            &LayoutProfile::print_one_column(),
            &recipe,
            1.0,
        )
        .unwrap_err(),
        EditionError::WrongLayout { expected: "web" }
    );
    let collapsed = LayoutRecipe::new(
        RecipeId::new("collapsed").unwrap(),
        BuiltinVersion::ReadingV1,
    )
    .with(RecipeField::HeadingSizeCpt, 1200);
    let error = resolve_recipe_with_defaults(&collapsed).unwrap_err();
    assert_eq!(error.field, Some(RecipeField::HeadingSizeCpt));
    assert!(matches!(error.kind, RecipeErrorKind::HeadingOrder { .. }));
}
