use std::io::{self, Cursor, Read, Write};

use inkfacet_content::{
    BuiltinVersion, LayoutRecipe, RecipeField, RecipeId, RecipeOverrides, ValueSource,
    resolve_recipe, resolve_recipe_with_defaults,
};
use inkfacet_edition_input::{
    MAX_RECIPE_BYTES, RecipeIoError, RecipeIoErrorKind, RecipeIoLimits, decode_recipe,
    decode_recipe_with_limits, encode_recipe_canonical, read_recipe_bounded,
    read_recipe_bounded_with_limits, write_recipe_canonical,
};

const READING: &str = include_str!("../../../examples/edition/recipes/reading-v1.json");
const COMPACT: &str = include_str!("../../../examples/edition/recipes/compact-v1.json");

fn minimal_recipe(id: &str) -> String {
    format!("{{\"schema_version\":1,\"id\":\"{id}\",\"base\":\"builtin:reading@1\"}}")
}

fn leaf_snippet(field: RecipeField, value: &str) -> String {
    match field {
        RecipeField::BodySizeCpt => format!("\"roles\":{{\"body\":{{\"size_cpt\":{value}}}}}"),
        RecipeField::BodyFirstLineCem => {
            format!("\"roles\":{{\"body\":{{\"first_line_cem\":{value}}}}}")
        }
        RecipeField::BodySpaceAfterCem => {
            format!("\"roles\":{{\"body\":{{\"space_after_cem\":{value}}}}}")
        }
        RecipeField::HeadingSizeCpt => {
            format!("\"roles\":{{\"heading\":{{\"size_cpt\":{value}}}}}")
        }
        RecipeField::CaptionSizeCpt => {
            format!("\"roles\":{{\"caption\":{{\"size_cpt\":{value}}}}}")
        }
        RecipeField::PrintPageWidthCpt => format!("\"print\":{{\"page_w_cpt\":{value}}}"),
        RecipeField::PrintPageHeightCpt => format!("\"print\":{{\"page_h_cpt\":{value}}}"),
        RecipeField::PrintMarginCpt => format!("\"print\":{{\"margin_cpt\":{value}}}"),
        RecipeField::PrintColumns => format!("\"print\":{{\"columns\":{value}}}"),
        RecipeField::WebMeasureEm => format!("\"web\":{{\"measure_em\":{value}}}"),
    }
}

fn recipe_with_leaf(field: RecipeField, value: &str) -> String {
    format!(
        "{{\"schema_version\":1,\"id\":\"test-recipe\",\"base\":\"builtin:reading@1\",{}}}",
        leaf_snippet(field, value)
    )
}

fn decode_err(bytes: &[u8]) -> RecipeIoError {
    decode_recipe(bytes).expect_err("input must be rejected")
}

#[test]
fn public_presets_round_trip_to_identical_canonical_bytes() {
    for (text, id, base) in [
        (READING, "reading-v1", BuiltinVersion::ReadingV1),
        (COMPACT, "compact-v1", BuiltinVersion::CompactV1),
    ] {
        assert!(text.ends_with("}\n"));
        assert!(!text.ends_with("\n\n"));
        assert!(!text.contains('\r'));

        let decoded = decode_recipe(text.as_bytes()).expect("public preset must decode");
        assert_eq!(decoded.schema_version, 1);
        assert_eq!(decoded.id.as_str(), id);
        assert_eq!(decoded.base, base);
        for field in RecipeField::ALL {
            assert_eq!(decoded.get(field), Some(base.values().get(field)));
        }

        let encoded = encode_recipe_canonical(&decoded).expect("preset must encode");
        assert_eq!(encoded.as_bytes(), text.as_bytes());
        assert_eq!(
            encode_recipe_canonical(&decoded).expect("repeat encode"),
            encoded
        );

        let reparsed = decode_recipe(encoded.as_bytes()).expect("encoded preset must decode");
        assert_eq!(reparsed, decoded);
        assert_eq!(
            encode_recipe_canonical(&reparsed).expect("second encode"),
            encoded
        );
    }
}

