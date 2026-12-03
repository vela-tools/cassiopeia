use crate::template::filter::{filter_failure::FilterFailure, not_utf8::NotUtf8, unfit_value::UnfitValue};
use cassiopeia_uri_template::non_text_shape::NonTextShape;
use percent_encoding::percent_decode_str;
use serde_json::Value as JsonValue;
use std::borrow::Cow;

/// The text `value` percent-decodes to, the rule of the `percent_decode` filter: every `%` followed by
/// two hexadecimal digits, of either case, replaced by the byte the digits name (RFC 3986 section
/// 2.1), and the bytes that result read as UTF-8.
///
/// The text is decoded once, so `%2541` gives `%41`. A `%` that two hexadecimal digits do not follow
/// is kept as it is, and `+` stays `+`: it stands for a space only in form encoding, which is another
/// convention. The decoded text is not normalized, since NGSI-LD keeps a value's content as its
/// provider sent it (ETSI GS CIM 009 v1.9.1 clause 4.6.4). Null gives null, which names no value, and
/// empty text gives empty text. Text without an encoding is given back as it is, without a copy when
/// `value` is owned.
///
/// # Errors
/// Returns [`FilterFailure::Unfit`] naming the shape of a number, a boolean, an array or an object,
/// none of which is text, and [`FilterFailure::NotUtf8`] for text whose decoded bytes are no UTF-8.
pub fn percent_decode(value: Cow<'_, JsonValue>) -> Result<JsonValue, FilterFailure> {
    let shape = match value.as_ref() {
        JsonValue::Null => return Ok(JsonValue::Null),
        JsonValue::String(text) => {
            // The position a UTF-8 error gives counts decoded bytes, which the text a mapping author
            // reads does not show, so the failure quotes the text alone.
            let decoded = percent_decode_str(text).decode_utf8().map_err(|_| NotUtf8(Box::from(text.as_str())))?;
            return Ok(match decoded {
                Cow::Owned(decoded) => JsonValue::String(decoded),
                // Nothing was encoded, so the value is its own result: an owned one is moved, and
                // only a borrowed one is copied, since the record keeps its own.
                Cow::Borrowed(_) => value.into_owned(),
            });
        }
        JsonValue::Bool(_) => NonTextShape::Boolean,
        JsonValue::Number(_) => NonTextShape::Number,
        JsonValue::Array(_) => NonTextShape::Array,
        JsonValue::Object(_) => NonTextShape::Object,
    };
    Err(UnfitValue::NotTextToDecode(shape).into())
}

