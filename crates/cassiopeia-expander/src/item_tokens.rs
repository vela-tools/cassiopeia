use cassiopeia_mapping::{
    document::{item_source::ItemSource, template_form::Compiled},
    template::{error::TemplateError, item_position::ItemPosition, resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::Value as JsonValue;

/// The items an `each` list gives for the record `input` reads, in order, each with its position
/// in the list.
///
/// A template's array gives its elements, text that reads as a JSON array gives the elements it
/// encodes, and any other value one item; a null, as the value or as an element, an empty text and
/// an empty array give none, and a null element is skipped without moving the positions of the
/// others. A mapping format v4 list gives the identifier tokens of its source, each as text.
///
/// # Errors
/// Returns the [`TemplateError`] of a template the items are read from that fails to render.
pub(crate) fn item_tokens(
    resolver: &TemplateResolver,
    items: &ItemSource<Compiled>,
    input: TemplateInput<'_>,
) -> Result<Vec<(ItemPosition, JsonValue)>, TemplateError> {
    let items = match items {
        ItemSource::Template(template) => match resolver.resolve(template, input, &mut OmittedNulls::default())? {
            JsonValue::Array(items) => items,
            JsonValue::String(text) => encoded_items(text),
            JsonValue::Null => Vec::new(),
            item @ (JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_)) => vec![item],
        },
        ItemSource::V4Tokens(templates) => resolver
            .resolve_tokens(templates.as_slice(), input)?
            .into_iter()
            .map(JsonValue::String)
            .collect(),
    };
    Ok(items
        .into_iter()
        .enumerate()
        .filter(|(_, item)| !item.is_null())
        .map(|(index, item)| (ItemPosition::of_index(index), item))
        .collect())
}

/// The items `text` gives: the elements of the JSON array it encodes, none when it is empty, and
/// itself otherwise.
fn encoded_items(text: String) -> Vec<JsonValue> {
    if text.is_empty() {
        return Vec::new();
    }
    if text.trim_start().starts_with('[')
        && let Ok(JsonValue::Array(items)) = serde_json::from_str::<JsonValue>(&text)
    {
        return items;
    }
    vec![JsonValue::String(text)]
}

#[cfg(test)]
mod tests {
    use crate::{expander_fixture::compiled_with_resolver, item_tokens::item_tokens};
    use cassiopeia_mapping::template::{error::TemplateError, run_variables::RunVariables, template_input::TemplateInput};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// The items the `each` list of the synthetic entity of a `ListRelationship` reading `source`
    /// gives for one record.
    fn items_of(source: &str, data: &Value) -> Result<Vec<Value>, TemplateError> {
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

        item_tokens(&resolver, each.items(), TemplateInput::new(data, &RunVariables::none())).map(|items| items.into_iter().map(|(_, item)| item).collect())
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

        assert!(items.is_err(), "{items:?}");
    }
}
