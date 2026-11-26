use crate::end_to_end::{
    harness::{RunBinding, RunInput, RunOutcome, STORES, run_end_to_end},
    mapping_format_deprecation::V4_DEPRECATION,
};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A gate whose attributes read their values through reading filters: in a composite, in a
/// condition, item by item for a `ListProperty`, alone, and as text that leaves out nulls.
const GATE: &str = r#"{
    version: "v4",
    dataModel: "Gate",
    identity: { entityName: "{{ id }}" },
    attributes: {
        reading: { source: "{{ t | as_number }} °C" },
        state: { source: "{% if open | as_boolean %}open{% else %}closed{% endif %}" },
        stops: { type: "ListProperty", source: "{{ s | split(pat=',') | as_integer }}" },
        count: { source: "{{ c | as_integer }}", transformation: "integer" },
        tags: { source: "{{ tags | as_string }}" },
    },
}"#;

/// Runs the [`GATE`] mapping over `records`.
fn run_gates(store: StoreKind, records: Value) -> RunOutcome {
    run_end_to_end(
        store,
        &[RunInput {
            binding: RunBinding::Mapping(GATE),
            records,
        }],
        &["Gate"],
        "",
    )
}

/// The written entity whose `id` is `id`.
fn entity<'a>(outcome: &'a RunOutcome, id: &str) -> &'a Value {
    outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("{id} written: {:?}", outcome.entities))
}

#[test]
fn values_read_through_reading_filters_are_written_as_their_transformations_read_them() {
    for store in STORES {
        let outcome = run_gates(
            store,
            json!([{ "id": "G1", "t": "21,5", "open": "no", "s": "5,12", "c": "7.9", "tags": ["a", null] }]),
        );

        let gate = entity(&outcome, "urn:ngsi-ld:Gate:G1");
        assert_eq!(gate["reading"]["value"], "21.5 °C", "{store:?}");
        assert_eq!(gate["state"]["value"], "closed", "{store:?}");
        assert_eq!(gate["stops"], json!({ "type": "ListProperty", "valueList": [5, 12] }), "{store:?}");
        assert_eq!(gate["count"]["value"], 7, "{store:?}");
        assert_eq!(gate["tags"]["value"], r#"["a"]"#, "{store:?}");
        let dropped = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NullDropped));
        assert_eq!(dropped.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(outcome.warnings, 1 + V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_value_a_reading_filter_refuses_drops_its_attribute_under_the_readers_code_quoting_the_value() {
    for store in STORES {
        let outcome = run_gates(store, json!([{ "id": "G2", "t": "21,5", "open": "maybe", "s": "5,x", "c": "abc" }]));

        let gate = entity(&outcome, "urn:ngsi-ld:Gate:G2");
        for dropped in ["state", "stops", "count"] {
            assert!(gate.get(dropped).is_none(), "{store:?}: {dropped} in {gate:?}");
        }
        assert_eq!(gate["reading"]["value"], "21.5 °C", "{store:?}");

        let boolean = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::BooleanUnreadable));
        assert_eq!(boolean.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert!(
            boolean[0].causes.iter().any(|cause| cause == "`maybe` is not a boolean"),
            "{store:?}: {:?}",
            boolean[0]
        );
        let number = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::NumberUnreadable));
        assert_eq!(number.len(), 2, "{store:?}: {:?}", outcome.diagnostics);
        for quoted in ["`x` is not an integer", "`abc` is not an integer"] {
            assert!(
                number.iter().any(|diagnostic| diagnostic.causes.iter().any(|cause| cause == quoted)),
                "{store:?}: {quoted} in {number:?}"
            );
        }
        assert!(
            outcome.coded(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable)).is_empty(),
            "{store:?}"
        );
        assert_eq!(outcome.warnings, 3 + V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_plain_reference_read_through_a_reading_filter_over_a_missing_null_or_empty_field_gives_nothing_without_a_warning() {
    for store in STORES {
        let outcome = run_gates(
            store,
            json!([
                { "id": "G3", "open": "yes", "s": "5" },
                { "id": "G4", "t": null, "open": "yes", "s": "5", "c": null, "tags": null },
                { "id": "G5", "t": "", "open": "yes", "s": "5", "c": "" },
            ]),
        );

        for id in ["urn:ngsi-ld:Gate:G3", "urn:ngsi-ld:Gate:G4", "urn:ngsi-ld:Gate:G5"] {
            let gate = entity(&outcome, id);
            for absent in ["reading", "count", "tags"] {
                assert!(gate.get(absent).is_none(), "{store:?}: {absent} in {gate:?}");
            }
            assert_eq!(gate["state"]["value"], "open", "{store:?}");
        }
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

/// A parcel whose payload is read as JSON, whose label is read as text, and whose next number is
/// read from arithmetic Tera evaluates.
const PARCEL: &str = r#"{
    version: "v4",
    dataModel: "Parcel",
    identity: { entityName: "{{ id }}" },
    attributes: {
        payload: { type: "JsonProperty", source: "{{ p | as_json }}" },
        label: { source: "{{ l | as_string }}" },
        next: { source: "{{ (n + 1) | as_number }}" },
    },
}"#;

#[test]
fn as_json_as_string_and_a_reading_filter_inside_tera_are_read_end_to_end() {
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[RunInput {
                binding: RunBinding::Mapping(PARCEL),
                records: json!([
                    { "id": "P1", "p": r#"{"a":1}"#, "l": "", "n": 1 },
                    { "id": "P2", "p": { "a": 1 }, "l": "x" },
                    { "id": "P3", "p": "{oops", "n": 1 },
                ]),
            }],
            &["Parcel"],
            "",
        );

        let first = entity(&outcome, "urn:ngsi-ld:Parcel:P1");
        assert_eq!(first["payload"]["json"], json!({ "a": 1 }), "{store:?}");
        assert_eq!(first["label"]["value"], "", "{store:?}");
        assert_eq!(first["next"]["value"], "2", "{store:?}");
        let second = entity(&outcome, "urn:ngsi-ld:Parcel:P2");
        assert_eq!(second["payload"]["json"], json!({ "a": 1 }), "{store:?}");
        assert!(second.get("next").is_none(), "{store:?}: {second:?}");
        let third = entity(&outcome, "urn:ngsi-ld:Parcel:P3");
        assert!(third.get("payload").is_none(), "{store:?}: {third:?}");

        let unresolvable = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::TemplateUnresolvable));
        assert_eq!(unresolvable.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert!(unresolvable[0].headline.contains("`next`"), "{store:?}: {}", unresolvable[0].headline);
        let json = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::JsonTextUnreadable));
        assert_eq!(json.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert!(json[0].causes.iter().any(|cause| cause == "`{oops` is not JSON"), "{store:?}: {:?}", json[0]);
        assert_eq!(outcome.warnings, 2 + V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}