#[test]
fn key_permutation_and_escaped_keys_canonicalize_deterministically() {
    let permuted = r#"{
      "web": {"measure_em": 36},
      "print": {"columns": 1, "margin_cpt": 3600, "page_h_cpt": 59500, "page_w_cpt": 42000},
      "roles": {
        "caption": {"size_cpt": 950},
        "heading": {"size_cpt": 1800},
        "body": {"space_after_cem": 65, "first_line_cem": 200, "size_cpt": 1200}
      },
      "base": "builtin:reading@1",
      "id": "reading-v1",
      "schema_version": 1
    }"#;
    let expected = decode_recipe(READING.as_bytes()).expect("reading preset");
    let decoded = decode_recipe(permuted.as_bytes()).expect("permuted keys must decode");
    assert_eq!(decoded, expected);
    assert_eq!(
        encode_recipe_canonical(&decoded).expect("encode permuted"),
        READING
    );

    let escaped = r#"{"\u0073chema_version":1,"id":"escaped-id","\u0062ase":"builtin:compact@1"}"#;
    let decoded = decode_recipe(escaped.as_bytes()).expect("escaped known keys must decode");
    assert_eq!(decoded.id.as_str(), "escaped-id");
    assert_eq!(decoded.base, BuiltinVersion::CompactV1);
    assert_eq!(
        encode_recipe_canonical(&decoded).expect("encode escaped"),
        "{\n  \"schema_version\": 1,\n  \"id\": \"escaped-id\",\n  \"base\": \"builtin:compact@1\"\n}\n"
    );
}

#[test]
fn in_memory_custom_recipe_preserves_overrides_zero_and_inheritance() {
    let mut custom = LayoutRecipe::new(
        RecipeId::new("my-handout").expect("id"),
        BuiltinVersion::ReadingV1,
    );
    custom.set(RecipeField::BodySizeCpt, Some(1125));
    custom.set(RecipeField::BodyFirstLineCem, Some(175));
    custom.set(RecipeField::BodySpaceAfterCem, Some(0));
    custom.set(RecipeField::WebMeasureEm, Some(39));

    let expected = "{\n  \"schema_version\": 1,\n  \"id\": \"my-handout\",\n  \"base\": \"builtin:reading@1\",\n  \"roles\": {\n    \"body\": {\n      \"size_cpt\": 1125,\n      \"first_line_cem\": 175,\n      \"space_after_cem\": 0\n    }\n  },\n  \"web\": {\n    \"measure_em\": 39\n  }\n}\n";
    let encoded = encode_recipe_canonical(&custom).expect("encode custom");
    assert_eq!(encoded, expected);
    assert_eq!(encode_recipe_canonical(&custom).expect("repeat"), expected);

    let decoded = decode_recipe(encoded.as_bytes()).expect("decode custom");
    assert_eq!(decoded, custom);
    assert_eq!(decoded.get(RecipeField::BodySpaceAfterCem), Some(0));
    assert_eq!(decoded.get(RecipeField::BodySizeCpt), Some(1125));
    assert_eq!(decoded.get(RecipeField::BodyFirstLineCem), Some(175));
    assert_eq!(decoded.get(RecipeField::WebMeasureEm), Some(39));
    assert_eq!(decoded.get(RecipeField::PrintColumns), None);
    assert_eq!(decoded.get(RecipeField::HeadingSizeCpt), None);
    assert_eq!(decoded.get(RecipeField::CaptionSizeCpt), None);
    assert_eq!(decoded.get(RecipeField::PrintPageWidthCpt), None);
    assert_eq!(
        encode_recipe_canonical(&decoded).expect("re-encode"),
        expected
    );

    let resolved = resolve_recipe_with_defaults(&decoded).expect("custom resolves");
    assert_eq!(resolved.field(RecipeField::BodySizeCpt).value, 1125);
    assert_eq!(
        resolved.field(RecipeField::BodySizeCpt).source,
        ValueSource::Authored
    );
    assert_eq!(resolved.field(RecipeField::BodyFirstLineCem).value, 175);
    assert_eq!(resolved.field(RecipeField::BodySpaceAfterCem).value, 0);
    assert_eq!(
        resolved.field(RecipeField::BodySpaceAfterCem).requested,
        Some(0)
    );
    assert_eq!(resolved.field(RecipeField::WebMeasureEm).value, 39);
    assert_eq!(resolved.field(RecipeField::PrintColumns).value, 1);
    assert_eq!(
        resolved.field(RecipeField::PrintColumns).source,
        ValueSource::Builtin(BuiltinVersion::ReadingV1)
    );
    assert_eq!(resolved.field(RecipeField::HeadingSizeCpt).value, 1800);
    assert_eq!(resolved.field(RecipeField::CaptionSizeCpt).value, 950);
    assert_eq!(resolved.field(RecipeField::PrintPageWidthCpt).value, 42000);

    let mut overrides = RecipeOverrides::empty();
    overrides.set(RecipeField::BodySizeCpt, Some(1500));
    overrides.set(RecipeField::PrintColumns, Some(2));
    let overridden = resolve_recipe(&custom, &overrides).expect("override resolves");
    assert_eq!(overridden.field(RecipeField::BodySizeCpt).value, 1500);
    assert_eq!(overridden.field(RecipeField::PrintColumns).value, 2);
    assert_eq!(
        encode_recipe_canonical(&custom).expect("overrides never affect encoding"),
        expected
    );
    assert!(!expected.contains("1500"));

    let mut reset = custom.clone();
    reset.reset(RecipeField::BodySpaceAfterCem);
    let after_reset = encode_recipe_canonical(&reset).expect("encode after reset");
    assert!(!after_reset.contains("space_after_cem"));
    let decoded_reset = decode_recipe(after_reset.as_bytes()).expect("decode after reset");
    assert_eq!(decoded_reset.get(RecipeField::BodySpaceAfterCem), None);
    assert_eq!(decoded_reset.get(RecipeField::BodyFirstLineCem), Some(175));
    let resolved_reset = resolve_recipe_with_defaults(&decoded_reset).expect("reset resolves");
    assert_eq!(
        resolved_reset.field(RecipeField::BodySpaceAfterCem).value,
        65
    );
    assert_eq!(
        resolved_reset.field(RecipeField::BodySpaceAfterCem).source,
        ValueSource::Builtin(BuiltinVersion::ReadingV1)
    );

    for field in [
        RecipeField::BodySizeCpt,
        RecipeField::BodyFirstLineCem,
        RecipeField::WebMeasureEm,
    ] {
        reset.reset(field);
    }
    assert_eq!(
        encode_recipe_canonical(&reset).expect("empty optional objects omitted"),
        "{\n  \"schema_version\": 1,\n  \"id\": \"my-handout\",\n  \"base\": \"builtin:reading@1\"\n}\n"
    );
}

