//! The `uri_segment` filter run end to end in mapping format v5: the text it gives a `Property`, what
//! a value it cannot encode costs, and the links it builds to the identifiers a URI template writes.

use crate::{
    end_to_end::{
        harness::RunOutcome,
        mapping_v5::{entity, run},
    },
    test_reporter::RecordedDiagnostic,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The representation every run here writes, which holds each attribute as its value or object.
const SIMPLIFIED: &str = r#", representation: "simplified""#;

/// A segment of type `T` per record, named by its `n`, whose `segment` is its `v` encoded.
const SEGMENT: &str = r#"{
    version: "v5",
    entities: {
        segment: {
            id: "urn:ngsi-ld:T:{{ n }}",
            type: "T",
            segment: { value: "{{ v | uri_segment }}" },
        },
    },
}"#;

/// A link of type `T` per record, named by its `n`, whose `link` is a Station URI built from its `v`
/// in one expression.
const LINK: &str = r#"{
    version: "v5",
    entities: {
        link: {
            id: "urn:ngsi-ld:T:{{ n }}",
            type: "T",
            link: { value: "{{ 'urn:ngsi-ld:Station:' ~ (v | uri_segment) }}" },
        },
    },
}"#;

/// The entity of type `T` whose `n` is `n`.
fn numbered(outcome: &RunOutcome, n: usize) -> &Value {
    entity(outcome, &format!("urn:ngsi-ld:T:{n}"))
}

/// The one diagnostic `outcome` reported that dropped `attribute`.
fn dropping<'outcome>(outcome: &'outcome RunOutcome, attribute: &str) -> &'outcome RecordedDiagnostic {
    let marker = format!("{attribute}` was dropped");
    outcome
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.headline.contains(&marker))
        .unwrap_or_else(|| panic!("no diagnostic dropped `{attribute}`: {:?}", outcome.diagnostics))
}

#[test]
fn a_property_holds_each_value_encoded_as_text() {
    let table = [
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
        (json!("-._~!$&'()*+,;=:@"), "-._~!$&'()*+,;=:@"),
        (json!(" \"#%/<>?[\\]^`{|}"), "%20%22%23%25%2F%3C%3E%3F%5B%5C%5D%5E%60%7B%7C%7D"),
    ];
    let records = Value::Array(table.iter().enumerate().map(|(n, (value, _))| json!({ "n": n, "v": value })).collect());

    for outcome in run(SEGMENT, &records, &["T"], SIMPLIFIED) {
        for (n, (value, encoded)) in table.iter().enumerate() {
            assert_eq!(numbered(&outcome, n)["segment"], json!(encoded), "{value}");
        }
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn a_missing_null_or_empty_value_leaves_the_plain_reference_out_without_a_warning() {
    let records = json!([{ "n": 1 }, { "n": 2, "v": null }, { "n": 3, "v": "" }]);

    for outcome in run(SEGMENT, &records, &["T"], SIMPLIFIED) {
        for n in 1..=3 {
            assert_eq!(numbered(&outcome, n).get("segment"), None, "{n}");
        }
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

#[test]
fn inside_an_expression_a_missing_value_fails_to_render_and_the_hint_names_it() {
    for outcome in run(LINK, &json!([{ "n": 1 }, { "n": 2, "v": "A/17" }]), &["T"], SIMPLIFIED) {
        assert_eq!(numbered(&outcome, 1).get("link"), None);
        assert_eq!(numbered(&outcome, 2)["link"], json!("urn:ngsi-ld:Station:A%2F17"));
        assert_eq!(
            outcome.codes(),
            [DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable)],
            "{:?}",
            outcome.diagnostics
        );
        assert_eq!(
            dropping(&outcome, "link").causes[0],
            "`{{ 'urn:ngsi-ld:Station:' ~ (v | uri_segment) }}` reads `v`, which this record does not have: guard it with `{% if v %}…{% endif %}` or default it with `v | default(value=…)`"
        );
    }
}

/// A shape of type `T` whose `flag`, `list` and `map` encode the fields `b`, `a` and `o`.
const SHAPES: &str = r#"{
    version: "v5",
    entities: {
        shape: {
            id: "urn:ngsi-ld:T:shapes",
            type: "T",
            flag: { value: "{{ b | uri_segment }}" },
            list: { value: "{{ a | uri_segment }}" },
            map: { value: "{{ o | uri_segment }}" },
        },
    },
}"#;

#[test]
fn a_value_that_is_no_text_drops_the_attribute_as_a_template_failure_naming_its_shape() {
    let records = json!([{ "b": true, "a": ["a"], "o": { "a": 1 } }]);

    for outcome in run(SHAPES, &records, &["T"], SIMPLIFIED) {
        let shapes = entity(&outcome, "urn:ngsi-ld:T:shapes");
        for attribute in ["flag", "list", "map"] {
            assert_eq!(shapes.get(attribute), None, "{attribute}");
        }
        assert_eq!(
            outcome.codes(),
            [DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable); 3],
            "{:?}",
            outcome.diagnostics
        );
        for (attribute, field, shape) in [("flag", "b", "a boolean"), ("list", "a", "an array"), ("map", "o", "an object")] {
            assert_eq!(
                dropping(&outcome, attribute).causes,
                [
                    format!("`{{{{ {field} | uri_segment }}}}` could not encode the value it was given"),
                    format!("{shape} cannot be inserted into a URI"),
                ]
            );
        }
    }
}

/// An alert of type `Alert` per record, named by its `n`, whose `viaExpression` builds the Station
/// URI of its `id` in one expression and whose `viaTemplate` inserts its `id` into a URI template.
const ALERT_LINKS: &str = r#"{
    version: "v5",
    entities: {
        alert: {
            id: "urn:ngsi-ld:Alert:{{ n }}",
            type: "Alert",
            viaExpression: { type: "Relationship", object: "{{ 'urn:ngsi-ld:Station:' ~ (id | uri_segment) }}" },
            viaTemplate: { type: "Relationship", object: "urn:ngsi-ld:Station:{{ id }}" },
        },
    },
}"#;

