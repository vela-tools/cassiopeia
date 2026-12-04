//! The URI table of mapping format v5 run end to end for the `id` of an entity template: which
//! identifiers name no entity, and the diagnostic each costs.

use crate::{
    end_to_end::{
        harness::{RunOutcome, entity_ids},
        mapping_v5::run,
    },
    test_reporter::RecordedDiagnostic,
};
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode},
    context_field::ContextField,
    entity_template_name::EntityTemplateName,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A mapping format v5 document with one entity template, `sensor`, of type `T` whose `id` is the
/// template the literal `$id` writes.
macro_rules! sensor_mapping {
    ($id:literal) => {
        concat!(r#"{ version: "v5", entities: { sensor: { id: ""#, $id, r#"", type: "T", n: { value: 1 } } } }"#)
    };
}

/// What `mapping` writes, on every store, for the record `kept`, whose identifier names an entity,
/// and the record `refused`, whose identifier does not.
fn run_refused(mapping: &'static str, kept: &Value, refused: &Value) -> Vec<RunOutcome> {
    run(mapping, &json!([kept, refused]), &["T"], "")
}

/// Asserts that `refused` names the `id` template of the entity template `sensor` in its headline
/// and its defining context, and that its first cause holds `cause`.
fn assert_names_the_id_template(refused: &RecordedDiagnostic, cause: &str) {
    assert!(
        refused.headline.starts_with("The `sensor.id` template in the mapping document at ") && refused.headline.ends_with(" names no URI"),
        "{}",
        refused.headline
    );
    assert_eq!(refused.defining, [ContextField::EntityTemplate(EntityTemplateName::new("sensor"))]);
    assert!(refused.causes.first().is_some_and(|first| first.contains(cause)), "{refused:?}");
}

/// The one diagnostic `outcome` reported for the refused record, checked to be the only one, to be
/// a warning counted once and to carry `code`, and to have left the entity `kept_id` the only one
/// written.
fn the_only_warning_of_a_refused_id<'outcome>(outcome: &'outcome RunOutcome, kept_id: &str, code: ExpanderCode) -> &'outcome RecordedDiagnostic {
    assert_eq!(entity_ids(outcome), [kept_id], "{:?}", outcome.diagnostics);
    let code = DiagnosticCode::Expander(code);
    assert_eq!(outcome.codes(), [code], "{:?}", outcome.diagnostics);
    assert_eq!(outcome.warnings, 1, "{:?}", outcome.diagnostics);
    let reported = &outcome.diagnostics[0];
    assert_eq!(reported.occurrences, 1, "{reported:?}");
    reported
}

#[test]
fn an_id_inserting_a_boolean_or_an_array_names_no_entity_and_the_warning_names_the_template_and_what_it_inserted() {
    const MAPPING: &str = sensor_mapping!("urn:ngsi-ld:T:{{ x }}");

    for (inserted, shape) in [(json!(true), "a boolean"), (json!([1]), "an array")] {
        for outcome in run_refused(MAPPING, &json!({ "x": "ok" }), &json!({ "x": inserted })) {
            let refused = the_only_warning_of_a_refused_id(&outcome, "urn:ngsi-ld:T:ok", ExpanderCode::UriValueNotText);

            assert_names_the_id_template(refused, &format!("inserts {shape}, which is no text"));
        }
    }
}

#[test]
fn an_id_with_an_expression_rendering_nothing_names_no_entity_and_only_the_absent_id_is_reported() {
    for (mapping, kept, refused, kept_id) in [
        (
            sensor_mapping!("urn:ngsi-ld:T:{{ a }}-{{ b }}"),
            json!({ "a": "1", "b": "2" }),
            json!({ "a": "1" }),
            "urn:ngsi-ld:T:1-2",
        ),
        (
            sensor_mapping!("urn:ngsi-ld:T:{{ x | trim }}"),
            json!({ "x": "ok" }),
            json!({ "x": "   " }),
            "urn:ngsi-ld:T:ok",
        ),
    ] {
        for outcome in run_refused(mapping, &kept, &refused) {
            let absent = the_only_warning_of_a_refused_id(&outcome, kept_id, ExpanderCode::IdAbsent);

            assert_eq!(
                absent.headline,
                "The `id` of the entity template 'sensor' resolved to nothing, so it names no 'T' entity"
            );
        }
    }
}

#[test]
fn an_id_that_is_no_absolute_uri_names_no_entity_and_the_warning_names_the_template_and_quotes_it() {
    for (mapping, kept, refused, kept_id, text) in [
        (
            sensor_mapping!("{{ uri }}"),
            json!({ "uri": "urn:ngsi-ld:T:ok" }),
            json!({ "uri": "B 12" }),
            "urn:ngsi-ld:T:ok",
            "B 12",
        ),
        (
            sensor_mapping!("https://data.example.org/{{ p | safe }}"),
            json!({ "p": "ok" }),
            json!({ "p": "a b" }),
            "https://data.example.org/ok",
            "https://data.example.org/a b",
        ),
    ] {
        for outcome in run_refused(mapping, &kept, &refused) {
            let malformed = the_only_warning_of_a_refused_id(&outcome, kept_id, ExpanderCode::IdNotAUri);

            assert_names_the_id_template(malformed, &format!("`{text}` is not an absolute URI"));
        }
    }
}
