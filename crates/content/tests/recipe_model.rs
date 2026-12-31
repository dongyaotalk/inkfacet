use std::cmp::Ordering;

use inkfacet_content::{
    Block, BuiltinVersion, COMPACT_V1_DEFAULTS, Capability, ChapterBlock, ChapterDocument,
    ChapterImagePart, ChapterImageTable, ChapterParagraph, ChapterSection, DocumentKind, ImagePath,
    Inline, LayoutProfile, LayoutRecipe, ProjectionStatus, READING_V1_DEFAULTS, Ratio,
    RecipeErrorKind, RecipeField, RecipeId, RecipeIdError, RecipeOverrides, RecipeTarget,
    ResolvedField, SourceSpan, StyleRole, Theme, ValueSource, emit_html, emit_typst, parse,
    resolve_builtin, resolve_recipe, resolve_recipe_with_defaults, target_capability,
};

fn recipe(base: BuiltinVersion, id: &str) -> LayoutRecipe {
    LayoutRecipe::new(RecipeId::new(id).expect("valid test recipe id"), base)
}

fn resolve_ok(recipe: &LayoutRecipe) -> inkfacet_content::ResolvedRecipe {
    resolve_recipe_with_defaults(recipe).expect("recipe should resolve")
}

fn resolve_with(
    recipe: &LayoutRecipe,
    overrides: &RecipeOverrides,
) -> inkfacet_content::ResolvedRecipe {
    resolve_recipe(recipe, overrides).expect("recipe should resolve")
}

fn ratio(numerator: i32, denominator: i32) -> Ratio {
    Ratio::new(i64::from(numerator), i64::from(denominator)).expect("nonzero denominator")
}

fn valid_boundary_support(field: RecipeField, value: i32) -> RecipeOverrides {
    let mut overrides = RecipeOverrides::empty();
    match (field, value) {
        (RecipeField::BodySizeCpt, 2400) => {
            overrides.set(RecipeField::HeadingSizeCpt, Some(4000));
        }
        (RecipeField::HeadingSizeCpt, 900) => {
            overrides.set(RecipeField::BodySizeCpt, Some(800));
        }
        (RecipeField::PrintPageWidthCpt, 10000) => {
            overrides.set(RecipeField::PrintMarginCpt, Some(100));
        }
        (RecipeField::PrintMarginCpt, 20000) => {
            overrides.set(RecipeField::PrintPageWidthCpt, Some(120000));
        }
        _ => {}
    }
    overrides
}

#[test]
fn builtin_versions_are_immutable_pinned_v1_values() {
    assert_eq!(
        BuiltinVersion::ALL,
        [BuiltinVersion::ReadingV1, BuiltinVersion::CompactV1]
    );
    assert_eq!(BuiltinVersion::ReadingV1.key(), "builtin:reading@1");
    assert_eq!(BuiltinVersion::CompactV1.key(), "builtin:compact@1");
    assert_eq!(BuiltinVersion::ReadingV1.specimen_id(), "reading-v1");
    assert_eq!(BuiltinVersion::CompactV1.specimen_id(), "compact-v1");

    let reading = BuiltinVersion::ReadingV1.values();
    assert_eq!(reading, READING_V1_DEFAULTS);
    assert_eq!(
        (
            reading.roles.body_size_cpt,
            reading.roles.first_line_cem,
            reading.roles.space_after_cem,
            reading.roles.heading_size_cpt,
            reading.roles.caption_size_cpt,
            reading.print.page_width_cpt,
            reading.print.page_height_cpt,
            reading.print.margin_cpt,
            reading.print.columns,
            reading.web.measure_em,
        ),
        (1200, 200, 65, 1800, 950, 42000, 59500, 3600, 1, 36)
    );
    let compact = BuiltinVersion::CompactV1.values();
    assert_eq!(compact, COMPACT_V1_DEFAULTS);
    assert_eq!(
        (
            compact.roles.body_size_cpt,
            compact.roles.first_line_cem,
            compact.roles.space_after_cem,
            compact.roles.heading_size_cpt,
            compact.roles.caption_size_cpt,
            compact.print.page_width_cpt,
            compact.print.page_height_cpt,
            compact.print.margin_cpt,
            compact.print.columns,
            compact.web.measure_em,
        ),
        (1050, 150, 40, 1600, 850, 42000, 59500, 2700, 2, 44)
    );

    let mut local = BuiltinVersion::ReadingV1.values();
    local.roles.body_size_cpt = 2400;
    assert_eq!(local.roles.body_size_cpt, 2400);
    assert_eq!(BuiltinVersion::ReadingV1.values(), READING_V1_DEFAULTS);
    assert_eq!(BuiltinVersion::CompactV1.values(), COMPACT_V1_DEFAULTS);
    assert_ne!(
        BuiltinVersion::ReadingV1.values(),
        BuiltinVersion::CompactV1.values()
    );
}

#[test]
fn recipe_ids_validate_and_layout_identity_is_distinct_from_content_identity() {
    assert_eq!(RecipeId::new("a").expect("one byte valid").as_str(), "a");
    let max = "a".repeat(64);
    assert_eq!(
        RecipeId::new(max.clone()).expect("64 bytes valid").as_str(),
        max
    );
    for invalid in [
        "",
        "A",
        "my_handout",
        "my handout",
        "-leading",
        &"a".repeat(65),
    ] {
        assert_eq!(RecipeId::new(invalid), Err(RecipeIdError));
    }
    let id = RecipeId::new("my-handout").expect("valid id");
    assert_eq!(id.to_string(), "my-handout");

    let one = resolve_ok(&recipe(BuiltinVersion::ReadingV1, "my-handout"));
    let two = resolve_ok(&recipe(BuiltinVersion::ReadingV1, "another-handout"));
    for target in RecipeTarget::ALL {
        let one_identity = one.layout_identity(target);
        let two_identity = two.layout_identity(target);
        assert_eq!(one_identity.recipe_id().as_str(), "my-handout");
        assert_eq!(two_identity.recipe_id().as_str(), "another-handout");
        assert_eq!(one_identity.schema_version(), 1);
        assert_eq!(one_identity.base(), BuiltinVersion::ReadingV1);
        assert_eq!(one_identity.target(), target);
        assert_eq!(one_identity.drawing_key(), two_identity.drawing_key());
        assert_ne!(one_identity, two_identity);
    }

    // Content identities remain author-owned explicit IDs; a recipe id is never
    // consumed as one by the document model.
    let document = parse("## 标题 {#sec-main}\n\n正文。 {#p-one}\n").expect("valid markdown");
    assert_eq!(document.sections[0].id.as_str(), "sec-main");
    assert_eq!(document.sections[0].blocks[0].id().as_str(), "p-one");
    assert_eq!(one.id().as_str(), "my-handout");
}