#[test]
fn empty_optional_objects_decode_and_are_omitted_canonically() {
    let input = r#"{
      "schema_version": 1,
      "id": "empty-objects",
      "base": "builtin:compact@1",
      "roles": {"body": {}, "heading": {}, "caption": {}},
      "print": {},
      "web": {}
    }"#;
    let decoded = decode_recipe(input.as_bytes()).expect("empty optional objects are legal");
    for field in RecipeField::ALL {
        assert_eq!(decoded.get(field), None);
    }
    assert_eq!(
        encode_recipe_canonical(&decoded).expect("encode empty objects"),
        "{\n  \"schema_version\": 1,\n  \"id\": \"empty-objects\",\n  \"base\": \"builtin:compact@1\"\n}\n"
    );
}

#[test]
fn every_leaf_accepts_inclusive_bounds_and_rejects_adjacent_values() {
    for field in RecipeField::ALL {
        let (min, max) = field.range();
        for value in [min, max] {
            let json = recipe_with_leaf(field, &value.to_string());
            let decoded = decode_recipe(json.as_bytes())
                .unwrap_or_else(|error| panic!("{field:?} at {value} failed: {error}"));
            assert_eq!(decoded.get(field), Some(value));
            let encoded = encode_recipe_canonical(&decoded).expect("encode boundary");
            let round = decode_recipe(encoded.as_bytes()).expect("decode boundary round trip");
            assert_eq!(round.get(field), Some(value));
        }
        for value in [i64::from(min) - 1, i64::from(max) + 1] {
            let json = recipe_with_leaf(field, &value.to_string());
            let error = decode_err(json.as_bytes());
            assert_eq!(error.field(), Some(field), "{field:?} at {value}");
            assert_eq!(error.path(), field.as_str());
            if value < 0 {
                assert_eq!(error.kind(), RecipeIoErrorKind::SignedNumber);
            } else {
                assert_eq!(error.kind(), RecipeIoErrorKind::OutOfRange);
            }
            assert!(error.line().is_some());
            assert!(error.column().is_some());
        }
    }
}

