//! Three-layer recipe resolution and pre-target validation.

use super::capability::ResolvedRecipe;
use super::{
    BuiltinVersion, LayoutRecipe, RECIPE_SCHEMA_VERSION, RecipeError, RecipeErrorKind, RecipeField,
    RecipeFields, RecipeOverrides, ResolvedField, ValueSource, round_half_up_positive,
    round_headings,
};

/// Resolve an authored recipe with explicit caller overrides.
///
/// Authored field ranges are validated before the explicit overrides are
/// overlaid, so an invalid authored field cannot be masked by a caller value.
/// Cross-field relations and checked wide arithmetic are validated on the
/// resolved values before any target plan is constructed.
pub fn resolve_recipe(
    recipe: &LayoutRecipe,
    overrides: &RecipeOverrides,
) -> Result<ResolvedRecipe, RecipeError> {
    if recipe.schema_version != RECIPE_SCHEMA_VERSION {
        return Err(RecipeError::new(
            None,
            None,
            RecipeErrorKind::UnsupportedSchema {
                found: recipe.schema_version,
            },
        ));
    }

    validate_ranges(&recipe.fields, ValueSource::Authored)?;
    validate_ranges(&overrides.fields, ValueSource::Override)?;

    let base = recipe.base.values();
    let mut values = base;
    let mut resolved = RecipeFields {
        roles: super::RoleFields {
            body_size_cpt: ResolvedField {
                value: base.roles.body_size_cpt,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            first_line_cem: ResolvedField {
                value: base.roles.first_line_cem,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            space_after_cem: ResolvedField {
                value: base.roles.space_after_cem,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            heading_size_cpt: ResolvedField {
                value: base.roles.heading_size_cpt,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            caption_size_cpt: ResolvedField {
                value: base.roles.caption_size_cpt,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
        },
        print: super::PrintFields {
            page_width_cpt: ResolvedField {
                value: base.print.page_width_cpt,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            page_height_cpt: ResolvedField {
                value: base.print.page_height_cpt,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            margin_cpt: ResolvedField {
                value: base.print.margin_cpt,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
            columns: ResolvedField {
                value: base.print.columns,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
        },
        web: super::WebFields {
            measure_em: ResolvedField {
                value: base.web.measure_em,
                requested: None,
                source: ValueSource::Builtin(recipe.base),
            },
        },
    };

    for field in RecipeField::ALL {
        let authored = recipe.fields.get(field);
        let overridden = overrides.fields.get(field);
        let (value, requested, source) = if let Some(value) = overridden {
            (value, Some(value), ValueSource::Override)
        } else if let Some(value) = authored {
            (value, Some(value), ValueSource::Authored)
        } else {
            (base.get(field), None, ValueSource::Builtin(recipe.base))
        };
        values.set(field, value);
        resolved.set(
            field,
            ResolvedField {
                value,
                requested,
                source,
            },
        );
    }

    validate_resolved(&values, &resolved)?;
    ResolvedRecipe::assemble(
        recipe.schema_version,
        recipe.id.clone(),
        recipe.base,
        resolved,
    )
}

/// Resolve a recipe without explicit caller overrides.
pub fn resolve_recipe_with_defaults(recipe: &LayoutRecipe) -> Result<ResolvedRecipe, RecipeError> {
    resolve_recipe(recipe, &RecipeOverrides::empty())
}

/// Resolve one immutable built-in version without an authored file.
///
/// This is a pure value convenience for callers that want the built-in
/// baseline itself; built-ins are values, never recursive files.
pub fn resolve_builtin(version: BuiltinVersion) -> Result<ResolvedRecipe, RecipeError> {
    let recipe = LayoutRecipe::new(version.recipe_id(), version);
    resolve_recipe_with_defaults(&recipe)
}

fn validate_ranges(
    fields: &RecipeFields<Option<i32>>,
    source: ValueSource,
) -> Result<(), RecipeError> {
    for field in RecipeField::ALL {
        if let Some(value) = fields.get(field) {
            let (min, max) = field.range();
            if !(min..=max).contains(&value) {
                return Err(RecipeError::new(
                    Some(field),
                    Some(source),
                    RecipeErrorKind::InvalidRange { value, min, max },
                ));
            }
        }
    }
    Ok(())
}

fn layering(fields: &RecipeFields<ResolvedField>, relevant: &[RecipeField]) -> ValueSource {
    let mut selected = ValueSource::Builtin(BuiltinVersion::ReadingV1);
    let mut selected_rank = -1i8;
    for field in relevant {
        let source = fields.get(*field).source;
        let rank = match source {
            ValueSource::Builtin(_) => 0,
            ValueSource::Authored => 1,
            ValueSource::Override => 2,
        };
        if rank > selected_rank {
            selected = source;
            selected_rank = rank;
        }
    }
    selected
}

fn checked_mul(
    left: i128,
    right: i128,
    operation: &'static str,
    field: Option<RecipeField>,
    source: ValueSource,
) -> Result<i128, RecipeError> {
    left.checked_mul(right).ok_or_else(|| {
        RecipeError::new(
            field,
            Some(source),
            RecipeErrorKind::ArithmeticOverflow { operation },
        )
    })
}

fn checked_add(
    left: i128,
    right: i128,
    operation: &'static str,
    field: Option<RecipeField>,
    source: ValueSource,
) -> Result<i128, RecipeError> {
    left.checked_add(right).ok_or_else(|| {
        RecipeError::new(
            field,
            Some(source),
            RecipeErrorKind::ArithmeticOverflow { operation },
        )
    })
}

fn checked_sub(
    left: i128,
    right: i128,
    operation: &'static str,
    field: Option<RecipeField>,
    source: ValueSource,
) -> Result<i128, RecipeError> {
    left.checked_sub(right).ok_or_else(|| {
        RecipeError::new(
            field,
            Some(source),
            RecipeErrorKind::ArithmeticOverflow { operation },
        )
    })
}

fn validate_resolved(
    values: &RecipeFields<i32>,
    fields: &RecipeFields<ResolvedField>,
) -> Result<(), RecipeError> {
    for field in RecipeField::ALL {
        let value = values.get(field);
        let (min, max) = field.range();
        if !(min..=max).contains(&value) {
            let source = fields.get(field).source;
            return Err(RecipeError::new(
                Some(field),
                Some(source),
                RecipeErrorKind::InvalidRange { value, min, max },
            ));
        }
    }

    let body = i128::from(values.roles.body_size_cpt);
    let heading = i128::from(values.roles.heading_size_cpt);
    let heading_source = layering(
        fields,
        &[RecipeField::BodySizeCpt, RecipeField::HeadingSizeCpt],
    );
    let (h1, h2, h3) = round_headings(body, heading).ok_or_else(|| {
        RecipeError::new(
            Some(RecipeField::HeadingSizeCpt),
            Some(heading_source),
            RecipeErrorKind::ArithmeticOverflow {
                operation: "heading rounding",
            },
        )
    })?;
    if !(h1 > h2 && h2 > h3 && h3 >= body) {
        return Err(RecipeError::new(
            Some(RecipeField::HeadingSizeCpt),
            Some(heading_source),
            RecipeErrorKind::HeadingOrder {
                body_cpt: values.roles.body_size_cpt,
                heading_cpt: values.roles.heading_size_cpt,
                h1_cpt: i64::try_from(h1).unwrap_or(i64::MAX),
                h2_cpt: i64::try_from(h2).unwrap_or(i64::MAX),
                h3_cpt: i64::try_from(h3).unwrap_or(i64::MAX),
            },
        ));
    }

    validate_print_geometry(values, fields)?;
    validate_web_geometry(values, fields)?;

    let note = i128::from(values.roles.body_size_cpt);
    let display_note_source = layering(fields, &[RecipeField::BodySizeCpt]);
    checked_mul(note, 5, "note size numerator", None, display_note_source).and_then(|num| {
        round_half_up_positive(num, 6).ok_or_else(|| {
            RecipeError::new(
                Some(RecipeField::BodySizeCpt),
                Some(display_note_source),
                RecipeErrorKind::ArithmeticOverflow {
                    operation: "note size rounding",
                },
            )
        })
    })?;
    Ok(())
}

fn validate_print_geometry(
    values: &RecipeFields<i32>,
    fields: &RecipeFields<ResolvedField>,
) -> Result<(), RecipeError> {
    let print_fields = [
        RecipeField::BodySizeCpt,
        RecipeField::BodyFirstLineCem,
        RecipeField::PrintPageWidthCpt,
        RecipeField::PrintPageHeightCpt,
        RecipeField::PrintMarginCpt,
        RecipeField::PrintColumns,
    ];
    let print_source = layering(fields, &print_fields);
    let width = i128::from(values.print.page_width_cpt);
    let height = i128::from(values.print.page_height_cpt);
    let margin = i128::from(values.print.margin_cpt);
    let double_margin = checked_mul(
        margin,
        2,
        "print margin subtraction",
        Some(RecipeField::PrintMarginCpt),
        print_source,
    )?;
    let printable_width = checked_sub(
        width,
        double_margin,
        "printable width",
        Some(RecipeField::PrintPageWidthCpt),
        print_source,
    )?;
    let printable_height = checked_sub(
        height,
        double_margin,
        "printable height",
        Some(RecipeField::PrintPageHeightCpt),
        print_source,
    )?;
    if printable_width <= 0 || printable_height <= 0 {
        return Err(RecipeError::new(
            Some(RecipeField::PrintMarginCpt),
            Some(layering(
                fields,
                &[
                    RecipeField::PrintPageWidthCpt,
                    RecipeField::PrintPageHeightCpt,
                    RecipeField::PrintMarginCpt,
                ],
            )),
            RecipeErrorKind::PrintableAreaNotPositive {
                width_cpt: values.print.page_width_cpt,
                height_cpt: values.print.page_height_cpt,
                margin_cpt: values.print.margin_cpt,
            },
        ));
    }

    let columns = i128::from(values.print.columns);
    let (column_num, column_den) = if columns == 2 {
        // (printable - printable * 4 / 100) / 2 = printable * 12 / 25.
        (
            checked_mul(
                printable_width,
                12,
                "two-column width numerator",
                Some(RecipeField::PrintColumns),
                print_source,
            )?,
            25i128,
        )
    } else {
        (printable_width, 1i128)
    };

    let body = i128::from(values.roles.body_size_cpt);
    let first = i128::from(values.roles.first_line_cem);
    let first_source = layering(
        fields,
        &[
            RecipeField::BodySizeCpt,
            RecipeField::BodyFirstLineCem,
            RecipeField::PrintPageWidthCpt,
            RecipeField::PrintMarginCpt,
            RecipeField::PrintColumns,
        ],
    );
    let indent_scale = checked_add(
        first,
        100,
        "first-line required width",
        Some(RecipeField::BodyFirstLineCem),
        first_source,
    )?;
    let required_num = checked_mul(
        body,
        indent_scale,
        "first-line required width",
        Some(RecipeField::BodyFirstLineCem),
        first_source,
    )?;
    let required_den = 100i128;
    let left = checked_mul(
        column_num,
        required_den,
        "first-line geometry comparison",
        Some(RecipeField::BodyFirstLineCem),
        first_source,
    )?;
    let right = checked_mul(
        required_num,
        column_den,
        "first-line geometry comparison",
        Some(RecipeField::BodyFirstLineCem),
        first_source,
    )?;
    if left < right {
        return Err(RecipeError::new(
            Some(RecipeField::BodyFirstLineCem),
            Some(first_source),
            RecipeErrorKind::FirstLineDoesNotFitPrint {
                available_num: i64::try_from(column_num).unwrap_or(i64::MAX),
                available_den: i64::try_from(column_den).unwrap_or(i64::MAX),
                required_num: i64::try_from(required_num).unwrap_or(i64::MAX),
                required_den: i64::try_from(required_den).unwrap_or(i64::MAX),
            },
        ));
    }
    Ok(())
}

fn validate_web_geometry(
    values: &RecipeFields<i32>,
    fields: &RecipeFields<ResolvedField>,
) -> Result<(), RecipeError> {
    let web_fields = [
        RecipeField::BodySizeCpt,
        RecipeField::BodyFirstLineCem,
        RecipeField::WebMeasureEm,
    ];
    let web_source = layering(fields, &web_fields);
    let body = i128::from(values.roles.body_size_cpt);
    let measure = i128::from(values.web.measure_em);
    // Body px at 100% is B / 75; outer width = measure * B / 75.
    let outer_den = 75i128;
    let outer_num = checked_mul(
        measure,
        body,
        "Web outer width",
        Some(RecipeField::WebMeasureEm),
        web_source,
    )?;
    // Two 1.25rem internal paddings at a 16px root equal 40px.
    let padding_num = 40i128;
    let content_num = checked_sub(
        outer_num,
        padding_num * outer_den,
        "Web content width",
        Some(RecipeField::WebMeasureEm),
        web_source,
    )?;
    if content_num <= 0 {
        return Err(RecipeError::new(
            Some(RecipeField::BodyFirstLineCem),
            Some(web_source),
            RecipeErrorKind::FirstLineDoesNotFitWeb {
                available_num: 0,
                available_den: 1,
                required_num: 1,
                required_den: 1,
            },
        ));
    }
    let first = i128::from(values.roles.first_line_cem);
    let scale = checked_add(
        first,
        100,
        "Web first-line required width",
        Some(RecipeField::BodyFirstLineCem),
        web_source,
    )?;
    // Required px = (first_line_cem + 100) / 100 * B / 75 = scale * B / 7500.
    let required_num = checked_mul(
        scale,
        body,
        "Web first-line required width",
        Some(RecipeField::BodyFirstLineCem),
        web_source,
    )?;
    let required_den = 7500i128;
    let left = checked_mul(
        content_num,
        required_den,
        "Web first-line geometry comparison",
        Some(RecipeField::BodyFirstLineCem),
        web_source,
    )?;
    let right = checked_mul(
        required_num,
        outer_den,
        "Web first-line geometry comparison",
        Some(RecipeField::BodyFirstLineCem),
        web_source,
    )?;
    if left < right {
        return Err(RecipeError::new(
            Some(RecipeField::BodyFirstLineCem),
            Some(web_source),
            RecipeErrorKind::FirstLineDoesNotFitWeb {
                available_num: i64::try_from(content_num).unwrap_or(i64::MAX),
                available_den: i64::try_from(outer_den).unwrap_or(i64::MAX),
                required_num: i64::try_from(required_num).unwrap_or(i64::MAX),
                required_den: i64::try_from(required_den).unwrap_or(i64::MAX),
            },
        ));
    }
    Ok(())
}