#[test]
fn every_integer_bound_is_inclusive_and_adjacent_values_are_rejected() {
    for field in RecipeField::ALL {
        let (min, max) = field.range();
        for value in [min, max] {
            let support = valid_boundary_support(field, value);
            let authored = recipe(BuiltinVersion::ReadingV1, "boundary").with(field, value);
            let resolved = resolve_with(&authored, &support);
            let effective = resolved.field(field);
            assert_eq!(
                effective.value, value,
                "authored boundary {field:?}={value}"
            );
            assert_eq!(effective.requested, Some(value));
            assert_eq!(effective.source, ValueSource::Authored);

            let mut overrides = support.clone();
            overrides.set(field, Some(value));
            let resolved = resolve_with(&recipe(BuiltinVersion::ReadingV1, "boundary"), &overrides);
            let effective = resolved.field(field);
            assert_eq!(
                effective.value, value,
                "override boundary {field:?}={value}"
            );
            assert_eq!(effective.requested, Some(value));
            assert_eq!(effective.source, ValueSource::Override);
        }

        for value in [min - 1, max + 1] {
            let support = valid_boundary_support(field, min.max(0));
            let authored = recipe(BuiltinVersion::ReadingV1, "bad-range").with(field, value);
            let error = resolve_recipe(&authored, &support)
                .expect_err("authored range boundary must reject adjacent value");
            assert_eq!(error.field, Some(field));
            assert_eq!(error.source, Some(ValueSource::Authored));
            assert_eq!(
                error.kind,
                RecipeErrorKind::InvalidRange { value, min, max }
            );

            let mut overrides = support.clone();
            overrides.set(field, Some(value));
            let error = resolve_recipe(&recipe(BuiltinVersion::ReadingV1, "bad-range"), &overrides)
                .expect_err("override range boundary must reject adjacent value");
            assert_eq!(error.field, Some(field));
            assert_eq!(error.source, Some(ValueSource::Override));
            assert_eq!(
                error.kind,
                RecipeErrorKind::InvalidRange { value, min, max }
            );
        }
    }
}

#[test]
fn schema_and_invalid_authored_fields_are_rejected_before_overrides_mask_them() {
    let mut bad_schema = recipe(BuiltinVersion::ReadingV1, "schema");
    bad_schema.schema_version = 2;
    let error = resolve_ok_error(&bad_schema, &RecipeOverrides::empty());
    assert_eq!(error.kind, RecipeErrorKind::UnsupportedSchema { found: 2 });

    let authored = recipe(BuiltinVersion::ReadingV1, "mask").with(RecipeField::BodySizeCpt, 799);
    let overrides = RecipeOverrides::empty().with(RecipeField::BodySizeCpt, 1200);
    let error = resolve_recipe(&authored, &overrides)
        .expect_err("valid override must not mask invalid authored range");
    assert_eq!(error.field, Some(RecipeField::BodySizeCpt));
    assert_eq!(error.source, Some(ValueSource::Authored));
    assert_eq!(
        error.kind,
        RecipeErrorKind::InvalidRange {
            value: 799,
            min: 800,
            max: 2400
        }
    );

    let huge = recipe(BuiltinVersion::ReadingV1, "overflow")
        .with(RecipeField::PrintPageWidthCpt, i32::MAX);
    let error = resolve_recipe(&huge, &RecipeOverrides::empty())
        .expect_err("huge integer is rejected as a hard range error before arithmetic");
    assert_eq!(error.field, Some(RecipeField::PrintPageWidthCpt));
    assert!(matches!(error.kind, RecipeErrorKind::InvalidRange { .. }));
}

fn resolve_ok_error(
    recipe: &LayoutRecipe,
    overrides: &RecipeOverrides,
) -> inkfacet_content::RecipeError {
    resolve_recipe(recipe, overrides).expect_err("resolution should fail")
}

#[test]
fn missing_zero_equal_builtin_reset_and_override_layers_have_distinct_provenance() {
    let builtin = resolve_builtin(BuiltinVersion::ReadingV1).expect("builtin resolves");
    assert_eq!(builtin.id().as_str(), "reading-v1");
    for field in RecipeField::ALL {
        let value = builtin.field(field);
        assert_eq!(value.value, READING_V1_DEFAULTS.get(field));
        assert_eq!(value.requested, None);
        assert_eq!(
            value.source,
            ValueSource::Builtin(BuiltinVersion::ReadingV1)
        );
    }

    let missing = resolve_ok(&recipe(BuiltinVersion::ReadingV1, "reading-v1"));
    assert_eq!(missing, builtin);

    let explicit_same = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "reading-v1").with(RecipeField::BodySizeCpt, 1200),
    );
    assert_eq!(
        explicit_same.field(RecipeField::BodySizeCpt),
        ResolvedField {
            value: 1200,
            requested: Some(1200),
            source: ValueSource::Authored,
        }
    );
    for target in RecipeTarget::ALL {
        assert_eq!(
            explicit_same.plan(target).drawing_key(),
            builtin.plan(target).drawing_key(),
            "provenance-only change must keep equivalent drawing key"
        );
        assert_eq!(
            explicit_same.layout_identity(target),
            builtin.layout_identity(target)
        );
    }

    let explicit_zero = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "zero")
            .with(RecipeField::BodyFirstLineCem, 0)
            .with(RecipeField::BodySpaceAfterCem, 0),
    );
    for field in [
        RecipeField::BodyFirstLineCem,
        RecipeField::BodySpaceAfterCem,
    ] {
        let resolved = explicit_zero.field(field);
        assert_eq!(resolved.value, 0);
        assert_eq!(resolved.requested, Some(0));
        assert_eq!(resolved.source, ValueSource::Authored);
    }
    assert_eq!(
        explicit_zero.roles().style(StyleRole::Body).first_line_cem,
        0
    );
    assert_eq!(
        explicit_zero.roles().style(StyleRole::Body).space_after_cem,
        0
    );
    assert_ne!(
        explicit_zero.plan(RecipeTarget::Print).drawing_key(),
        builtin.plan(RecipeTarget::Print).drawing_key()
    );

    let mut reset_recipe = recipe(BuiltinVersion::ReadingV1, "reading-v1")
        .with(RecipeField::BodySizeCpt, 1500)
        .with(RecipeField::HeadingSizeCpt, 2200)
        .with(RecipeField::WebMeasureEm, 48);
    assert!(reset_recipe.get(RecipeField::BodySizeCpt).is_some());
    reset_recipe.reset(RecipeField::BodySizeCpt);
    reset_recipe.reset(RecipeField::HeadingSizeCpt);
    reset_recipe.reset(RecipeField::WebMeasureEm);
    assert_eq!(reset_recipe.get(RecipeField::BodySizeCpt), None);
    assert_eq!(resolve_ok(&reset_recipe), builtin);

    let authored_layer =
        recipe(BuiltinVersion::ReadingV1, "layers").with(RecipeField::BodySizeCpt, 1125);
    let mut overrides = RecipeOverrides::empty().with(RecipeField::BodySizeCpt, 1200);
    let layered = resolve_with(&authored_layer, &overrides);
    assert_eq!(
        layered.field(RecipeField::BodySizeCpt),
        ResolvedField {
            value: 1200,
            requested: Some(1200),
            source: ValueSource::Override,
        }
    );
    overrides.reset(RecipeField::BodySizeCpt);
    let lowered = resolve_with(&authored_layer, &overrides);
    assert_eq!(
        lowered.field(RecipeField::BodySizeCpt),
        ResolvedField {
            value: 1125,
            requested: Some(1125),
            source: ValueSource::Authored,
        }
    );
    overrides.set(RecipeField::BodySpaceAfterCem, Some(0));
    let zero_override = resolve_with(&authored_layer, &overrides);
    assert_eq!(
        zero_override.field(RecipeField::BodySpaceAfterCem),
        ResolvedField {
            value: 0,
            requested: Some(0),
            source: ValueSource::Override,
        }
    );
}

