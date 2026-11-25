use crate::id_error::IdError;
use cassiopeia_mapping::{
    document::{item_source::ItemSource, template_form::Compiled},
    template::{resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::Value as JsonValue;

/// The items an `each` list gives for the record `input` reads, in order.
///
/// A template's array gives its elements, and any other value one item; a null, as the value or as
/// an element, gives none. A mapping format v4 list gives the identifier tokens of its source, each
/// as text.
///
/// # Errors
/// Returns [`IdError::Template`] when a template the items are read from fails to render.
pub(crate) fn item_tokens(resolver: &TemplateResolver, items: &ItemSource<Compiled>, input: TemplateInput<'_>) -> Result<Vec<JsonValue>, IdError> {
    match items {
        ItemSource::Template(template) => Ok(
            match resolver.resolve(template, input, &mut OmittedNulls::default()).map_err(IdError::Template)? {
                JsonValue::Array(items) => items.into_iter().filter(|item| !item.is_null()).collect(),
                JsonValue::Null => Vec::new(),
                item @ (JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => vec![item],
            },
        ),
        ItemSource::V4Tokens(templates) => Ok(resolver
            .resolve_tokens(templates.as_slice(), input)
            .map_err(IdError::Template)?
            .into_iter()
            .map(JsonValue::String)
            .collect()),
    }
}

#[cfg(test)]
mod tests {
    use crate::{expander_fixture::compiled_with_resolver, id_error::IdError, item_tokens::item_tokens};
    use cassiopeia_mapping::template::{run_variables::RunVariables, template_input::TemplateInput};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// The items the `each` list of the synthetic entity of a `ListRelationship` reading `source`
    /// gives for one record.
    fn items_of(source: &str, data: &Value) -> Result<Vec<Value>, IdError> {
        let document = format!(
            r#"{{
                version: "v4",
                dataModel: "Mountain",
                identity: {{ entityName: "M-{{{{ id }}}}" }},
                attributes: {{
                    hasCountry: {{
                        type: "ListRelationship",
                        source: {source},
                        target: {{ entity: "Country" }},
                        syntheticEntity: {{
                            dataModel: "Country",
                            identity: {{ entityName: "{{{{ this[0] }}}}" }},
                            attributes: {{ name: {{ source: "{{{{ this[0] }}}}" }} }},
                        }},
                    }},
                }},
            }}"#
        );
        let (mapping, resolver) = compiled_with_resolver(&document);
        let each = mapping.entities()[0].each().as_ref().unwrap();

        item_tokens(&resolver, each.items(), TemplateInput::new(data, &RunVariables::none()))
    }

    #[test]
    fn delimited_text_splits_at_whitespace_and_commas_into_its_items() {
        let items = items_of(r#""{{ countries }}""#, &json!({"id": 1, "countries": "Nepal, China  Tibet,,India"}));

        assert_eq!(items.unwrap(), ["Nepal", "China", "Tibet", "India"]);
    }

    #[test]
    fn an_array_gives_its_items_and_splits_each_text_item_too() {
        let items = items_of(r#""{{ countries }}""#, &json!({"id": 1, "countries": ["Nepal", "China, Tibet", ["India"]]}));

        assert_eq!(items.unwrap(), ["Nepal", "China", "Tibet", "India"]);
    }

    #[test]
    fn several_sources_give_their_items_in_order() {
        let items = items_of(
            r#"["{{ west }}", "{{ east }}"]"#,
            &json!({"id": 1, "west": "Nepal", "east": ["China", "Tibet"]}),
        );

        assert_eq!(items.unwrap(), ["Nepal", "China", "Tibet"]);
    }

    #[test]
    fn a_source_the_record_does_not_carry_gives_no_items() {
        for data in [json!({"id": 1}), json!({"id": 1, "countries": null}), json!({"id": 1, "countries": " , "})] {
            assert_eq!(items_of(r#""{{ countries }}""#, &data).unwrap(), [] as [String; 0], "{data}");
        }
    }

    #[test]
    fn a_template_that_fails_to_render_is_a_template_error() {
        let items = items_of(r#""{{ missing | split(pat=' ') }}""#, &json!({"id": 1}));

        assert!(matches!(items, Err(IdError::Template(_))), "{items:?}");
    }
}