#[test]
fn rejects_bom_invalid_utf8_trailing_values_and_malformed_json() {
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(minimal_recipe("bom").as_bytes());
    let error = decode_err(&with_bom);
    assert_eq!(error.kind(), RecipeIoErrorKind::ByteOrderMark);
    assert_eq!(error.path(), "$");
    assert_eq!(error.offset(), Some(0));

    let invalid_utf8 = b"{\"schema_version\":1,\"id\":\"\xFF\",\"base\":\"builtin:reading@1\"}";
    let error = decode_err(invalid_utf8);
    assert_eq!(error.kind(), RecipeIoErrorKind::InvalidUtf8);
    assert_eq!(error.path(), "$");
    assert_eq!(
        error.offset(),
        invalid_utf8.iter().position(|byte| *byte == 0xFF)
    );

    let trailing = format!("{} {{}}", minimal_recipe("trailing"));
    let error = decode_err(trailing.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::TrailingCharacters);
    assert_eq!(error.path(), "$");
    assert!(error.line().is_some());
    assert!(error.column().is_some());

    let trailing_value = format!("{} 1", minimal_recipe("trailing-number"));
    assert_eq!(
        decode_err(trailing_value.as_bytes()).kind(),
        RecipeIoErrorKind::TrailingCharacters
    );

    let bare_newline =
        b"{\"schema_version\":1,\"id\":\"line\nbreak\",\"base\":\"builtin:reading@1\"}";
    let error = decode_err(bare_newline);
    assert_eq!(error.kind(), RecipeIoErrorKind::MalformedJson);
    assert!(error.line().is_some());
    assert!(error.column().is_some());

    let bare_control = b"{\"schema_version\":1,\"id\":\"\x01\",\"base\":\"builtin:reading@1\"}";
    assert_eq!(
        decode_err(bare_control).kind(),
        RecipeIoErrorKind::MalformedJson
    );

    assert_eq!(decode_err(b"{").kind(), RecipeIoErrorKind::MalformedJson);
    assert_eq!(
        decode_err(b"{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",}").kind(),
        RecipeIoErrorKind::MalformedJson
    );
    assert_eq!(
        decode_err(b"{\"schema_version\":1,\"id\":\"\\x\",\"base\":\"builtin:reading@1\"}").kind(),
        RecipeIoErrorKind::MalformedJson
    );
}

#[test]
fn rejects_duplicate_keys_after_escape_decoding() {
    let duplicate_id =
        r#"{"schema_version":1,"id":"first","\u0069d":"second","base":"builtin:reading@1"}"#;
    let error = decode_err(duplicate_id.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::DuplicateField);
    assert_eq!(error.path(), "id");
    assert!(error.line().is_some());

    let duplicate_base = r#"{"schema_version":1,"id":"dup","base":"builtin:reading@1","ba\u0073e":"builtin:reading@1"}"#;
    let error = decode_err(duplicate_base.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::DuplicateField);
    assert_eq!(error.path(), "base");

    let duplicate_nested = r#"{
      "schema_version": 1,
      "id": "dup-nested",
      "base": "builtin:reading@1",
      "roles": {"body": {"size_cpt": 1200, "\u0073ize_cpt": 1200}}
    }"#;
    let error = decode_err(duplicate_nested.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::DuplicateField);
    assert_eq!(error.path(), "roles.body.size_cpt");

    let duplicate_object = r#"{
      "schema_version": 1,
      "id": "dup-object",
      "base": "builtin:reading@1",
      "roles": {},
      "ro\u006ces": {}
    }"#;
    let error = decode_err(duplicate_object.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::DuplicateField);
    assert_eq!(error.path(), "roles");
}