#[test]
fn heading_formula_rounds_positive_half_up_and_rejects_order_collapse() {
    let rounded = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "rounding")
            .with(RecipeField::BodySizeCpt, 1200)
            .with(RecipeField::HeadingSizeCpt, 1500),
    );
    assert_eq!(rounded.roles().style(StyleRole::Heading1).size_cpt, 1500);
    assert_eq!(rounded.roles().style(StyleRole::Heading2).size_cpt, 1400);
    assert_eq!(rounded.roles().style(StyleRole::Heading3).size_cpt, 1300);
    assert_eq!(rounded.roles().style(StyleRole::NoteBody).size_cpt, 1000);
    assert_eq!(
        rounded
            .roles()
            .style(StyleRole::DisplayMathDescription)
            .size_cpt,
        1000
    );

    let half = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "half")
            .with(RecipeField::BodySizeCpt, 1203)
            .with(RecipeField::HeadingSizeCpt, 1800),
    );
    assert_eq!(half.roles().style(StyleRole::Heading2).size_cpt, 1601);
    assert_eq!(half.roles().style(StyleRole::Heading3).size_cpt, 1402);
    // 5 * 1203 / 6 = 1002.5 rounds positive half upward.
    assert_eq!(half.roles().style(StyleRole::NoteBody).size_cpt, 1003);
    assert_eq!(
        half.roles()
            .style(StyleRole::DisplayMathDescription)
            .size_cpt,
        1003
    );

    let upward_third = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "third")
            .with(RecipeField::BodySizeCpt, 800)
            .with(RecipeField::HeadingSizeCpt, 900),
    );
    assert_eq!(
        upward_third.roles().style(StyleRole::Heading2).size_cpt,
        867
    );
    assert_eq!(
        upward_third.roles().style(StyleRole::Heading3).size_cpt,
        833
    );

    for (body, heading, h1, h2, h3) in [
        (1200, 1200, 1200, 1200, 1200),
        (1200, 1201, 1201, 1201, 1200),
        (1200, 1202, 1202, 1201, 1201),
    ] {
        let bad = recipe(BuiltinVersion::ReadingV1, "collapse")
            .with(RecipeField::BodySizeCpt, body)
            .with(RecipeField::HeadingSizeCpt, heading);
        let error = resolve_recipe(&bad, &RecipeOverrides::empty())
            .expect_err("collapsed heading order must fail");
        assert_eq!(error.field, Some(RecipeField::HeadingSizeCpt));
        assert_eq!(
            error.kind,
            RecipeErrorKind::HeadingOrder {
                body_cpt: body,
                heading_cpt: heading,
                h1_cpt: h1,
                h2_cpt: h2,
                h3_cpt: h3,
            }
        );
    }
}

#[test]
fn roles_keep_caption_note_body_and_math_scopes_independent() {
    let custom = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "scopes")
            .with(RecipeField::BodySizeCpt, 1125)
            .with(RecipeField::BodyFirstLineCem, 175)
            .with(RecipeField::BodySpaceAfterCem, 65)
            .with(RecipeField::HeadingSizeCpt, 1800)
            .with(RecipeField::CaptionSizeCpt, 950),
    );
    let roles = custom.roles();
    assert_eq!(
        roles.style(StyleRole::Body),
        inkfacet_content::RoleStyle {
            role: StyleRole::Body,
            size_cpt: 1125,
            first_line_cem: 175,
            space_after_cem: 65,
        }
    );
    assert_eq!(roles.style(StyleRole::Heading1).size_cpt, 1800);
    assert_eq!(roles.style(StyleRole::Heading2).size_cpt, 1575);
    assert_eq!(roles.style(StyleRole::Heading3).size_cpt, 1350);
    assert_eq!(roles.style(StyleRole::Caption).size_cpt, 950);
    assert_eq!(roles.style(StyleRole::NoteBody).size_cpt, 938);
    assert_eq!(roles.style(StyleRole::DisplayMathDescription).size_cpt, 938);
    for role in [
        StyleRole::Heading1,
        StyleRole::Heading2,
        StyleRole::Heading3,
        StyleRole::Caption,
        StyleRole::NoteBody,
        StyleRole::DisplayMathDescription,
    ] {
        let style = roles.style(role);
        assert_eq!(
            style.first_line_cem, 0,
            "{role} must not inherit body indent"
        );
        assert_eq!(
            style.space_after_cem, 0,
            "{role} must not inherit body spacing"
        );
    }

    // Caption uses C only; note and display-math description use 5B/6 only.
    assert_ne!(
        roles.style(StyleRole::Caption).size_cpt,
        roles.style(StyleRole::NoteBody).size_cpt
    );
    // Math baseline follows surrounding text and has no independent size.
    assert_eq!(roles.math_base_cpt(StyleRole::Body), 1125);
    assert_eq!(roles.math_base_cpt(StyleRole::NoteBody), 938);
    assert_eq!(roles.math_base_cpt(StyleRole::Caption), 950);
    assert_eq!(roles.math_base_cpt(StyleRole::Heading2), 1575);
    assert_eq!(roles.math_base_cpt(StyleRole::DisplayMathDescription), 1125);
    assert_eq!(roles.display_math_base_cpt(), 1125);

    let web = custom.web_plan();
    let relative = web.roles();
    assert_eq!(relative.style(StyleRole::Body).size_em, ratio(1, 1));
    assert_eq!(relative.style(StyleRole::Heading1).size_em, ratio(8, 5));
    assert_eq!(relative.style(StyleRole::Heading2).size_em, ratio(7, 5));
    assert_eq!(relative.style(StyleRole::Heading3).size_em, ratio(6, 5));
    assert_eq!(relative.style(StyleRole::Caption).size_em, ratio(38, 45));
    assert_eq!(
        relative.style(StyleRole::NoteBody).size_em,
        ratio(938, 1125)
    );
    assert_eq!(
        relative.style(StyleRole::DisplayMathDescription).size_em,
        ratio(938, 1125)
    );
    assert_eq!(relative.style(StyleRole::Body).first_line_em, ratio(7, 4));
    assert_eq!(
        relative.style(StyleRole::Body).space_after_em,
        ratio(13, 20)
    );
    for role in [
        StyleRole::Heading1,
        StyleRole::Heading2,
        StyleRole::Heading3,
        StyleRole::Caption,
        StyleRole::NoteBody,
        StyleRole::DisplayMathDescription,
    ] {
        let style = relative.style(role);
        assert_eq!(style.first_line_em, ratio(0, 1));
        assert_eq!(style.space_after_em, ratio(0, 1));
    }
    assert_eq!(relative.math_base_em(StyleRole::NoteBody), ratio(938, 1125));
    assert_eq!(relative.display_math_base_em(), ratio(1, 1));
    assert_eq!(custom.epub_plan().roles(), relative);
}

