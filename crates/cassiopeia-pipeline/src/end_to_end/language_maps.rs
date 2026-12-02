//! The `language_map` filter run end to end in mapping format v5: the `languageMap` it builds from
//! text, from a list of localized texts and from a language map, what the reader of a `languageMap`
//! keeps of it, and what a value it cannot take costs.

use crate::{
    end_to_end::{
        harness::RunOutcome,
        mapping_v5::{entity, run},
        mapping_v5_values::assert_silent,
    },
    test_reporter::RecordedDiagnostic,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A place of type `Place` per record, named by its `n`, whose `plain`, `english`, `slovene` and
/// `named` build their `languageMap` from its `name`: without a language, in English, in Slovene,
/// and in the language its `lang` names.
const PLACES: &str = r#"{
    version: "v5",
    entities: {
        place: {
            id: "urn:ngsi-ld:Place:{{ n }}",
            type: "Place",
            plain: { type: "LanguageProperty", languageMap: "{{ name | language_map }}" },
            english: { type: "LanguageProperty", languageMap: "{{ name | language_map(language='en') }}" },
            slovene: { type: "LanguageProperty", languageMap: "{{ name | language_map(language='sl') }}" },
            named: { type: "LanguageProperty", languageMap: "{{ name | language_map(language=lang) }}" },
        },
    },
}"#;

/// The attributes of [`PLACES`], in the order it declares them.
const PLACE_ATTRIBUTES: [&str; 4] = ["plain", "english", "slovene", "named"];

/// The `LanguageProperty` holding `map`, in the normalized representation.
fn language_property(map: &Value) -> Value {
    json!({ "type": "LanguageProperty", "languageMap": map })
}

/// The place of [`PLACES`] whose `n` is `n`.
fn place(outcome: &RunOutcome, n: usize) -> &Value {
    entity(outcome, &format!("urn:ngsi-ld:Place:{n}"))
}

/// What [`PLACES`] writes, on every store, for one record per `(name, lang)`, numbered from 0, a
/// `lang` of `None` left out of its record.
fn run_places(names: &[(Value, Option<&str>)]) -> Vec<RunOutcome> {
    let records = names
        .iter()
        .enumerate()
        .map(|(n, (name, lang))| {
            let mut record = json!({ "n": n, "name": name });
            if let Some(lang) = lang {
                record["lang"] = json!(lang);
            }
            record
        })
        .collect();
    run(PLACES, &Value::Array(records), &["Place"], "")
}

#[test]
fn text_is_written_under_the_language_the_template_or_the_record_names_and_else_under_none() {
    let names = [(json!("Center"), None), (json!("Središče"), Some("sl"))];

    for outcome in run_places(&names) {
        let center = place(&outcome, 0);
        assert_eq!(center["plain"], language_property(&json!({"@none": "Center"})));
        assert_eq!(center["english"], language_property(&json!({"en": "Center"})));
        assert_eq!(center["named"], language_property(&json!({"@none": "Center"})));
        assert_eq!(place(&outcome, 1)["named"], language_property(&json!({"sl": "Središče"})));
        assert_silent(&outcome);
    }
}

#[test]
fn a_list_of_localized_texts_and_a_language_map_are_written_whatever_language_the_template_names() {
    let names = [
        (
            json!([{"text": "Center", "language": "en"}, {"text": "Središče", "language": "sl"}]),
            Some("de"),
        ),
        (json!([{"text": "A", "language": "en"}, {"text": "B", "language": "en"}]), None),
        (
            json!([{"text": "A", "language": "en"}, {"text": "X", "language": "sl"}, {"text": "B", "language": "en"}]),
            None,
        ),
        (json!([{"text": "A"}]), None),
        (json!([{"text": "A"}, {"text": "B", "language": "en"}]), None),
        (json!({"en": "Center"}), Some("sl")),
    ];
    let maps = [
        json!({"en": "Center", "sl": "Središče"}),
        json!({"en": ["A", "B"]}),
        json!({"en": ["A", "B"], "sl": "X"}),
        json!({"@none": "A"}),
        json!({"@none": "A", "en": "B"}),
        json!({"en": "Center"}),
    ];

    for outcome in run_places(&names) {
        for (n, map) in maps.iter().enumerate() {
            for attribute in PLACE_ATTRIBUTES {
                assert_eq!(place(&outcome, n)[attribute], language_property(map), "{attribute} of {n}");
            }
        }
        assert_silent(&outcome);
    }
}

