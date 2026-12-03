use crate::template::{
    filter::{unfit_value::UnfitValue, written_language::WrittenLanguage},
    registrar::Registrar,
};
use cassiopeia_ngsi_ld::value::reported_text::is_blank;
use cassiopeia_uri_template::non_text_shape::NonTextShape;
use indexmap::IndexMap;
use serde_json::{Map, Value as JsonValue};
use tera::{Error, Kwargs, State, TeraResult, Value};

/// The name the filter is registered and written under.
pub const LANGUAGE_MAP: &str = "language_map";

/// The one argument the filter takes: the language of a text.
pub const LANGUAGE: &str = "language";

/// The member of a localized text that holds its text, as GBFS v3 writes a Localized String.
const TEXT: &str = "text";

/// The `languageMap` (ETSI GS CIM 009 v1.9.1 clause 4.5.18, Table 5.2.32-1) `value` gives, the rule
/// of the `language_map` filter: an object of language to text, null when it gives none.
///
/// - Text that is not blank is the text of `language`, or of `@none` without one.
/// - A list is read item by item. An object item's `text` goes under its `language`, or under
///   `@none` when that names none (see [`WrittenLanguage::of`]); any other item is its own text in
///   no language. An item whose text is missing, null or blank gives nothing. A language named by
///   more than one item holds the list of their texts in the order of the list, and the map keeps
///   the order in which each language first appears.
/// - An object is a `languageMap` already and is given unchanged.
/// - Null, blank text, and a list no item of which gives a text, give null.
///
/// `language` applies to a text alone. Neither keys nor texts are checked: the reader of a
/// `languageMap` decides which entries it keeps, as it does for the object form.
///
/// # Errors
/// Returns [`UnfitValue::NotLocalizable`] for a number or a boolean.
pub fn language_map(value: JsonValue, language: Option<WrittenLanguage<'_>>) -> Result<JsonValue, UnfitValue> {
    match value {
        JsonValue::Null => Ok(JsonValue::Null),
        JsonValue::String(text) if is_blank(&text) => Ok(JsonValue::Null),
        text @ JsonValue::String(_) => Ok(JsonValue::Object(Map::from_iter([(key(language).into_key(), text)]))),
        JsonValue::Array(items) => Ok(localized(items)),
        map @ JsonValue::Object(_) => Ok(map),
        JsonValue::Number(_) => Err(UnfitValue::NotLocalizable(NonTextShape::Number)),
        JsonValue::Bool(_) => Err(UnfitValue::NotLocalizable(NonTextShape::Boolean)),
    }
}

/// The language of the entry a text of `language` goes under: the language as written, or `@none`
/// for a text in no language (clause 4.5.18.2).
fn key(language: Option<WrittenLanguage<'_>>) -> WrittenLanguage<'_> {
    language.unwrap_or_else(WrittenLanguage::none)
}

/// The map a list of localized texts gives, null when no item gives a text.
fn localized(items: Vec<JsonValue>) -> JsonValue {
    let mut texts: IndexMap<WrittenLanguage<'static>, Vec<JsonValue>> = IndexMap::new();
    for item in items {
        let (language, text) = match item {
            // The language is owned so the text can be taken out of the item it is read from.
            JsonValue::Object(mut entry) => (key(entry.get(LANGUAGE).and_then(WrittenLanguage::of)).into_owned(), entry.remove(TEXT)),
            other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_)) => {
                (WrittenLanguage::none(), Some(other))
            }
        };
        if let Some(text) = text.filter(gives_text) {
            texts.entry(language).or_default().push(text);
        }
    }
    if texts.is_empty() {
        return JsonValue::Null;
    }
    JsonValue::Object(
        texts
            .into_iter()
            .map(|(language, mut texts)| {
                let entry = if texts.len() == 1 { texts.remove(0) } else { JsonValue::Array(texts) };
                (language.into_key(), entry)
            })
            .collect(),
    )
}

/// Whether an item's text gives a text: anything but null and blank text, which the record does not
/// carry.
fn gives_text(text: &JsonValue) -> bool {
    match text {
        JsonValue::Null => false,
        JsonValue::String(text) => !is_blank(text),
        JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_) => true,
    }
}