#[test]
fn reading_compact_and_in_memory_custom_priority_and_inheritance() {
    let reading = resolve_builtin(BuiltinVersion::ReadingV1).expect("reading");
    let compact = resolve_builtin(BuiltinVersion::CompactV1).expect("compact");

    let custom = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "my-handout")
            .with(RecipeField::BodySizeCpt, 1125)
            .with(RecipeField::BodyFirstLineCem, 175)
            .with(RecipeField::BodySpaceAfterCem, 0)
            .with(RecipeField::WebMeasureEm, 39),
    );
    assert_eq!(custom.id().as_str(), "my-handout");
    assert_eq!(custom.base(), BuiltinVersion::ReadingV1);
    assert_eq!(custom.schema_version(), 1);
    for field in [
        RecipeField::BodySizeCpt,
        RecipeField::BodyFirstLineCem,
        RecipeField::BodySpaceAfterCem,
        RecipeField::WebMeasureEm,
    ] {
        let resolved = custom.field(field);
        assert_eq!(resolved.source, ValueSource::Authored);
        assert_eq!(resolved.requested, Some(resolved.value));
    }
    assert_eq!(custom.field(RecipeField::BodySpaceAfterCem).value, 0);
    for field in [
        RecipeField::HeadingSizeCpt,
        RecipeField::CaptionSizeCpt,
        RecipeField::PrintPageWidthCpt,
        RecipeField::PrintPageHeightCpt,
        RecipeField::PrintMarginCpt,
        RecipeField::PrintColumns,
    ] {
        let resolved = custom.field(field);
        assert_eq!(
            resolved.source,
            ValueSource::Builtin(BuiltinVersion::ReadingV1)
        );
        assert_eq!(resolved.requested, None);
        assert_eq!(resolved.value, READING_V1_DEFAULTS.get(field));
    }
    assert_eq!(
        custom.field(RecipeField::PrintColumns).value,
        READING_V1_DEFAULTS.print.columns
    );
    assert_eq!(custom.print_plan().columns(), 1);
    assert_eq!(custom.roles().style(StyleRole::NoteBody).size_cpt, 938);
    assert_eq!(custom.roles().style(StyleRole::Heading2).size_cpt, 1575);
    assert_eq!(custom.roles().style(StyleRole::Heading3).size_cpt, 1350);

    // Outer wide widths at a 16px root and 100%: 576 / 616 / 585 CSS px.
    assert_eq!(reading.web_plan().outer_width_px(), ratio(576, 1));
    assert_eq!(compact.web_plan().outer_width_px(), ratio(616, 1));
    assert_eq!(custom.web_plan().outer_width_px(), ratio(585, 1));
    assert_eq!(custom.web_plan().body_font_size_rem(), ratio(15, 16));
    assert_eq!(custom.web_plan().body_font_size_px(), ratio(15, 1));
    assert_eq!(custom.web_plan().content_width_px(), ratio(545, 1));
    assert_eq!(custom.web_plan().padding_total_px(), ratio(40, 1));
    assert_eq!(custom.web_plan().space_after_em(), ratio(0, 1));
    assert_eq!(custom.web_plan().line_height(), ratio(7, 4));

    // Two sources of the same effective values produce the same drawing keys.
    let authored_all = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "reading-v1")
            .with(RecipeField::BodySizeCpt, 1200)
            .with(RecipeField::BodyFirstLineCem, 200)
            .with(RecipeField::BodySpaceAfterCem, 65)
            .with(RecipeField::HeadingSizeCpt, 1800)
            .with(RecipeField::CaptionSizeCpt, 950)
            .with(RecipeField::PrintPageWidthCpt, 42000)
            .with(RecipeField::PrintPageHeightCpt, 59500)
            .with(RecipeField::PrintMarginCpt, 3600)
            .with(RecipeField::PrintColumns, 1)
            .with(RecipeField::WebMeasureEm, 36),
    );
    let overridden_all = resolve_with(
        &recipe(BuiltinVersion::ReadingV1, "reading-v1"),
        &RecipeOverrides::empty()
            .with(RecipeField::BodySizeCpt, 1200)
            .with(RecipeField::BodyFirstLineCem, 200)
            .with(RecipeField::BodySpaceAfterCem, 65)
            .with(RecipeField::HeadingSizeCpt, 1800)
            .with(RecipeField::CaptionSizeCpt, 950)
            .with(RecipeField::PrintPageWidthCpt, 42000)
            .with(RecipeField::PrintPageHeightCpt, 59500)
            .with(RecipeField::PrintMarginCpt, 3600)
            .with(RecipeField::PrintColumns, 1)
            .with(RecipeField::WebMeasureEm, 36),
    );
    for target in RecipeTarget::ALL {
        let reading_plan = reading.plan(target);
        let key = reading_plan.drawing_key();
        assert_eq!(authored_all.plan(target).drawing_key(), key);
        assert_eq!(overridden_all.plan(target).drawing_key(), key);
    }
    assert_eq!(
        authored_all.plan(RecipeTarget::Print),
        reading.plan(RecipeTarget::Print)
    );
    assert_eq!(
        overridden_all.plan(RecipeTarget::Web),
        reading.plan(RecipeTarget::Web)
    );
}