#[test]
fn rejects_unknown_and_missing_fields_at_every_level() {
    for (json, path) in [
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"extra\":1}".to_owned(), "$"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"\\u0078\":1}".to_owned(), "$"),
        (r#"{"schema_version":1,"id":"x","base":"builtin:reading@1","roles":{"x":{}}}"#.to_owned(), "roles"),
        (r#"{"schema_version":1,"id":"x","base":"builtin:reading@1","roles":{"body":{"x":1}}}"#.to_owned(), "roles.body"),
        (r#"{"schema_version":1,"id":"x","base":"builtin:reading@1","roles":{"heading":{"first_line_cem":0}}}"#.to_owned(), "roles.heading"),
        (r#"{"schema_version":1,"id":"x","base":"builtin:reading@1","roles":{"caption":{"space_after_cem":0}}}"#.to_owned(), "roles.caption"),
        (r#"{"schema_version":1,"id":"x","base":"builtin:reading@1","print":{"x":1}}"#.to_owned(), "print"),
        (r#"{"schema_version":1,"id":"x","base":"builtin:reading@1","web":{"x":1}}"#.to_owned(), "web"),
    ] {
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), RecipeIoErrorKind::UnknownField, "{json}");
        assert_eq!(error.path(), path, "{json}");
    }

    for (json, path) in [
        ("{}".to_owned(), "schema_version"),
        ("{\"schema_version\":1}".to_owned(), "id"),
        ("{\"schema_version\":1,\"id\":\"x\"}".to_owned(), "base"),
        (
            "{\"id\":\"x\",\"base\":\"builtin:reading@1\"}".to_owned(),
            "schema_version",
        ),
        (
            "{\"schema_version\":1,\"base\":\"builtin:reading@1\"}".to_owned(),
            "id",
        ),
        ("{\"schema_version\":1,\"id\":\"x\"}".to_owned(), "base"),
    ] {
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), RecipeIoErrorKind::MissingField, "{json}");
        assert_eq!(error.path(), path, "{json}");
    }
}

#[test]
fn rejects_bad_versions_ids_bases_and_wrong_json_types() {
    for (token, kind) in [
        ("2", RecipeIoErrorKind::UnsupportedSchemaVersion),
        ("0", RecipeIoErrorKind::UnsupportedSchemaVersion),
        ("-1", RecipeIoErrorKind::SignedNumber),
        ("-0", RecipeIoErrorKind::SignedNumber),
        ("1.0", RecipeIoErrorKind::NonIntegerNumber),
        ("1e0", RecipeIoErrorKind::NonIntegerNumber),
        ("\"1\"", RecipeIoErrorKind::InvalidType),
        ("null", RecipeIoErrorKind::InvalidType),
        ("true", RecipeIoErrorKind::InvalidType),
        ("[]", RecipeIoErrorKind::InvalidType),
        ("{}", RecipeIoErrorKind::InvalidType),
    ] {
        let json =
            format!("{{\"schema_version\":{token},\"id\":\"x\",\"base\":\"builtin:reading@1\"}}");
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), kind, "schema_version {token}");
        assert_eq!(error.path(), "schema_version");
    }

    for bad_id in ["", "Upper", "my_handout", "with space"] {
        let json =
            format!("{{\"schema_version\":1,\"id\":\"{bad_id}\",\"base\":\"builtin:reading@1\"}}");
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), RecipeIoErrorKind::InvalidId, "{bad_id}");
        assert_eq!(error.path(), "id");
    }
    let long_id = "a".repeat(65);
    let json =
        format!("{{\"schema_version\":1,\"id\":\"{long_id}\",\"base\":\"builtin:reading@1\"}}");
    assert_eq!(
        decode_err(json.as_bytes()).kind(),
        RecipeIoErrorKind::InvalidId
    );
    assert_eq!(
        decode_recipe(b"{\"schema_version\":1,\"id\":\"a-b-0\",\"base\":\"builtin:reading@1\"}")
            .expect("valid hyphen and digit id")
            .id
            .as_str(),
        "a-b-0"
    );

    for bad_base in [
        "builtin:reading@2",
        "builtin:compact@2",
        "reading-v1",
        "",
        "builtin:reading@1 ",
    ] {
        let json = format!("{{\"schema_version\":1,\"id\":\"x\",\"base\":\"{bad_base}\"}}");
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), RecipeIoErrorKind::InvalidBase, "{bad_base}");
        assert_eq!(error.path(), "base");
    }

    for (json, path) in [
        ("null".to_owned(), "$"),
        ("[]".to_owned(), "$"),
        ("true".to_owned(), "$"),
        ("\"text\"".to_owned(), "$"),
        ("1".to_owned(), "$"),
        ("{\"schema_version\":1,\"id\":null,\"base\":\"builtin:reading@1\"}".to_owned(), "id"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":1}".to_owned(), "base"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"roles\":null}".to_owned(), "roles"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"roles\":[]}".to_owned(), "roles"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"roles\":{\"body\":null}}".to_owned(), "roles.body"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"print\":true}".to_owned(), "print"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"web\":[]}".to_owned(), "web"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"roles\":{\"body\":{\"size_cpt\":null}}}".to_owned(), "roles.body.size_cpt"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"roles\":{\"body\":{\"size_cpt\":[]}}}".to_owned(), "roles.body.size_cpt"),
        ("{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"print\":{\"columns\":true}}".to_owned(), "print.columns"),
    ] {
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), RecipeIoErrorKind::InvalidType, "{json}");
        assert_eq!(error.path(), path, "{json}");
    }
}