#[cfg(test)]
mod tests {
    use crate::{
        template::{
            TemplateSource,
            compile_error::TemplateCompileError,
            error::ResolutionFailure,
            failure_kind::FailureKind,
            filter::{
                filter_failure::FilterFailure,
                not_utf8::NotUtf8,
                percent_decode::percent_decode,
                resolution_fixture::{causes, resolved},
                unfit_value::UnfitValue,
            },
            runner::TemplateRunner,
            template_namespaces::TemplateNamespaces,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{borrow::Cow, path::Path, sync::Arc};

    /// The plain reference every test of a value resolves.
    const DECODED: &str = "{{ v | percent_decode }}";

    /// The template that reads `v` inside a larger expression.
    const DEVICE: &str = "{{ 'Device ' ~ (v | percent_decode) }}";

    /// What `{{ v | percent_decode }}` resolves to over a record whose `v` is `value`, expecting it
    /// to resolve.
    fn decoded(value: &str) -> JsonValue {
        resolved(DECODED, &json!({ "v": value })).unwrap()
    }

    #[test]
    fn encoded_bytes_are_decoded_as_utf_8() {
        assert_eq!(decoded("Sensor%20%3CA%3E"), json!("Sensor <A>"));
        assert_eq!(decoded("Espa%C3%B1a"), json!("España"));
        assert_eq!(decoded("espa%c3%b1a"), json!("españa"));
    }

    #[test]
    fn text_without_encodings_is_unchanged() {
        assert_eq!(decoded("Sensor B"), json!("Sensor B"));
    }

    #[test]
    fn a_plus_stays_a_plus() {
        assert_eq!(decoded("a+b"), json!("a+b"));
    }

    #[test]
    fn a_percent_without_two_hex_digits_is_kept() {
        for text in ["100%", "50%zz", "%4"] {
            assert_eq!(decoded(text), json!(text), "{text}");
        }
    }

    #[test]
    fn text_is_decoded_once() {
        assert_eq!(decoded("%2541"), json!("%41"));
    }

    #[test]
    fn the_decoded_text_is_not_normalized() {
        assert_eq!(decoded("e%CC%81"), json!("e\u{301}"));
    }

    #[test]
    fn the_rule_gives_null_for_null_and_empty_text_for_empty_text() {
        assert_eq!(percent_decode(Cow::Owned(json!(null))), Ok(JsonValue::Null));
        assert_eq!(percent_decode(Cow::Owned(json!(""))), Ok(json!("")));
    }

    #[test]
    fn the_rule_gives_borrowed_and_owned_text_alike() {
        for text in [json!("Sensor B"), json!("Sensor%20B")] {
            // The owned call consumes a copy, so the borrowed call can read the original.
            assert_eq!(percent_decode(Cow::Borrowed(&text)), percent_decode(Cow::Owned(text.clone())), "{text}");
        }
    }

    #[test]
    fn the_rule_refuses_a_value_that_is_no_text_naming_its_shape() {
        for (value, shape) in [
            (json!(5), NonTextShape::Number),
            (json!(true), NonTextShape::Boolean),
            (json!([1]), NonTextShape::Array),
            (json!({}), NonTextShape::Object),
        ] {
            assert_eq!(
                percent_decode(Cow::Borrowed(&value)),
                Err(FilterFailure::Unfit(UnfitValue::NotTextToDecode(shape))),
                "{value}"
            );
        }
    }

    #[test]
    fn bytes_that_are_no_utf_8_fail_the_template() {
        let error = resolved(DECODED, &json!({"v": "%FF"})).unwrap_err();

        assert!(
            matches!(error.failure.as_ref(), ResolutionFailure::NotUtf8 { source, .. } if *source == NotUtf8(Box::from("%FF"))),
            "{error:?}"
        );
        assert_eq!(FailureKind::from(&error), FailureKind::Unresolved);
        assert_eq!(
            causes(&error),
            [
                "`{{ v | percent_decode }}` could not decode the value it was given",
                "`%FF` decodes to bytes that are no UTF-8",
            ]
        );
    }

    #[test]
    fn inside_a_larger_expression_bytes_that_are_no_utf_8_fail_naming_the_filter() {
        let error = resolved(DEVICE, &json!({"v": "%FF"})).unwrap_err();

        assert_eq!(FailureKind::from(&error), FailureKind::Unresolved);
        assert!(
            causes(&error)
                .iter()
                .any(|cause| cause.contains("`percent_decode` could not decode the value it was given: `%FF` decodes to bytes that are no UTF-8")),
            "{error:?}"
        );
    }

    #[test]
    fn a_value_that_is_no_text_fails_the_template() {
        for (value, shape) in [
            (json!(5), NonTextShape::Number),
            (json!(true), NonTextShape::Boolean),
            (json!([1]), NonTextShape::Array),
            (json!({}), NonTextShape::Object),
        ] {
            let error = resolved(DECODED, &json!({ "v": value })).unwrap_err();

            assert!(
                matches!(error.failure.as_ref(), ResolutionFailure::Unfit { source, .. } if source.shape() == shape),
                "{value}: {error:?}"
            );
            assert_eq!(FailureKind::from(&error), FailureKind::Unresolved, "{value}");
            assert_eq!(
                causes(&error),
                [
                    "`{{ v | percent_decode }}` could not take the value it was given".to_owned(),
                    format!("{shape} is no text to percent-decode"),
                ]
            );
        }
    }

    #[test]
    fn a_missing_or_null_field_gives_nothing() {
        for record in [json!({}), json!({"v": null}), json!({"v": ""})] {
            assert_eq!(resolved(DECODED, &record).unwrap(), JsonValue::Null, "{record}");
        }
    }

    #[test]
    fn inside_a_larger_expression_a_null_or_empty_field_joins_as_empty_text() {
        for record in [json!({"v": null}), json!({"v": ""})] {
            assert_eq!(resolved(DEVICE, &record).unwrap(), json!("Device "), "{record}");
        }
    }

    #[test]
    fn inside_a_larger_expression_a_missing_field_fails_and_the_hint_names_it() {
        assert_eq!(resolved(DEVICE, &json!({"v": "%3CA%3E"})).unwrap(), json!("Device <A>"));

        let error = resolved(DEVICE, &json!({})).unwrap_err();

        assert!(
            matches!(error.failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "v"),
            "{error:?}"
        );
        assert_eq!(FailureKind::from(&error), FailureKind::Unresolved);
    }

    #[test]
    fn the_filter_is_suggested_for_a_misspelling() {
        let location = TemplateLocation::new(Arc::from(Path::new("device.json5")), TemplateSite::EntityName);
        let error = *TemplateRunner::new()
            .compile(&TemplateSource::new("{{ v | percent_decod }}"), &location, TemplateNamespaces::Entities)
            .unwrap_err();

        assert!(
            matches!(
                &error,
                TemplateCompileError::MisspelledCallable {
                    suggestion: "percent_decode",
                    ..
                }
            ),
            "{error}"
        );
    }
}