#[test]
fn print_target_geometry_uses_exact_gutter_type_area_and_first_line_bounds() {
    let reading = resolve_builtin(BuiltinVersion::ReadingV1).expect("reading");
    let print = reading.print_plan();
    assert_eq!(print.page_width_cpt(), 42000);
    assert_eq!(print.page_height_cpt(), 59500);
    assert_eq!(print.margin_cpt(), 3600);
    assert_eq!(print.columns(), 1);
    assert_eq!(print.printable_width_cpt(), 34800);
    assert_eq!(print.printable_height_cpt(), 52300);
    assert_eq!(print.gutter_cpt(), ratio(0, 1));
    assert_eq!(print.column_width_cpt(), ratio(34800, 1));
    assert_eq!(print.first_line_indent_cpt(), ratio(2400, 1));
    assert_eq!(print.first_line_after_indent_cpt(), ratio(32400, 1));
    assert_eq!(print.minimum_first_line_cpt(), 1200);
    assert!(print.printable_width_cpt() > 0 && print.printable_height_cpt() > 0);

    let compact = resolve_builtin(BuiltinVersion::CompactV1).expect("compact");
    let print = compact.print_plan();
    assert_eq!(print.printable_width_cpt(), 36600);
    assert_eq!(print.printable_height_cpt(), 54100);
    assert_eq!(print.columns(), 2);
    assert_eq!(print.gutter_cpt(), ratio(1464, 1));
    assert_eq!(print.column_width_cpt(), ratio(17568, 1));
    assert_eq!(print.first_line_indent_cpt(), ratio(1575, 1));
    assert_eq!(print.first_line_after_indent_cpt(), ratio(15993, 1));
    assert_eq!(print.minimum_first_line_cpt(), 1050);

    let odd = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "odd")
            .with(RecipeField::PrintPageWidthCpt, 42001)
            .with(RecipeField::PrintColumns, 2),
    );
    let print = odd.print_plan();
    assert_eq!(print.printable_width_cpt(), 34801);
    assert_eq!(print.gutter_cpt(), ratio(34801, 25));
    assert_eq!(print.column_width_cpt(), ratio(417612, 25));
    assert_eq!(print.first_line_indent_cpt(), ratio(2400, 1));
    assert_eq!(print.first_line_after_indent_cpt(), ratio(357612, 25));
    assert_eq!(
        print
            .first_line_after_indent_cpt()
            .cmp_exact(ratio(1200, 1)),
        Ordering::Greater
    );

    let exact_boundary = resolve_with(
        &recipe(BuiltinVersion::ReadingV1, "exact-boundary"),
        &RecipeOverrides::empty()
            .with(RecipeField::PrintPageWidthCpt, 10000)
            .with(RecipeField::PrintPageHeightCpt, 10000)
            .with(RecipeField::PrintMarginCpt, 3750)
            .with(RecipeField::PrintColumns, 2)
            .with(RecipeField::BodyFirstLineCem, 0),
    );
    let print = exact_boundary.print_plan();
    assert_eq!(print.printable_width_cpt(), 2500);
    assert_eq!(print.printable_height_cpt(), 2500);
    assert_eq!(print.gutter_cpt(), ratio(100, 1));
    assert_eq!(print.column_width_cpt(), ratio(1200, 1));
    assert_eq!(print.first_line_indent_cpt(), ratio(0, 1));
    assert_eq!(print.first_line_after_indent_cpt(), ratio(1200, 1));
    assert_eq!(print.minimum_first_line_cpt(), 1200);
    assert_eq!(
        print
            .first_line_after_indent_cpt()
            .cmp_exact(ratio(1200, 1)),
        Ordering::Equal
    );

    let one_cpt_less = RecipeOverrides::empty()
        .with(RecipeField::PrintPageWidthCpt, 10000)
        .with(RecipeField::PrintPageHeightCpt, 10000)
        .with(RecipeField::PrintMarginCpt, 3751)
        .with(RecipeField::PrintColumns, 2)
        .with(RecipeField::BodyFirstLineCem, 0);
    let error = resolve_recipe(
        &recipe(BuiltinVersion::ReadingV1, "one-cpt-less"),
        &one_cpt_less,
    )
    .expect_err("one cpt less printable width must fail first-line fit");
    assert!(matches!(
        error.kind,
        RecipeErrorKind::FirstLineDoesNotFitPrint { .. }
    ));

    let indent_larger = RecipeOverrides::empty()
        .with(RecipeField::PrintPageWidthCpt, 10000)
        .with(RecipeField::PrintPageHeightCpt, 10000)
        .with(RecipeField::PrintMarginCpt, 3750)
        .with(RecipeField::PrintColumns, 2)
        .with(RecipeField::BodyFirstLineCem, 1);
    let error = resolve_recipe(
        &recipe(BuiltinVersion::ReadingV1, "indent-larger"),
        &indent_larger,
    )
    .expect_err("one cpt indent beyond exact boundary must fail");
    assert!(matches!(
        error.kind,
        RecipeErrorKind::FirstLineDoesNotFitPrint { .. }
    ));

    for margin in [5000, 5001] {
        let overrides = RecipeOverrides::empty()
            .with(RecipeField::PrintPageWidthCpt, 10000)
            .with(RecipeField::PrintPageHeightCpt, 10000)
            .with(RecipeField::PrintMarginCpt, margin);
        let error = resolve_recipe(&recipe(BuiltinVersion::ReadingV1, "no-area"), &overrides)
            .expect_err("non-positive printable area must fail before ratios");
        assert_eq!(
            error.kind,
            RecipeErrorKind::PrintableAreaNotPositive {
                width_cpt: 10000,
                height_cpt: 10000,
                margin_cpt: margin,
            }
        );
    }
    let positive_area_but_narrow = RecipeOverrides::empty()
        .with(RecipeField::PrintPageWidthCpt, 10000)
        .with(RecipeField::PrintPageHeightCpt, 10000)
        .with(RecipeField::PrintMarginCpt, 4999)
        .with(RecipeField::BodyFirstLineCem, 0);
    let error = resolve_recipe(
        &recipe(BuiltinVersion::ReadingV1, "tiny-area"),
        &positive_area_but_narrow,
    )
    .expect_err("positive 2 cpt column still cannot hold one 1200 cpt glyph");
    assert!(matches!(
        error.kind,
        RecipeErrorKind::FirstLineDoesNotFitPrint { .. }
    ));
}

