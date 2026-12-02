use cassiopeia_uri_template::{encoding::encode_inserted, not_text::NotText};
use serde_json::Value as JsonValue;
use std::borrow::Cow;

/// The text `value` encodes to, the rule of the `uri_segment` filter: the text a URI template
/// inserts for `value` (see [`encode_inserted`]), so a value the filter encodes and the same value
/// a URI template inserts into its literal text give one text.
///
/// Text is used as it is and a number as its JSON text, normalized to NFC and percent-encoded
/// outside RFC 3986 `pchar`. Null gives null, which names no value, and empty text gives empty text.
///
/// # Errors
/// Returns [`NotText`] naming the shape of a boolean, an array or an object, which a URI template
/// refuses to insert.
pub fn uri_segment(value: &JsonValue) -> Result<JsonValue, NotText> {
    if value.is_null() {
        return Ok(JsonValue::Null);
    }
    // Of a value that is not null, only empty text names nothing to insert, and it encodes to
    // itself.
    Ok(JsonValue::String(encode_inserted(value)?.map_or_else(String::new, Cow::into_owned)))
}

#[cfg(test)]
mod tests {
    use crate::{
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            failure_kind::FailureKind,
            filter::uri_segment::uri_segment,
            input_reading::InputReading,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::{
        entity::{attribute_path::AttributePath, name::NameBuf},
        value::omitted_nulls::OmittedNulls,
    };
    use cassiopeia_uri_template::{non_text_shape::NonTextShape, not_text::NotText};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{error::Error, path::Path, sync::Arc};

    /// The text `value` encodes to.
    fn encoded(value: &JsonValue) -> JsonValue {
        uri_segment(value).unwrap()
    }

    /// What `source`, the `value` of a mapping format v5 `Property`, resolves to over `record`.
    fn resolved(source: &str, record: &JsonValue) -> Result<JsonValue, TemplateError> {
        let mut runner = TemplateRunner::new();
        let location = TemplateLocation::new(
            Arc::from(Path::new("station.json5")),
            TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("link").unwrap())),
        );
        let compiled = runner.compile(&TemplateSource::new(source), &location, TemplateNamespaces::Entities).unwrap();
        let variables = InputReading::none();