#[test]
fn an_object_built_in_one_expression_equals_the_object_a_uri_template_writes() {
    let ids = [
        json!("A-17"),
        json!("A 17"),
        json!("A/17"),
        json!("München"),
        json!("\u{e9}"),
        json!("e\u{301}"),
        json!("50%"),
        json!("a:b"),
        json!("x?y#z"),
        json!(7),
        json!(2.5),
    ];
    let records = Value::Array(ids.iter().enumerate().map(|(n, id)| json!({ "n": n, "id": id })).collect());

    for outcome in run(ALERT_LINKS, &records, &["Alert"], SIMPLIFIED) {
        for (n, id) in ids.iter().enumerate() {
            let alert = entity(&outcome, &format!("urn:ngsi-ld:Alert:{n}"));
            assert!(alert["viaTemplate"].is_string(), "{id}: {alert}");
            assert_eq!(alert["viaExpression"], alert["viaTemplate"], "{id}");
        }
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}

/// An alert whose `concerns` names one Station per id its `station_ids` lists, and whose `bare`
/// object is its `id` encoded alone.
const ALERT_LISTS: &str = r#"{
    version: "v5",
    entities: {
        alert: {
            id: "urn:ngsi-ld:Alert:{{ n }}",
            type: "Alert",
            concerns: { type: "Relationship", object: ["{{ [ 'urn:ngsi-ld:Station:' ~ (s | uri_segment) for s in station_ids ] }}"] },
            bare: { type: "Relationship", object: "{{ id | uri_segment }}" },
        },
    },
}"#;

#[test]
fn a_list_comprehension_encoding_each_id_names_one_object_per_id() {
    let records = json!([{ "n": 1, "station_ids": ["A/17", "b c"], "id": "A/17" }]);

    for outcome in run(ALERT_LISTS, &records, &["Alert"], SIMPLIFIED) {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Alert:1")["concerns"],
            json!(["urn:ngsi-ld:Station:A%2F17", "urn:ngsi-ld:Station:b%20c"])
        );
    }
}

#[test]
fn an_encoded_id_alone_is_no_absolute_uri_so_the_object_is_left_out() {
    let records = json!([{ "n": 1, "station_ids": ["A/17"], "id": "A/17" }]);

    for outcome in run(ALERT_LISTS, &records, &["Alert"], SIMPLIFIED) {
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Alert:1").get("bare"), None);
        assert_eq!(
            outcome.codes(),
            [DiagnosticCode::Expander(ExpanderCode::ObjectNotAUri)],
            "{:?}",
            outcome.diagnostics
        );
    }
}

/// A station whose `id` inserts its `station_id` into a URI template, and an alert about it whose
/// link builds the same URI from the same field in one expression.
const STATION_ALERT: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:Station:{{ station_id }}",
            type: "Station",
            name: { value: "{{ name }}" },
        },
        alert: {
            id: "urn:ngsi-ld:Alert:{{ alert_id }}",
            type: "Alert",
            concerns: { type: "Relationship", object: "{{ 'urn:ngsi-ld:Station:' ~ (station_id | uri_segment) }}" },
        },
    },
}"#;

#[test]
fn a_link_built_in_one_expression_names_the_entity_a_uri_template_identifies() {
    let records = json!([{ "station_id": "A/17", "name": "Gate A/17", "alert_id": "a1" }]);

    for outcome in run(STATION_ALERT, &records, &["Station", "Alert"], SIMPLIFIED) {
        assert_eq!(outcome.entities.len(), 2, "{:?}", outcome.entities);
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Station:A%2F17"),
            &json!({ "id": "urn:ngsi-ld:Station:A%2F17", "type": "Station", "name": "Gate A/17" })
        );
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Alert:a1"),
            &json!({ "id": "urn:ngsi-ld:Alert:a1", "type": "Alert", "concerns": "urn:ngsi-ld:Station:A%2F17" })
        );
        assert_eq!(outcome.warnings, 0, "{:?}", outcome.diagnostics);
    }
}
