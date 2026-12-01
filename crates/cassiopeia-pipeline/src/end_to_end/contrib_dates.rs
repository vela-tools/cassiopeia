//! The `date` filter and the `before` and `after` tests run end to end in a mapping format v5
//! document: a structured value whose members `date` writes from an epoch and from text with an
//! offset, and the attributes a value `date` or `before` cannot read is dropped from, under
//! `extractor-template-unresolvable`.

use crate::end_to_end::{
    harness::{RunOutcome, entity_ids},
    mapping_v5::{entity, run},
    mapping_v5_values::assert_silent,
};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::json;

/// A shift whose `window` is an object with a `start` and an `end`, each written as a UTC instant by
/// `date`.
const SHIFT: &str = r#"{
    version: "v5",
    entities: {
        shift: {
            id: "urn:ngsi-ld:Shift:{{ id }}",
            type: "Shift",
            window: {
                value: {
                    start: "{{ s | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='UTC') }}",
                    end: "{{ e | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='UTC') }}",
                },
            },
        },
    },
}"#;

#[test]
fn date_writes_the_members_of_a_structured_value_from_an_epoch_and_from_text_with_an_offset() {
    let records = json!([{ "id": "1", "s": 1_795_687_200, "e": "2026-11-26T12:00:00+01:00" }]);

    for outcome in run(SHIFT, &records, &["Shift"], "") {
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Shift:1"),
            &json!({
                "id": "urn:ngsi-ld:Shift:1",
                "type": "Shift",
                "window": { "type": "Property", "value": { "start": "2026-11-26T10:00:00Z", "end": "2026-11-26T11:00:00Z" } },
            })
        );
        assert_silent(&outcome);
    }
}

/// A probe whose every attribute but `plain` fails for any `t`, and `plain` for any `t` but an epoch
/// in seconds; `guarded` fails only for an `a` that reads as no time.
const PROBE: &str = r#"{
    version: "v5",
    entities: {
        probe: {
            id: "urn:ngsi-ld:Probe:{{ id }}",
            type: "Probe",
            plain: { value: "{{ t | date }}" },
            zone: { value: "{{ t | date(timezone='Narnia') }}" },
            pattern: { value: "{{ t | date(format='%1') }}" },
            bareLocale: { value: "{{ t | date(locale='fr') }}" },
            strftimeLocale: { value: "{{ t | date(format='%Y', locale='fr') }}" },
            guarded: { value: "{% if a and a is before(other=b) %}yes{% else %}no{% endif %}" },
        },
    },
}"#;

/// How many entities `outcome` reports the attribute `attribute` dropped from, all of its warnings
/// counted under `extractor-template-unresolvable`.
fn dropped_from(outcome: &RunOutcome, attribute: &str) -> u64 {
    let marker = format!("{attribute}` was dropped");
    outcome
        .coded(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable))
        .into_iter()
        .filter(|diagnostic| diagnostic.headline.contains(&marker))
        .map(|diagnostic| diagnostic.occurrences)
        .sum()
}

#[test]
fn a_value_date_or_before_cannot_read_drops_the_attribute_under_template_unresolvable() {
    let records = json!([
        { "id": "1", "t": "1795687200", "a": "1795687200", "b": "2026-11-26T10:30:00Z" },
        { "id": "2", "t": 1_795_687_200_000_i64 },
        { "id": "3", "t": 1_795_687_200.5 },
        { "id": "4", "t": "yesterday" },
        { "id": "5", "t": "26.11.2026" },
        { "id": "6", "t": null },
        { "id": "7" },
        { "id": "8", "t": 1_795_687_200 },
    ]);

    for outcome in run(PROBE, &records, &["Probe"], "") {
        assert_eq!(entity_ids(&outcome).len(), 8, "{:?}", outcome.entities);
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Probe:8")["plain"],
            json!({ "type": "Property", "value": "2026-11-26" })
        );
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Probe:7")["guarded"], json!({ "type": "Property", "value": "no" }));
        assert!(
            outcome
                .diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code == DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable)),
            "{:?}",
            outcome.diagnostics
        );
        for (attribute, entities) in [
            ("plain", 7),
            ("zone", 8),
            ("pattern", 8),
            ("bareLocale", 8),
            ("strftimeLocale", 8),
            ("guarded", 1),
        ] {
            assert_eq!(dropped_from(&outcome, attribute), entities, "{attribute}: {:?}", outcome.diagnostics);
        }
    }
}