#[test]
fn rejects_signed_fractional_exponential_and_overflowing_numbers() {
    let field = RecipeField::BodySizeCpt;
    for (token, kind) in [
        ("-1", RecipeIoErrorKind::SignedNumber),
        ("-0", RecipeIoErrorKind::SignedNumber),
        ("-1.5", RecipeIoErrorKind::SignedNumber),
        ("1200.0", RecipeIoErrorKind::NonIntegerNumber),
        ("1200.5", RecipeIoErrorKind::NonIntegerNumber),
        ("1.2e3", RecipeIoErrorKind::NonIntegerNumber),
        ("12E2", RecipeIoErrorKind::NonIntegerNumber),
        ("2147483648", RecipeIoErrorKind::IntegerOverflow),
        ("4294967296", RecipeIoErrorKind::IntegerOverflow),
        ("18446744073709551615", RecipeIoErrorKind::IntegerOverflow),
        (
            "999999999999999999999999999999",
            RecipeIoErrorKind::NonIntegerNumber,
        ),
    ] {
        let json = recipe_with_leaf(field, token);
        let error = decode_err(json.as_bytes());
        assert_eq!(error.kind(), kind, "token {token}");
        assert_eq!(error.path(), field.as_str());
        assert_eq!(error.field(), Some(field));
        assert!(error.line().is_some());
        assert!(error.column().is_some());
    }

    let error = decode_err(recipe_with_leaf(field, "-0").as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::SignedNumber);
    assert_eq!(error.path(), "roles.body.size_cpt");
}