        runner
            .resolver()
            .resolve(&compiled, TemplateInput::new(record, &variables), &mut OmittedNulls::default())
    }

    /// The causes a failure of `source` over `record` chains, from its hint on.
    fn causes(source: &str, record: &JsonValue) -> Vec<String> {
        let error = resolved(source, record).unwrap_err();
        let mut causes = Vec::new();
        let mut cause = error.source();
        while let Some(current) = cause {
            causes.push(current.to_string());
            cause = current.source();
        }
        causes
    }

    #[test]
    fn every_row_of_the_uri_segment_table_holds() {
        for (value, segment) in [
            (json!("A-17"), "A-17"),
            (json!("A 17"), "A%2017"),
            (json!("A/17"), "A%2F17"),
            (json!("München"), "M%C3%BCnchen"),
            (json!("\u{e9}"), "%C3%A9"),
            (json!("e\u{301}"), "%C3%A9"),
            (json!("50%"), "50%25"),
            (json!("a:b"), "a:b"),
            (json!("x?y#z"), "x%3Fy%23z"),
            (json!(7), "7"),
            (json!(2.5), "2.5"),
        ] {
            assert_eq!(encoded(&value), json!(segment), "{value}");
        }
    }

    #[test]
    fn composed_and_decomposed_spellings_of_one_character_give_one_segment() {
        assert_eq!(encoded(&json!("Mu\u{308}nchen")), encoded(&json!("M\u{fc}nchen")));
        assert_eq!(encoded(&json!("e\u{301}")), encoded(&json!("\u{e9}")));
    }

    #[test]
    fn every_unreserved_character_sub_delimiter_colon_and_at_sign_is_kept() {
        let kept = "AZaz09-._~!$&'()*+,;=:@";

        assert_eq!(encoded(&json!(kept)), json!(kept));
    }

    #[test]
    fn every_other_ascii_character_is_encoded_with_uppercase_hexadecimal_digits() {
        for (character, encoding) in [
            (" ", "%20"),
            ("\"", "%22"),
            ("#", "%23"),
            ("%", "%25"),
            ("/", "%2F"),
            ("<", "%3C"),
            (">", "%3E"),
            ("?", "%3F"),
            ("[", "%5B"),
            ("\\", "%5C"),
            ("]", "%5D"),
            ("^", "%5E"),
            ("`", "%60"),
            ("{", "%7B"),
            ("|", "%7C"),
            ("}", "%7D"),
        ] {
            assert_eq!(encoded(&json!(character)), json!(encoding), "{character}");
        }
    }

    #[test]
    fn every_byte_of_a_character_outside_ascii_is_encoded() {
        assert_eq!(encoded(&json!("\u{17d}")), json!("%C5%BD"));
        assert_eq!(encoded(&json!("\u{20ac}")), json!("%E2%82%AC"));
    }

    #[test]
    fn null_gives_null_and_empty_text_gives_empty_text() {
        assert_eq!(encoded(&json!(null)), JsonValue::Null);
        assert_eq!(encoded(&json!("")), json!(""));
    }

    #[test]
    fn a_boolean_an_array_and_an_object_are_refused_naming_their_shape() {
        let refusals = [json!(true), json!(["a"]), json!({"a": 1})].map(|value| uri_segment(&value).unwrap_err());

        assert_eq!(
            refusals,
            [NotText(NonTextShape::Boolean), NotText(NonTextShape::Array), NotText(NonTextShape::Object)]
        );
    }

    #[test]
    fn a_plain_reference_gives_the_encoded_value_as_text() {
        for (value, segment) in [(json!("A/17"), "A%2F17"), (json!("x?y#z"), "x%3Fy%23z"), (json!(7), "7"), (json!(2.5), "2.5")] {
            assert_eq!(resolved("{{ v | uri_segment }}", &json!({ "v": value })).unwrap(), json!(segment), "{value}");
        }
    }

    #[test]
    fn a_plain_reference_over_a_missing_null_or_empty_field_gives_nothing() {
        for record in [json!({}), json!({"v": null}), json!({"v": ""})] {
            assert_eq!(resolved("{{ v | uri_segment }}", &record).unwrap(), JsonValue::Null, "{record}");
        }
    }

    #[test]
    fn a_plain_reference_over_a_value_that_is_no_text_fails_as_the_template_naming_its_shape() {
        for (value, shape) in [
            (json!(true), NonTextShape::Boolean),
            (json!(["a"]), NonTextShape::Array),
            (json!({"a": 1}), NonTextShape::Object),
        ] {
            let error = resolved("{{ v | uri_segment }}", &json!({ "v": value })).unwrap_err();

            assert!(
                matches!(error.failure.as_ref(), ResolutionFailure::Unencodable { source, .. } if *source == NotText(shape)),
                "{value}: {error:?}"
            );
            assert_eq!(FailureKind::from(&error), FailureKind::Unresolved, "{value}");
            assert_eq!(
                causes("{{ v | uri_segment }}", &json!({ "v": value })),
                [
                    "`{{ v | uri_segment }}` could not encode the value it was given".to_owned(),
                    format!("{shape} cannot be inserted into a URI"),
                ]
            );
        }
    }

    #[test]
    fn inside_an_expression_the_filter_gives_the_encoded_value() {
        assert_eq!(
            resolved("{{ 'urn:ngsi-ld:Station:' ~ (v | uri_segment) }}", &json!({"v": "A/17"})).unwrap(),
            json!("urn:ngsi-ld:Station:A%2F17")
        );
    }

    #[test]
    fn inside_an_expression_a_missing_field_fails_to_render_and_the_hint_names_it() {
        let error = resolved("{{ 'urn:ngsi-ld:Station:' ~ (v | uri_segment) }}", &json!({})).unwrap_err();

        assert!(
            matches!(error.failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "v"),
            "{error:?}"
        );
        assert_eq!(FailureKind::from(&error), FailureKind::Unresolved);
    }

    #[test]
    fn inside_an_expression_a_value_that_is_no_text_fails_to_render_naming_its_shape() {
        let error = resolved("{{ 'urn:ngsi-ld:Station:' ~ (v | uri_segment) }}", &json!({"v": true})).unwrap_err();

        assert_eq!(FailureKind::from(&error), FailureKind::Unresolved);
        assert!(
            causes("{{ 'urn:ngsi-ld:Station:' ~ (v | uri_segment) }}", &json!({"v": true}))
                .iter()
                .any(|cause| cause.contains("`uri_segment` could not encode the value it was given: a boolean cannot be inserted into a URI")),
            "{error:?}"
        );
    }
}