/// Registers the `language_map` filter on a Tera engine.
pub fn register(registrar: &mut Registrar) {
    registrar.filter(LANGUAGE_MAP, |value: &Value, kwargs: Kwargs, _state: &State| {
        language_map_in_engine(value, &kwargs)
    });
}

/// Applies the filter to a value inside a template Tera renders.
///
/// A field the record does not have fails the render, as Tera's own filters fail over one, naming
/// Tera's `undefined`, so the hint names the field. A `language` that names nothing, a field the
/// record does not have included, is no language, as in a plain reference.
///
/// # Errors
/// Returns Tera's error for an argument other than `language`, for a field the record does not
/// have, and for a value the filter cannot take.
fn language_map_in_engine(value: &Value, kwargs: &Kwargs) -> TeraResult<Value> {
    if let Some((unknown, _)) = kwargs.iter().find(|(name, _)| name.as_str() != Some(LANGUAGE)) {
        return Err(Error::message(format!("`{LANGUAGE_MAP}` takes no argument `{unknown}`")));
    }
    if value.is_undefined() {
        return Err(Error::message(format!(
            "`{LANGUAGE_MAP}` was given `{}`: the field it reads is missing",
            value.name()
        )));
    }
    let language = kwargs.get::<Value>(LANGUAGE)?.map(|language| json(&language)).transpose()?;
    let mapped = language_map(json(value)?, language.as_ref().and_then(WrittenLanguage::of))
        .map_err(|unfit| Error::message(format!("`{LANGUAGE_MAP}` could not take the value it was given: {unfit}")))?;

    Value::try_from_serializable(&mapped)
}

/// `value` as JSON.
///
/// # Errors
/// Returns Tera's error for a value JSON cannot hold.
fn json(value: &Value) -> TeraResult<JsonValue> {
    serde_json::to_value(value).map_err(|error| Error::message(format!("`{LANGUAGE_MAP}` cannot read the {} value: {error}", value.name())))
}