#[test]
fn web_target_geometry_matches_widths_padding_and_first_line_extremes() {
    let reading = resolve_builtin(BuiltinVersion::ReadingV1).expect("reading");
    let web = reading.web_plan();
    assert_eq!(web.body_font_size_rem(), ratio(1, 1));
    assert_eq!(web.measure_em(), 36);
    assert_eq!(web.body_font_size_px(), ratio(16, 1));
    assert_eq!(web.outer_width_px(), ratio(576, 1));
    assert_eq!(web.content_width_px(), ratio(536, 1));
    assert_eq!(web.padding_each_px(), ratio(20, 1));
    assert_eq!(web.padding_total_px(), ratio(40, 1));
    assert_eq!(web.first_line_indent_em(), ratio(2, 1));
    assert_eq!(web.first_line_indent_px(), ratio(32, 1));
    assert_eq!(web.first_line_after_indent_px(), ratio(504, 1));
    assert_eq!(web.minimum_first_line_px(), ratio(16, 1));
    assert_eq!(web.space_after_em(), ratio(13, 20));
    assert_eq!(web.line_height(), ratio(7, 4));

    let compact = resolve_builtin(BuiltinVersion::CompactV1).expect("compact");
    let web = compact.web_plan();
    assert_eq!(web.body_font_size_rem(), ratio(7, 8));
    assert_eq!(web.measure_em(), 44);
    assert_eq!(web.body_font_size_px(), ratio(14, 1));
    assert_eq!(web.outer_width_px(), ratio(616, 1));
    assert_eq!(web.content_width_px(), ratio(576, 1));
    assert_eq!(web.first_line_indent_em(), ratio(3, 2));
    assert_eq!(web.first_line_indent_px(), ratio(21, 1));
    assert_eq!(web.first_line_after_indent_px(), ratio(555, 1));
    assert_eq!(web.minimum_first_line_px(), ratio(14, 1));
    assert_eq!(web.space_after_em(), ratio(2, 5));

    let custom = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "web-custom")
            .with(RecipeField::BodySizeCpt, 1125)
            .with(RecipeField::BodyFirstLineCem, 175)
            .with(RecipeField::BodySpaceAfterCem, 0)
            .with(RecipeField::WebMeasureEm, 39),
    );
    let web = custom.web_plan();
    assert_eq!(web.body_font_size_rem(), ratio(15, 16));
    assert_eq!(web.body_font_size_px(), ratio(15, 1));
    assert_eq!(web.outer_width_px(), ratio(585, 1));
    assert_eq!(web.content_width_px(), ratio(545, 1));
    assert_eq!(web.first_line_indent_em(), ratio(7, 4));
    assert_eq!(web.first_line_indent_px(), ratio(105, 4));
    assert_eq!(web.first_line_after_indent_px(), ratio(2075, 4));
    assert_eq!(web.minimum_first_line_px(), ratio(15, 1));
    assert_eq!(web.space_after_em(), ratio(0, 1));
    assert_eq!(web.line_height(), ratio(7, 4));
    assert_eq!(custom.epub_plan().body_percentage(), 100);
    assert_eq!(custom.epub_plan().first_line_indent_em(), ratio(7, 4));
    assert_eq!(custom.epub_plan().space_after_em(), ratio(0, 1));
    assert_eq!(custom.epub_plan().line_height(), ratio(7, 4));

    let extreme = resolve_with(
        &recipe(BuiltinVersion::ReadingV1, "web-extreme"),
        &RecipeOverrides::empty()
            .with(RecipeField::BodySizeCpt, 2400)
            .with(RecipeField::HeadingSizeCpt, 4000)
            .with(RecipeField::BodyFirstLineCem, 400)
            .with(RecipeField::WebMeasureEm, 20),
    );
    let web = extreme.web_plan();
    assert_eq!(web.body_font_size_px(), ratio(32, 1));
    assert_eq!(web.outer_width_px(), ratio(640, 1));
    assert_eq!(web.content_width_px(), ratio(600, 1));
    assert_eq!(web.first_line_indent_em(), ratio(4, 1));
    assert_eq!(web.first_line_indent_px(), ratio(128, 1));
    assert_eq!(web.first_line_after_indent_px(), ratio(472, 1));
    assert_eq!(web.minimum_first_line_px(), ratio(32, 1));
}

#[test]
fn target_isolated_drawing_keys_are_deterministic_and_not_whole_file_digests() {
    let reading = resolve_builtin(BuiltinVersion::ReadingV1).expect("reading");

    let print_only = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "print-only")
            .with(RecipeField::PrintColumns, 2)
            .with(RecipeField::PrintMarginCpt, 3000),
    );
    assert_ne!(
        print_only.plan(RecipeTarget::Print).drawing_key(),
        reading.plan(RecipeTarget::Print).drawing_key()
    );
    assert_eq!(print_only.web_plan(), reading.web_plan());
    assert_eq!(print_only.epub_plan(), reading.epub_plan());
    assert_eq!(
        print_only.plan(RecipeTarget::Web).drawing_key(),
        reading.plan(RecipeTarget::Web).drawing_key()
    );
    assert_eq!(
        print_only.plan(RecipeTarget::Epub).drawing_key(),
        reading.plan(RecipeTarget::Epub).drawing_key()
    );

    let web_only = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "web-only").with(RecipeField::WebMeasureEm, 48),
    );
    assert_ne!(
        web_only.plan(RecipeTarget::Web).drawing_key(),
        reading.plan(RecipeTarget::Web).drawing_key()
    );
    assert_eq!(web_only.print_plan(), reading.print_plan());
    assert_eq!(web_only.epub_plan(), reading.epub_plan());
    assert_eq!(
        web_only.plan(RecipeTarget::Print).drawing_key(),
        reading.plan(RecipeTarget::Print).drawing_key()
    );
    assert_eq!(
        web_only.plan(RecipeTarget::Epub).drawing_key(),
        reading.plan(RecipeTarget::Epub).drawing_key()
    );

    let first = resolve_ok(
        &recipe(BuiltinVersion::CompactV1, "determinism")
            .with(RecipeField::BodySizeCpt, 1100)
            .with(RecipeField::HeadingSizeCpt, 1750)
            .with(RecipeField::PrintColumns, 2)
            .with(RecipeField::WebMeasureEm, 42),
    );
    let second = resolve_ok(
        &recipe(BuiltinVersion::CompactV1, "determinism")
            .with(RecipeField::BodySizeCpt, 1100)
            .with(RecipeField::HeadingSizeCpt, 1750)
            .with(RecipeField::PrintColumns, 2)
            .with(RecipeField::WebMeasureEm, 42),
    );
    for target in RecipeTarget::ALL {
        let first_plan = first.plan(target);
        let second_plan = second.plan(target);
        let key = first_plan.drawing_key();
        assert_eq!(key, second_plan.drawing_key());
        assert_eq!(key.as_bytes(), second_plan.drawing_key().as_bytes());
        assert!(key.as_str().starts_with(target.as_str()));
        assert!(!key.as_str().contains("file"));
        assert!(!key.as_str().contains("builtin"));
        assert!(!key.as_str().contains("override"));
    }
    assert_ne!(
        first.plan(RecipeTarget::Print).drawing_key(),
        first.plan(RecipeTarget::Web).drawing_key()
    );
    assert_ne!(
        first.plan(RecipeTarget::Web).drawing_key(),
        first.plan(RecipeTarget::Epub).drawing_key()
    );
    assert_eq!(
        first.plan(RecipeTarget::Print).drawing_key().as_str(),
        "print|schema=1|roles.body.size_cpt=1100|roles.body.first_line_cem=150|roles.body.space_after_cem=40|roles.heading.size_cpt=1750|roles.caption.size_cpt=850|print.page_w_cpt=42000|print.page_h_cpt=59500|print.margin_cpt=2700|print.columns=2"
    );
    assert_eq!(
        first.plan(RecipeTarget::Epub).drawing_key().as_str(),
        "EPUB|schema=1|roles.body.size_cpt=1100|roles.body.first_line_cem=150|roles.body.space_after_cem=40|roles.heading.size_cpt=1750|roles.caption.size_cpt=850"
    );
}

