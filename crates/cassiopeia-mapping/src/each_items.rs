use crate::{
    document::{item_source::ItemSource, template_form::Compiled},
    template::{error::TemplateError, item_position::ItemPosition, resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::Value as JsonValue;

/// The items an `each` list gives for the record `input` reads, in order, each with its position
/// in the list: the one rule the `each` of an entity template, of an `objectList` element and of an
/// attribute declaration read their items by.
///
/// A template's array gives its elements, text that reads as a JSON array gives the elements it
/// encodes, and any other value one item; a null, as the value or as an element, an empty text and
/// an empty array give none, and a null element is skipped without moving the positions of the
/// others. A mapping format v4 list gives the identifier tokens of its source, each as text.
///
/// # Errors
/// Returns the [`TemplateError`] of a template the items are read from that fails to render.
pub fn each_items(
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
    use crate::{
        compilation_fixture::{location, source},
        document::item_source::ItemSource,
        each_items::each_items,
        template::{
            error::TemplateError,
            input_reading::InputReading,
            item_position::ItemPosition,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
        },
        template_site::TemplateSite,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use vec1::Vec1;

    /// The items the templates `sources`, compiled under `namespaces`, give for `record`: one
    /// template as a mapping format v5 `each` reads it, several as the tokens of a format v4 list.
    fn items_of(sources: &[&str], namespaces: TemplateNamespaces, record: &JsonValue) -> Result<Vec<(ItemPosition, JsonValue)>, TemplateError> {
        let mut runner = TemplateRunner::new();
        let mut compiled = sources
            .iter()
            .map(|text| runner.compile(&source(text), &location(TemplateSite::Each), namespaces).unwrap())
            .collect::<Vec<_>>();
        let items = match namespaces {
            TemplateNamespaces::Entities => ItemSource::Template(compiled.remove(0)),
            TemplateNamespaces::V4 => ItemSource::V4Tokens(Vec1::try_from_vec(compiled).unwrap()),
        };
        let reading = InputReading::none();

        each_items(&runner.resolver(), &items, TemplateInput::new(record, &reading))
    }

    /// The items one mapping format v5 `each` template `text` gives for `record`, without their
    /// positions.
    fn values_of(text: &str, record: &JsonValue) -> Vec<JsonValue> {
        items_of(&[text], TemplateNamespaces::Entities, record)
            .unwrap()
            .into_iter()
            .map(|(_, item)| item)
            .collect()
    }

    #[test]
    fn an_array_gives_its_items_in_order() {
        assert_eq!(
            values_of("{{ types }}", &json!({"types": [{"t": "bike"}, {"t": "ebike"}]})),
            [json!({"t": "bike"}), json!({"t": "ebike"})]
        );
    }

    #[test]
    fn text_that_reads_as_a_json_array_gives_the_items_it_encodes() {
        assert_eq!(
            values_of("{{ types }}", &json!({"types": r#"[{"t":"bike","n":2}]"#})),
            [json!({"t": "bike", "n": 2})]
        );
    }

    #[test]
    fn any_other_present_value_is_one_item_and_text_is_never_split() {
        assert_eq!(values_of("{{ types }}", &json!({"types": {"t": "bike"}})), [json!({"t": "bike"})]);
        assert_eq!(values_of("{{ types }}", &json!({"types": "bike ebike"})), [json!("bike ebike")]);
        assert_eq!(values_of("{{ types }}", &json!({"types": 0})), [json!(0)]);
    }

    #[test]
    fn a_missing_null_or_empty_value_and_an_empty_array_give_no_items() {
        for record in [json!({}), json!({"types": null}), json!({"types": ""}), json!({"types": []})] {
            assert_eq!(values_of("{{ types }}", &record), [] as [JsonValue; 0], "{record}");
        }
    }

    #[test]
    fn a_null_item_is_skipped_without_moving_the_positions_of_the_others() {
        let items = items_of(&["{{ types }}"], TemplateNamespaces::Entities, &json!({"types": [null, "bike"]})).unwrap();

        assert_eq!(items, [(ItemPosition::of_index(1), json!("bike"))]);
    }

    #[test]
    fn format_v4_tokens_split_delimited_text_and_join_several_sources_in_order() {
        let items = items_of(
            &["{{ west }}", "{{ east }}"],
            TemplateNamespaces::V4,
            &json!({"west": "Nepal, China  Tibet,,", "east": ["India"]}),
        )
        .unwrap();

        assert_eq!(
            items.into_iter().map(|(_, item)| item).collect::<Vec<_>>(),
            [json!("Nepal"), json!("China"), json!("Tibet"), json!("India")]
        );
    }

    #[test]
    fn a_template_that_fails_to_render_is_a_template_error() {
        let items = items_of(&["{{ missing | split(pat=' ') }}"], TemplateNamespaces::Entities, &json!({}));

        assert!(items.is_err(), "{items:?}");
    }
}