#[cfg(test)]
mod tests {
    use crate::{
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            failure_kind::FailureKind,
            filter::{
                language_map::{language_map, register},
                unfit_value::UnfitValue,
                written_language::WrittenLanguage,
            },
            input_reading::InputReading,
            registrar::Registrar,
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
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{error::Error, path::Path, sync::Arc};
    use tera::{Context, Value};

    /// The map `value` gives in `language`.
    fn mapped(value: JsonValue, language: Option<&str>) -> JsonValue {
        language_map(value, language.and_then(WrittenLanguage::named)).unwrap()
    }

    /// The text of a list of localized texts, one `{ text, language }` object per pair.
    fn localized(texts: &[(&str, &str)]) -> JsonValue {
        texts.iter().map(|(text, language)| json!({ "text": text, "language": language })).collect()
    }

    #[test]
    fn text_is_the_text_of_its_language_or_of_none() {
        assert_eq!(mapped(json!("Center"), Some("en")), json!({"en": "Center"}));
        assert_eq!(mapped(json!("Center"), None), json!({"@none": "Center"}));
        assert_eq!(mapped(json!("Center"), Some("  ")), json!({"@none": "Center"}));
    }

    #[test]
    fn a_list_of_localized_texts_is_the_map_of_each_language_to_its_text() {
        assert_eq!(
            mapped(localized(&[("Center", "en"), ("Središče", "sl")]), None),
            json!({"en": "Center", "sl": "Središče"})
        );
    }

    #[test]
    fn a_language_named_twice_holds_its_texts_in_the_order_of_the_list() {
        assert_eq!(mapped(localized(&[("A", "en"), ("B", "en")]), None), json!({"en": ["A", "B"]}));
        assert_eq!(
            mapped(localized(&[("A", "en"), ("X", "sl"), ("B", "en"), ("C", "en")]), None),
            json!({"en": ["A", "B", "C"], "sl": "X"})
        );
    }

    #[test]
    fn the_map_keeps_the_order_in_which_each_language_first_appears() {
        let keys = |value: JsonValue| value.as_object().unwrap().keys().cloned().collect::<Vec<_>>();

        assert_eq!(
            keys(mapped(localized(&[("Z", "sl"), ("A", "en"), ("Y", "sl"), ("D", "de")]), None)),
            ["sl", "en", "de"]
        );
    }

    #[test]
    fn an_item_that_names_no_language_goes_under_none() {
        assert_eq!(mapped(json!([{"text": "A"}]), None), json!({"@none": "A"}));
        assert_eq!(
            mapped(json!([{"text": "A"}, {"text": "B", "language": "en"}]), None),
            json!({"@none": "A", "en": "B"})
        );
        assert_eq!(
            mapped(json!([{"text": "A", "language": null}, {"text": "B", "language": " "}]), None),
            json!({"@none": ["A", "B"]})
        );
    }

    #[test]
    fn an_item_whose_language_is_written_as_none_joins_the_texts_in_no_language() {
        assert_eq!(
            mapped(json!([{"text": "A"}, {"text": "B", "language": "@none"}, "C"]), None),
            json!({"@none": ["A", "B", "C"]})
        );
    }

    #[test]
    fn an_item_that_is_no_object_is_its_own_text_in_no_language() {
        assert_eq!(mapped(json!(["Center", "Zentrum"]), None), json!({"@none": ["Center", "Zentrum"]}));
        assert_eq!(mapped(json!([5]), None), json!({"@none": 5}));
    }

    #[test]
    fn an_item_whose_text_is_missing_null_or_blank_gives_nothing() {
        assert_eq!(
            mapped(
                json!([{"language": "en"}, {"text": null, "language": "sl"}, {"text": " "}, null, "", {"text": "B", "language": "de"}]),
                None
            ),
            json!({"de": "B"})
        );
        assert_eq!(mapped(json!([{"language": "en"}]), None), JsonValue::Null);
    }

    #[test]
    fn neither_a_key_nor_a_text_is_checked() {
        assert_eq!(mapped(localized(&[("A", "not a tag")]), None), json!({"not a tag": "A"}));
        assert_eq!(mapped(json!([{"text": 5, "language": "en"}]), None), json!({"en": 5}));
        assert_eq!(mapped(json!([{"text": "A", "language": 7}]), None), json!({"7": "A"}));
    }

    #[test]
    fn an_object_is_given_unchanged() {
        assert_eq!(mapped(json!({"en": "Center"}), None), json!({"en": "Center"}));
        assert_eq!(mapped(json!({"en": "Center"}), Some("sl")), json!({"en": "Center"}));
    }

    #[test]
    fn language_applies_to_a_text_alone() {
        assert_eq!(mapped(json!([{"text": "A"}]), Some("en")), json!({"@none": "A"}));
        assert_eq!(mapped(localized(&[("A", "sl")]), Some("en")), json!({"sl": "A"}));
    }

    #[test]
    fn null_blank_text_and_an_empty_list_give_nothing() {
        for value in [json!(null), json!(""), json!("  "), json!([])] {
            assert_eq!(mapped(value.clone(), Some("en")), JsonValue::Null, "{value}");
        }
    }

    #[test]
    fn a_number_and_a_boolean_are_refused_naming_their_shape() {
        assert_eq!(language_map(json!(7), None), Err(UnfitValue::NotLocalizable(NonTextShape::Number)));
        assert_eq!(language_map(json!(true), None), Err(UnfitValue::NotLocalizable(NonTextShape::Boolean)));
    }

    /// Renders `template` with `name` and `lang` bound as given.
    fn rendered(template: &str, name: Option<Value>, lang: Option<Value>) -> Result<String, tera::Error> {
        let mut registrar = Registrar::with_engine_builtins();
        register(&mut registrar);
        let (mut tera, _) = registrar.finish();
        tera.add_raw_template("t", template).unwrap();
        let mut context = Context::new();
        if let Some(name) = name {
            context.insert_value("name", name);
        }
        if let Some(lang) = lang {
            context.insert_value("lang", lang);
        }

        tera.render("t", &context)
    }

    #[test]
    fn inside_tera_the_filter_builds_the_map_with_a_language_read_from_the_record() {
        assert_eq!(
            rendered(
                "{% set map = name | language_map(language=lang) %}{{ map.sl }}",
                Some(Value::from("Središče")),
                Some(Value::from("sl"))
            )
            .unwrap(),
            "Središče"
        );
        assert_eq!(
            rendered(
                "{% set map = name | language_map(language='en') %}{{ map.en }}",
                Some(Value::from("Center")),
                None
            )
            .unwrap(),
            "Center"
        );
    }

    #[test]
    fn inside_tera_a_language_the_record_does_not_have_names_none() {
        assert_eq!(
            rendered(
                "{% set map = name | language_map(language=lang) %}{{ map['@none'] }}",
                Some(Value::from("Center")),
                None
            )
            .unwrap(),
            "Center"
        );
    }

    #[test]
    fn inside_tera_a_missing_field_fails_naming_it_undefined() {
        let error = format!("{:?}", rendered("{{ name | language_map | length }}", None, None).unwrap_err());

        assert!(error.contains("`language_map` was given `undefined`"), "{error}");
    }

    #[test]
    fn inside_tera_an_argument_other_than_language_fails() {
        let error = format!(
            "{:?}",
            rendered("{{ name | language_map(lang='en') | length }}", Some(Value::from("A")), None).unwrap_err()
        );

        assert!(error.contains("`language_map` takes no argument `lang`"), "{error}");
    }

    #[test]
    fn inside_tera_a_number_fails_naming_its_shape() {
        let error = format!("{:?}", rendered("{{ name | language_map | length }}", Some(Value::from(7)), None).unwrap_err());

        assert!(
            error.contains("`language_map` could not take the value it was given: a number is no text, list of localized texts or language map"),
            "{error}"
        );
    }

    /// What `source`, the `languageMap` of a mapping format v5 `LanguageProperty`, resolves to over
    /// `record`.
    fn resolved(source: &str, record: &JsonValue) -> Result<JsonValue, TemplateError> {
        let mut runner = TemplateRunner::new();
        let location = TemplateLocation::new(
            Arc::from(Path::new("station.json5")),
            TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("name").unwrap())),
        );
        let compiled = runner.compile(&TemplateSource::new(source), &location, TemplateNamespaces::Entities).unwrap();
        let variables = InputReading::none();

