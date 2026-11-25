use crate::id_error::IdError;
use cassiopeia_mapping::template::{resolver::TemplateResolver, template_input::TemplateInput, uri::compiled_uri_template::CompiledUriTemplate};
use cassiopeia_uri_template::rendered_uri::RenderedUri;
use urn_rs::Urn;

/// Renders a URI template for one record into the URN it names, or `None` when it names none.
///
/// # Errors
/// Returns [`IdError::Template`] when a template fails to render, [`IdError::Uri`] when the URI is
/// not one, and [`IdError::NotUrn`] when it is an absolute URI but no URN.
pub(crate) fn render_urn(resolver: &TemplateResolver, template: &CompiledUriTemplate, input: TemplateInput<'_>) -> Result<Option<Urn>, IdError> {
    resolver.resolve_uri(template, input)?.map(urn_of).transpose()
}

/// Renders a URI template in a list position for one record into the URNs it names, in order.
///
/// # Errors
/// Returns the errors of [`render_urn`] for the first URI that fails.
pub(crate) fn render_urns(resolver: &TemplateResolver, template: &CompiledUriTemplate, input: TemplateInput<'_>) -> Result<Vec<Urn>, IdError> {
    resolver.resolve_uri_list(template, input)?.into_iter().map(urn_of).collect()
}

/// The URN a rendered URI is, refusing an absolute URI of any other scheme.
fn urn_of(uri: RenderedUri) -> Result<Urn, IdError> {
    match uri {
        RenderedUri::Urn(urn) => Ok(urn),
        RenderedUri::Other(uri) => Err(IdError::NotUrn {
            uri: uri.into_inner().into_boxed_str(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use crate::{expander_fixture::compiled_with_resolver, identifier::render_urn};
    use cassiopeia_mapping::template::{run_variables::RunVariables, template_input::TemplateInput};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// The id an `AircraftType` named by `identity` is minted for one record, or `None` when the
    /// identity names no entity.
    fn minted(identity: &str, data: &Value) -> Option<String> {
        let (mapping, resolver) = compiled_with_resolver(
            &r#"{
                version: "v4",
                dataModel: "AircraftType",
                identity: { entityName: "IDENTITY" },
                attributes: { codeIATA: { source: "{{ code }}" } },
            }"#
            .replace("IDENTITY", identity),
        );

        render_urn(&resolver, mapping.entities()[0].id(), TemplateInput::new(data, &RunVariables::none()))
            .unwrap()
            .map(|urn| urn.to_string())
    }

    #[test]
    fn an_identity_resolving_to_null_is_empty_rather_than_the_text_null() {
        assert_eq!(minted("{{ code }}", &json!({"code": null})), None);
    }

    #[test]
    fn an_identity_over_a_missing_field_is_empty_rather_than_the_text_null() {
        assert_eq!(minted("{{ code }}", &json!({})), None);
    }

    #[test]
    fn a_composite_identity_over_a_missing_null_or_empty_field_is_empty_rather_than_the_text_null() {
        for record in [json!({}), json!({"code": null}), json!({"code": ""})] {
            assert_eq!(minted("Type-{{ code }}", &record), None, "{record}");
        }
    }

    #[test]
    fn a_composite_identity_with_its_field_present_mints_its_urn() {
        assert_eq!(
            minted("Type-{{ code }}", &json!({"code": 320})),
            Some("urn:ngsi-ld:AircraftType:Type-320".to_owned())
        );
    }

    #[test]
    fn an_identity_resolving_to_empty_text_is_empty() {
        assert_eq!(minted("{{ code }}", &json!({"code": ""})), None);
    }

    #[test]
    fn a_tera_identity_rendering_empty_text_is_empty() {
        assert_eq!(minted("{% if code %}{{ code }}{% endif %}", &json!({"code": null})), None);
    }

    #[test]
    fn an_identity_cleaning_to_nothing_is_empty() {
        assert_eq!(minted("{{ code }}", &json!({"code": "!?"})), None);
    }

    #[test]
    fn a_literal_identity_cleaning_to_nothing_is_empty() {
        assert_eq!(minted("!?", &json!({"code": "E7W"})), None);
    }

    #[test]
    fn a_literal_identity_in_a_one_record_feed_mints_the_identity_as_written() {
        assert_eq!(
            minted("AircraftType", &json!({"code": "E7W"})),
            Some("urn:ngsi-ld:AircraftType:AircraftType".to_owned())
        );
    }

    #[test]
    fn a_literal_identity_mints_the_same_urn_for_every_record_whatever_its_attributes_read() {
        let urns: Vec<Option<String>> = ["E7W", "320", "77W"]
            .into_iter()
            .map(|code| minted("AircraftType", &json!({ "code": code })))
            .collect();

        assert_eq!(urns, vec![Some("urn:ngsi-ld:AircraftType:AircraftType".to_owned()); 3]);
    }

    #[test]
    fn a_present_identity_mints_its_urn() {
        assert_eq!(minted("{{ code }}", &json!({"code": "E7W"})), Some("urn:ngsi-ld:AircraftType:E7W".to_owned()));
    }

    #[test]
    fn a_numeric_identity_mints_its_digits() {
        assert_eq!(minted("{{ code }}", &json!({"code": 320})), Some("urn:ngsi-ld:AircraftType:320".to_owned()));
    }

    #[test]
    fn an_identity_mints_the_segment_the_ascii_id_cleaning_gives_and_no_entity_when_it_gives_none() {
        let texts = [
            ("E7W", Some("E7W")),
            ("E 7/W", Some("E7W")),
            ("hello-world_42", Some("hello-world_42")),
            ("hello world", Some("helloworld")),
            ("  a!b@c  ", Some("abc")),
            ("München", Some("Munchen")),
            ("München Hbf", Some("MunchenHbf")),
            ("", None),
            ("---___aaa", Some("---___aaa")),
            ("abcdefg!hijklmno", Some("abcdefghijklmno")),
            ("\"\"", None),
            (" !? ", None),
            ("-", None),
            ("_", None),
            ("- _ -", None),
            ("—", None),
            ("–", None),
            ("-a", Some("-a")),
            ("_7_", Some("_7_")),
            ("A—B", Some("A--B")),
        ];
        let others = [
            (json!(1.5), Some("15")),
            (json!(320), Some("320")),
            (json!(true), Some("true")),
            (json!(["a", "b"]), Some("ab")),
            (json!(null), None),
        ];
        let codes = texts.into_iter().map(|(text, segment)| (Value::from(text), segment)).chain(others);

        for (code, segment) in codes {
            let expected = segment.map(|segment| format!("urn:ngsi-ld:AircraftType:{segment}"));
            assert_eq!(minted("{{ code }}", &json!({ "id": 1, "code": code })), expected, "{code}");
            assert_eq!(
                minted("{% if id %}{{ code }}{% endif %}", &json!({ "id": 1, "code": code })),
                expected,
                "{code} through Tera"
            );
        }
    }
}