#[test]
fn a_missing_null_blank_or_empty_name_leaves_the_attributes_out_without_a_warning() {
    let names = [(json!(null), Some("sl")), (json!(""), None), (json!("  "), None), (json!([]), None)];

    for outcome in run(PLACES, &json!([{ "n": 4 }]), &["Place"], "") {
        for attribute in PLACE_ATTRIBUTES {
            assert_eq!(place(&outcome, 4).get(attribute), None, "{attribute}");
        }
        assert_silent(&outcome);
    }
    for outcome in run_places(&names) {
        for n in 0..names.len() {
            for attribute in PLACE_ATTRIBUTES {
                assert_eq!(place(&outcome, n).get(attribute), None, "{attribute} of {n}");
            }
        }
        assert_silent(&outcome);
    }
}

/// A probe of type `Probe` whose `label` builds its `languageMap` from its `name`.
const LABEL: &str = r#"{
    version: "v5",
    entities: {
        probe: {
            id: "urn:ngsi-ld:Probe:{{ n }}",
            type: "Probe",
            label: { type: "LanguageProperty", languageMap: "{{ name | language_map }}" },
        },
    },
}"#;

/// The one diagnostic `outcome` reported, checked to carry `code` and to have cost the probe `n` its
/// `label`.
fn the_warning_of_a_dropped_label(outcome: &RunOutcome, n: usize, code: ExtractorCode) -> &RecordedDiagnostic {
    let probe = entity(outcome, &format!("urn:ngsi-ld:Probe:{n}"));
    assert_eq!(probe.get("label"), None, "{probe}");
    assert_eq!(outcome.codes(), [DiagnosticCode::Extractor(code)], "{:?}", outcome.diagnostics);
    &outcome.diagnostics[0]
}

#[test]
fn a_number_or_a_boolean_fails_the_template_naming_its_shape() {
    for (name, shape) in [(json!(7), "a number"), (json!(true), "a boolean")] {
        for outcome in run(LABEL, &json!([{ "n": 1, "name": name }]), &["Probe"], "") {
            let failed = the_warning_of_a_dropped_label(&outcome, 1, ExtractorCode::TemplateUnresolvable);

            assert_eq!(
                failed.causes,
                [
                    "`{{ name | language_map }}` could not take the value it was given".to_owned(),
                    format!("{shape} is no text, list of localized texts or language map"),
                ]
            );
        }
    }
}

#[test]
fn a_map_whose_only_key_is_no_language_tag_or_whose_only_text_is_no_text_is_left_out_as_misshapen() {
    for name in [json!([{"text": "A", "language": "not a tag"}]), json!([{"text": 5, "language": "en"}])] {
        for outcome in run(LABEL, &json!([{ "n": 1, "name": name }]), &["Probe"], "") {
            the_warning_of_a_dropped_label(&outcome, 1, ExtractorCode::LanguageMapMisshapen);
        }
    }
}

#[test]
fn an_entry_whose_key_is_no_language_tag_is_left_out_of_the_map() {
    let records = json!([{ "n": 1, "name": [{"text": "A", "language": "en"}, {"text": "B", "language": "not a tag"}] }]);

    for outcome in run(LABEL, &records, &["Probe"], "") {
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Probe:1")["label"], language_property(&json!({"en": "A"})));
    }
}

/// A bike station whose `name` reads a GBFS v3 list of localized strings and whose `shortName`
/// reads GBFS v2 text in the language the system names.
const STATION: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:BikeStation:{{ station_id }}",
            type: "BikeStation",
            name: { type: "LanguageProperty", languageMap: "{{ name | language_map }}" },
            shortName: { type: "LanguageProperty", languageMap: "{{ short_name | language_map(language=system.language) }}" },
        },
    },
}"#;

#[test]
fn a_station_writes_its_localized_and_its_plain_text_names_as_language_maps() {
    let records = json!([{
        "station_id": "S1",
        "name": [{"text": "Center", "language": "en"}, {"text": "Središče", "language": "sl"}],
        "short_name": "Center",
        "system": {"language": "sl"},
    }]);

    for outcome in run(STATION, &records, &["BikeStation"], "") {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:BikeStation:S1"),
            &json!({
                "id": "urn:ngsi-ld:BikeStation:S1",
                "type": "BikeStation",
                "name": { "type": "LanguageProperty", "languageMap": { "en": "Center", "sl": "Središče" } },
                "shortName": { "type": "LanguageProperty", "languageMap": { "sl": "Center" } },
            })
        );
        assert_silent(&outcome);
    }
}