        runner
            .resolver()
            .resolve(&compiled, TemplateInput::new(record, &variables), &mut OmittedNulls::default())
    }

    #[test]
    fn a_plain_reference_builds_the_map_with_a_literal_or_a_field_language() {
        assert_eq!(
            resolved("{{ name | language_map(language='en') }}", &json!({"name": "Center"})).unwrap(),
            json!({"en": "Center"})
        );
        assert_eq!(
            resolved("{{ name | language_map(language=lang) }}", &json!({"name": "Središče", "lang": "sl"})).unwrap(),
            json!({"sl": "Središče"})
        );
        assert_eq!(
            resolved("{{ name | language_map(language=lang) }}", &json!({"name": "Center"})).unwrap(),
            json!({"@none": "Center"})
        );
    }

    #[test]
    fn a_plain_reference_over_a_missing_null_blank_or_empty_field_gives_nothing() {
        for source in ["{{ name | language_map }}", "{{ name | language_map(language='en') }}"] {
            for record in [
                json!({}),
                json!({"name": null}),
                json!({"name": ""}),
                json!({"name": "  "}),
                json!({"name": []}),
            ] {
                assert_eq!(resolved(source, &record).unwrap(), JsonValue::Null, "{source} over {record}");
            }
        }
    }

    #[test]
    fn inside_a_larger_expression_a_missing_field_fails_and_the_hint_names_it() {
        let error = resolved("{{ name | language_map | length }}", &json!({})).unwrap_err();

        assert!(
            matches!(error.failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "name"),
            "{error:?}"
        );
    }

    #[test]
    fn a_plain_reference_over_a_number_or_a_boolean_fails_as_the_template_naming_its_shape() {
        for (value, shape) in [(json!(7), "a number"), (json!(true), "a boolean")] {
            let error = resolved("{{ name | language_map }}", &json!({ "name": value })).unwrap_err();

            assert!(matches!(error.failure.as_ref(), ResolutionFailure::Unfit { .. }), "{error:?}");
            assert_eq!(FailureKind::from(&error), FailureKind::Unresolved);
            let hint = error.source().expect("the hint is chained");
            assert_eq!(hint.to_string(), "`{{ name | language_map }}` could not take the value it was given");
            assert_eq!(
                hint.source().expect("the shape is chained").to_string(),
                format!("{shape} is no text, list of localized texts or language map")
            );
        }
    }
}