#[test]
fn report_rows_follow_fixed_order_and_distinguish_exact_advisory_inapplicable_and_unsupported() {
    let reading = resolve_builtin(BuiltinVersion::ReadingV1).expect("reading");
    let report = reading.report();
    assert_eq!(report.len(), 30);
    for (target_index, target) in RecipeTarget::ALL.iter().enumerate() {
        for (field_index, field) in RecipeField::ALL.iter().enumerate() {
            let row = &report[target_index * RecipeField::ALL.len() + field_index];
            assert_eq!(row.target, *target);
            assert_eq!(row.field, *field);
            assert_eq!(row.requested, None);
            assert_eq!(row.source, ValueSource::Builtin(BuiltinVersion::ReadingV1));
            let expected_status = match target {
                RecipeTarget::Print if *field == RecipeField::WebMeasureEm => {
                    ProjectionStatus::NotApplicable
                }
                RecipeTarget::Print => ProjectionStatus::Exact,
                RecipeTarget::Web
                    if matches!(
                        field,
                        RecipeField::PrintPageWidthCpt
                            | RecipeField::PrintPageHeightCpt
                            | RecipeField::PrintMarginCpt
                            | RecipeField::PrintColumns
                    ) =>
                {
                    ProjectionStatus::NotApplicable
                }
                RecipeTarget::Web => ProjectionStatus::Exact,
                RecipeTarget::Epub if *field == RecipeField::WebMeasureEm => {
                    ProjectionStatus::NotApplicable
                }
                RecipeTarget::Epub
                    if matches!(
                        field,
                        RecipeField::PrintPageWidthCpt
                            | RecipeField::PrintPageHeightCpt
                            | RecipeField::PrintMarginCpt
                            | RecipeField::PrintColumns
                    ) =>
                {
                    ProjectionStatus::NotApplicable
                }
                RecipeTarget::Epub => ProjectionStatus::Advisory,
            };
            assert_eq!(row.status, expected_status, "{target}/{field:?}");
            if expected_status == ProjectionStatus::NotApplicable {
                assert_eq!(row.effective, None);
            } else {
                assert_eq!(row.effective, Some(READING_V1_DEFAULTS.get(*field)));
            }
            assert_eq!(row.canonical_line().splitn(7, '/').count(), 7);
            assert!(row.canonical_line().starts_with(&format!(
                "{}/{}/",
                row.target.as_str(),
                row.field.as_str()
            )));
        }
    }
    assert_eq!(
        report[0].canonical_line(),
        "print/roles.body.size_cpt/none/1200/Exact/builtin:reading@1/engine-controlled cpt body size"
    );

    let columns_two = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "columns-two").with(RecipeField::PrintColumns, 2),
    );
    let print_columns = columns_two
        .report()
        .iter()
        .find(|row| row.target == RecipeTarget::Print && row.field == RecipeField::PrintColumns)
        .expect("print columns row");
    assert_eq!(
        print_columns.canonical_line(),
        "print/print.columns/2/2/Exact/file/two physical columns"
    );
    let epub_columns = columns_two
        .report()
        .iter()
        .find(|row| row.target == RecipeTarget::Epub && row.field == RecipeField::PrintColumns)
        .expect("epub columns row");
    assert_eq!(
        epub_columns.canonical_line(),
        "EPUB/print.columns/2/none/NotApplicable/file/reflow reader owns columns"
    );

    // Capability probes cover the explicit target non-goals and all four
    // projection statuses. Field rows above use Exact/Advisory/NotApplicable;
    // Unsupported is a capability outcome, never a fake report row.
    let cases = [
        (
            RecipeTarget::Print,
            Capability::FixedPaperGeometry,
            ProjectionStatus::Exact,
        ),
        (
            RecipeTarget::Web,
            Capability::FixedPaperGeometry,
            ProjectionStatus::NotApplicable,
        ),
        (
            RecipeTarget::Epub,
            Capability::WebMeasure,
            ProjectionStatus::NotApplicable,
        ),
        (
            RecipeTarget::Epub,
            Capability::AuthorRelativeTypography,
            ProjectionStatus::Advisory,
        ),
        (
            RecipeTarget::Web,
            Capability::DevicePaginationGuarantee,
            ProjectionStatus::Unsupported,
        ),
        (
            RecipeTarget::Epub,
            Capability::DevicePaginationGuarantee,
            ProjectionStatus::Unsupported,
        ),
        (
            RecipeTarget::Print,
            Capability::CrossReaderBookmarkSync,
            ProjectionStatus::Unsupported,
        ),
    ];
    for (target, capability, status) in cases {
        let outcome = target_capability(target, capability);
        assert_eq!(outcome.target, target);
        assert_eq!(outcome.capability, capability);
        assert_eq!(outcome.status, status);
        assert!(!outcome.reason.is_empty());
        if status == ProjectionStatus::Unsupported {
            assert!(
                outcome.next_action.is_some_and(|action| !action.is_empty()),
                "unsupported outcome must include a next action"
            );
        }
    }
    assert!(
        report
            .iter()
            .all(|row| row.status != ProjectionStatus::Unsupported)
    );
}