#[test]
fn enforces_byte_depth_key_and_string_limits_inclusively() {
    let base = minimal_recipe("byte-limit");
    let mut exact_bytes = base.clone().into_bytes();
    exact_bytes.resize(MAX_RECIPE_BYTES, b' ');
    assert_eq!(exact_bytes.len(), MAX_RECIPE_BYTES);
    decode_recipe(&exact_bytes).expect("exactly 65536 bytes is accepted");
    let mut over_bytes = exact_bytes.clone();
    over_bytes.push(b' ');
    assert_eq!(over_bytes.len(), MAX_RECIPE_BYTES + 1);
    let error = decode_err(&over_bytes);
    assert_eq!(error.kind(), RecipeIoErrorKind::InputTooLarge);
    assert_eq!(error.path(), "$");

    let mut limits = RecipeIoLimits::DEFAULT;
    limits.max_depth = 3;
    decode_recipe_with_limits(READING.as_bytes(), &limits).expect("depth 3 accepts full preset");
    limits.max_depth = 2;
    let error = decode_recipe_with_limits(READING.as_bytes(), &limits)
        .expect_err("depth 2 rejects nested body");
    assert_eq!(error.kind(), RecipeIoErrorKind::DepthLimitExceeded);
    assert_eq!(error.path(), "roles.body");
    let minimal = minimal_recipe("depth");
    limits.max_depth = 1;
    decode_recipe_with_limits(minimal.as_bytes(), &limits).expect("depth 1 accepts root only");
    limits.max_depth = 0;
    let error =
        decode_recipe_with_limits(minimal.as_bytes(), &limits).expect_err("depth 0 rejects root");
    assert_eq!(error.kind(), RecipeIoErrorKind::DepthLimitExceeded);
    assert_eq!(error.path(), "$");

    let mut limits = RecipeIoLimits::DEFAULT;
    limits.max_keys = 19;
    decode_recipe_with_limits(READING.as_bytes(), &limits).expect("19 keys accepted");
    limits.max_keys = 18;
    let error =
        decode_recipe_with_limits(READING.as_bytes(), &limits).expect_err("19th key rejected");
    assert_eq!(error.kind(), RecipeIoErrorKind::KeyLimitExceeded);
    assert_eq!(error.path(), "web");
    limits.max_keys = 3;
    decode_recipe_with_limits(minimal.as_bytes(), &limits).expect("3 keys accepted");
    limits.max_keys = 2;
    let error =
        decode_recipe_with_limits(minimal.as_bytes(), &limits).expect_err("third key rejected");
    assert_eq!(error.kind(), RecipeIoErrorKind::KeyLimitExceeded);
    assert_eq!(error.path(), "$");

    let id_256 = "a".repeat(256);
    let json =
        format!("{{\"schema_version\":1,\"id\":\"{id_256}\",\"base\":\"builtin:reading@1\"}}");
    let error = decode_err(json.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::InvalidId);
    assert_eq!(error.path(), "id");
    let id_257 = "a".repeat(257);
    let json =
        format!("{{\"schema_version\":1,\"id\":\"{id_257}\",\"base\":\"builtin:reading@1\"}}");
    let error = decode_err(json.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::StringLimitExceeded);
    assert_eq!(error.path(), "id");

    let escaped_id = "\\u0061".repeat(257);
    let json =
        format!("{{\"schema_version\":1,\"id\":\"{escaped_id}\",\"base\":\"builtin:reading@1\"}}");
    assert_eq!(
        decode_err(json.as_bytes()).kind(),
        RecipeIoErrorKind::StringLimitExceeded
    );

    let key_256 = "k".repeat(256);
    let json = format!(
        "{{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"{key_256}\":1}}"
    );
    let error = decode_err(json.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::UnknownField);
    assert_eq!(error.path(), "$");
    let key_257 = "k".repeat(257);
    let json = format!(
        "{{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"{key_257}\":1}}"
    );
    let error = decode_err(json.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::StringLimitExceeded);
    assert_eq!(error.path(), "$");

    let mut limits = RecipeIoLimits::DEFAULT;
    limits.max_string_bytes = 17;
    decode_recipe_with_limits(minimal_recipe("a").as_bytes(), &limits)
        .expect("17-byte base value and shorter keys accepted");
    let key_17 = "k".repeat(17);
    let json = format!(
        "{{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"{key_17}\":1}}"
    );
    assert_eq!(
        decode_recipe_with_limits(json.as_bytes(), &limits)
            .expect_err("17-byte unknown key reaches unknown-field rejection")
            .kind(),
        RecipeIoErrorKind::UnknownField
    );
    let key_18 = "k".repeat(18);
    let json = format!(
        "{{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"{key_18}\":1}}"
    );
    let error = decode_recipe_with_limits(json.as_bytes(), &limits)
        .expect_err("18-byte key exceeds 17-byte limit");
    assert_eq!(error.kind(), RecipeIoErrorKind::StringLimitExceeded);
    let id_18 = "a".repeat(18);
    let json =
        format!("{{\"schema_version\":1,\"id\":\"{id_18}\",\"base\":\"builtin:reading@1\"}}");
    let error = decode_recipe_with_limits(json.as_bytes(), &limits)
        .expect_err("18-byte id exceeds 17-byte limit");
    assert_eq!(error.kind(), RecipeIoErrorKind::StringLimitExceeded);
    assert_eq!(error.path(), "id");
    let id_17 = "a".repeat(17);
    let json =
        format!("{{\"schema_version\":1,\"id\":\"{id_17}\",\"base\":\"builtin:reading@1\"}}");
    decode_recipe_with_limits(json.as_bytes(), &limits).expect("17-byte id accepted");
}

#[test]
fn bounded_reader_never_reads_more_than_limit_plus_one() {
    let input = minimal_recipe("reader");
    let bytes = read_recipe_bounded(Cursor::new(input.as_bytes())).expect("read");
    assert_eq!(bytes, input.as_bytes());

    let exact = {
        let mut value = input.clone().into_bytes();
        value.resize(MAX_RECIPE_BYTES, b' ');
        value
    };
    assert_eq!(
        read_recipe_bounded(Cursor::new(&exact))
            .expect("exact limit")
            .len(),
        MAX_RECIPE_BYTES
    );

    struct CountingReader {
        remaining: usize,
        read: usize,
    }
    impl Read for CountingReader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Ok(0);
            }
            let count = buffer.len().min(self.remaining);
            for slot in &mut buffer[..count] {
                *slot = b' ';
            }
            self.remaining -= count;
            self.read += count;
            Ok(count)
        }
    }

    let mut reader = CountingReader {
        remaining: MAX_RECIPE_BYTES + 1000,
        read: 0,
    };
    let error = read_recipe_bounded(&mut reader).expect_err("oversized stream");
    assert_eq!(error.kind(), RecipeIoErrorKind::InputTooLarge);
    assert_eq!(error.path(), "$");
    assert!(reader.read <= MAX_RECIPE_BYTES + 1);
    assert_eq!(reader.read, MAX_RECIPE_BYTES + 1);

    let mut limits = RecipeIoLimits::DEFAULT;
    limits.max_bytes = 4;
    assert_eq!(
        read_recipe_bounded_with_limits(Cursor::new(b"abcd"), &limits).expect("at limit"),
        b"abcd"
    );
    let error =
        read_recipe_bounded_with_limits(Cursor::new(b"abcde"), &limits).expect_err("over limit");
    assert_eq!(error.kind(), RecipeIoErrorKind::InputTooLarge);

    struct FailingReader;
    impl Read for FailingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read failure"))
        }
    }
    let error = read_recipe_bounded(FailingReader).expect_err("io failure");
    assert_eq!(error.kind(), RecipeIoErrorKind::ReadFailed);
    assert_eq!(error.path(), "$");
}

#[test]
fn canonical_writer_reports_validation_errors_before_writing() {
    let mut invalid_schema = LayoutRecipe::new(
        RecipeId::new("schema").expect("id"),
        BuiltinVersion::ReadingV1,
    );
    invalid_schema.schema_version = 2;
    let error = encode_recipe_canonical(&invalid_schema).expect_err("schema 2 rejected");
    assert_eq!(error.kind(), RecipeIoErrorKind::UnsupportedSchemaVersion);
    assert_eq!(error.path(), "schema_version");
    assert_eq!(error.field(), None);

    let mut out_of_range = LayoutRecipe::new(
        RecipeId::new("range").expect("id"),
        BuiltinVersion::ReadingV1,
    );
    out_of_range.set(RecipeField::BodySizeCpt, Some(799));
    let error = encode_recipe_canonical(&out_of_range).expect_err("799 rejected");
    assert_eq!(error.kind(), RecipeIoErrorKind::OutOfRange);
    assert_eq!(error.path(), "roles.body.size_cpt");
    assert_eq!(error.field(), Some(RecipeField::BodySizeCpt));
    assert_eq!(error.offset(), None);
    assert_eq!(error.line(), None);
    assert_eq!(error.column(), None);

    let mut buffer = Vec::new();
    let error = write_recipe_canonical(&out_of_range, &mut buffer)
        .expect_err("write rejects invalid recipe");
    assert_eq!(error.kind(), RecipeIoErrorKind::OutOfRange);
    assert!(buffer.is_empty(), "validation errors must write no bytes");

    let custom = LayoutRecipe::new(
        RecipeId::new("my-handout").expect("id"),
        BuiltinVersion::ReadingV1,
    );
    let mut buffer = Vec::new();
    write_recipe_canonical(&custom, &mut buffer).expect("write canonical");
    assert_eq!(
        buffer,
        encode_recipe_canonical(&custom)
            .expect("encode")
            .into_bytes()
    );

    struct FailingWriter;
    impl Write for FailingWriter {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("write failure"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let error = write_recipe_canonical(&custom, &mut FailingWriter).expect_err("io failure");
    assert_eq!(error.kind(), RecipeIoErrorKind::WriteFailed);
    assert_eq!(error.path(), "$");
}

#[test]
fn errors_do_not_echo_input_strings_or_bodies() {
    let sentinel = "secret-body-token";
    let unknown = format!(
        "{{\"schema_version\":1,\"id\":\"x\",\"base\":\"builtin:reading@1\",\"{sentinel}\":1}}"
    );
    let error = decode_err(unknown.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::UnknownField);
    assert!(!format!("{error}").contains(sentinel));
    assert!(!format!("{error:?}").contains(sentinel));

    let bad_base = format!("{{\"schema_version\":1,\"id\":\"x\",\"base\":\"{sentinel}\"}}");
    let error = decode_err(bad_base.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::InvalidBase);
    assert!(!format!("{error}").contains(sentinel));
    assert!(!format!("{error:?}").contains(sentinel));

    let bad_id = format!(
        "{{\"schema_version\":1,\"id\":\"{}\",\"base\":\"builtin:reading@1\"}}",
        sentinel.to_uppercase()
    );
    let error = decode_err(bad_id.as_bytes());
    assert_eq!(error.kind(), RecipeIoErrorKind::InvalidId);
    assert!(!format!("{error}").contains(&sentinel.to_uppercase()));
    assert!(!format!("{error:?}").contains(&sentinel.to_uppercase()));
    assert!(error.to_string().contains("id"));
    assert!(error.to_string().contains("line"));
}