#[test]
fn document_and_chapter_take_their_real_roles() {
    let markdown = parse(
        "## 标题 {#sec-main}\n\n正文。 {#p-one}\n\n:::note {#note-one}\n注释。\n:::\n\n![图注](mark.png) {#fig-one}\n\n$$ x + 1 $$ {#eq-one alt=\"x 加 1\"}\n",
    )
    .expect("valid document");
    let roles = markdown.recipe_roles();
    assert_eq!(roles.kind(), DocumentKind::Markdown);
    assert_eq!(
        roles.roles(),
        &[
            StyleRole::Body,
            StyleRole::Heading1,
            StyleRole::Caption,
            StyleRole::NoteBody,
            StyleRole::DisplayMathDescription,
        ]
    );
    assert!(!roles.contains(StyleRole::Heading2));
    assert!(!roles.contains(StyleRole::Heading3));

    let minimal_markdown =
        parse("## 标题 {#sec-main}\n\n正文。 {#p-one}\n").expect("valid minimal document");
    assert_eq!(
        minimal_markdown.recipe_roles().roles(),
        &[StyleRole::Body, StyleRole::Heading1]
    );
    assert_eq!(minimal_markdown.sections[0].blocks.len(), 1);
    assert!(matches!(
        minimal_markdown.sections[0].blocks[0],
        Block::Paragraph(_)
    ));

    let chapter = chapter_with_levels_and_table();
    let roles = chapter.recipe_roles();
    assert_eq!(roles.kind(), DocumentKind::Chapter);
    assert_eq!(
        roles.roles(),
        &[
            StyleRole::Body,
            StyleRole::Heading1,
            StyleRole::Heading2,
            StyleRole::Heading3,
            StyleRole::Caption,
        ]
    );
    assert!(!roles.contains(StyleRole::NoteBody));
    assert!(!roles.contains(StyleRole::DisplayMathDescription));

    let minimal_chapter = minimal_chapter_document();
    assert_eq!(
        minimal_chapter.recipe_roles().roles(),
        &[StyleRole::Body, StyleRole::Heading1]
    );

    let resolved = resolve_ok(
        &recipe(BuiltinVersion::ReadingV1, "document-roles")
            .with(RecipeField::BodySizeCpt, 1125)
            .with(RecipeField::BodyFirstLineCem, 175),
    );
    let markdown_styles = resolved.document_role_styles(&markdown);
    assert_eq!(markdown_styles.len(), 5);
    assert_eq!(markdown_styles[0].role, StyleRole::Body);
    assert_eq!(markdown_styles[0].first_line_cem, 175);
    assert_eq!(markdown_styles[1].size_cpt, 1800);
    assert_eq!(markdown_styles[2].size_cpt, 950);
    assert_eq!(markdown_styles[3].size_cpt, 938);
    assert_eq!(markdown_styles[4].size_cpt, 938);
    for style in markdown_styles.iter().skip(1) {
        assert_eq!(style.first_line_cem, 0);
        assert_eq!(style.space_after_cem, 0);
    }

    let chapter_styles = resolved.chapter_role_styles(&chapter);
    assert_eq!(
        chapter_styles
            .iter()
            .map(|style| style.role)
            .collect::<Vec<_>>(),
        chapter.recipe_roles().roles()
    );
    assert_eq!(chapter_styles[1].size_cpt, 1800);
    assert_eq!(chapter_styles[2].size_cpt, 1575);
    assert_eq!(chapter_styles[3].size_cpt, 1350);
    assert_eq!(chapter_styles[4].size_cpt, 950);
}

fn minimal_chapter_document() -> ChapterDocument {
    let text = Inline::Text {
        text: "正文".to_string(),
        span: SourceSpan { start: 2, end: 8 },
    };
    let paragraph = ChapterParagraph::new("p1", SourceSpan { start: 1, end: 8 }, vec![text])
        .expect("valid paragraph");
    let section = ChapterSection::new(
        "s1",
        1,
        None,
        "一级",
        SourceSpan { start: 0, end: 8 },
        vec![ChapterBlock::Paragraph(paragraph)],
    )
    .expect("valid section");
    ChapterDocument::new(SourceSpan { start: 0, end: 8 }, vec![section]).expect("valid chapter")
}

fn chapter_with_levels_and_table() -> ChapterDocument {
    let paragraph = ChapterParagraph::new(
        "p1",
        SourceSpan { start: 5, end: 8 },
        vec![Inline::Text {
            text: "正文".to_string(),
            span: SourceSpan { start: 6, end: 7 },
        }],
    )
    .expect("valid paragraph");
    let table = ChapterImageTable::new(
        "t1",
        SourceSpan { start: 9, end: 18 },
        "图注",
        SourceSpan { start: 10, end: 12 },
        vec![ChapterImagePart::new(
            ImagePath::new("a.png").expect("valid path"),
            SourceSpan { start: 13, end: 15 },
        )],
    )
    .expect("valid image table");
    let root = ChapterSection::new(
        "s1",
        1,
        None,
        "一级",
        SourceSpan { start: 0, end: 2 },
        vec![],
    )
    .expect("valid root");
    let second = ChapterSection::new(
        "s2",
        2,
        Some(0),
        "二级",
        SourceSpan { start: 2, end: 4 },
        vec![],
    )
    .expect("valid second level");
    let third = ChapterSection::new(
        "s3",
        3,
        Some(1),
        "三级",
        SourceSpan { start: 4, end: 20 },
        vec![
            ChapterBlock::Paragraph(paragraph),
            ChapterBlock::ImageTable(table),
        ],
    )
    .expect("valid third level");
    ChapterDocument::new(SourceSpan { start: 0, end: 20 }, vec![root, second, third])
        .expect("valid chapter")
}

#[test]
fn no_recipe_entry_points_preserve_theme_layout_profile_and_emit_api() {
    let document = parse("## 标题 {#sec-main}\n\n正文。 {#p-one}\n").expect("valid markdown");
    let theme = Theme::default();
    assert_eq!(theme.body_size_pt, 12.0);
    assert_eq!(theme.heading_size_pt, 20.0);
    let profile = LayoutProfile::print_one_column();
    match profile {
        LayoutProfile::Print {
            paper_width_pt,
            paper_height_pt,
            margin_pt,
            columns,
        } => {
            assert!((paper_width_pt - 420.0).abs() < f32::EPSILON);
            assert!((paper_height_pt - 595.0).abs() < f32::EPSILON);
            assert!((margin_pt - 36.0).abs() < f32::EPSILON);
            assert_eq!(columns, 1);
        }
        other => panic!("unexpected profile: {other:?}"),
    }
    let typst = emit_typst(&document, &theme, &profile).expect("legacy print emit");
    assert!(typst.source.contains("width: 420pt"));
    assert!(typst.source.contains("size: 12pt"));
    let html = emit_html(&document, &theme, &LayoutProfile::web(720)).expect("legacy web emit");
    assert!(html.source.contains("max-width: 720px"));
    assert!(html.source.contains("font-size: 12pt"));
    assert_eq!(
        document.recipe_roles().roles(),
        &[StyleRole::Body, StyleRole::Heading1]
    );
}
