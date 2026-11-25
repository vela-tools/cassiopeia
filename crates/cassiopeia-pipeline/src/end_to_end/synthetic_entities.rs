//! A synthetic entity that the mappings of several inputs name, each with a value of its own, takes
//! the value of the mapping the manifest lists first, on every run and entity store, whichever
//! input's records reach the resolver first; and an observed entity links each synthetic entity its
//! records name once, from the earliest record naming it.

use crate::end_to_end::{
    harness::{RunBinding, RunInput, run_end_to_end},
    repeated_runs::assert_every_run_and_store_writes_the_same,
};
use pretty_assertions::assert_eq;
use serde_json::json;

/// A station operated by the operator its record names, with the label its record gives it.
const STATION: &str = r#"{
    version: "v4",
    dataModel: "Station",
    identity: { entityName: "{{ code }}" },
    attributes: {
        operatedBy: {
            type: "Relationship",
            source: "{{ operator }}",
            target: { entity: "Operator" },
            syntheticEntity: { dataModel: "Operator", identity: { entityName: "{{ operator }}" }, attributes: { label: { source: "{{ label }}" } } },
        },
    },
}"#;

/// A depot operated by the operator its record names, with the label its record gives it.
const DEPOT: &str = r#"{
    version: "v4",
    dataModel: "Depot",
    identity: { entityName: "{{ code }}" },
    attributes: {
        operatedBy: {
            type: "Relationship",
            source: "{{ operator }}",
            target: { entity: "Operator" },
            syntheticEntity: { dataModel: "Operator", identity: { entityName: "{{ operator }}" }, attributes: { label: { source: "{{ label }}" } } },
        },
    },
}"#;

#[test]
fn a_synthetic_entity_two_inputs_name_with_different_values_takes_the_first_input_s_value_on_every_run_and_store() {
    let records = |prefix: &str, label: &str| {
        json!(
            (0..200)
                .map(|record| json!({ "code": format!("{prefix}{record}"), "operator": "O1", "label": label }))
                .collect::<Vec<_>>()
        )
    };
    let inputs = [
        RunInput {
            binding: RunBinding::Mapping(STATION),
            records: records("S", "City"),
        },
        RunInput {
            binding: RunBinding::Mapping(DEPOT),
            records: records("D", "Region"),
        },
    ];
    assert_every_run_and_store_writes_the_same(
        |store| run_end_to_end(store, &inputs, &["Station", "Depot", "Operator"], ""),
        |outcome| {
            let operator = outcome
                .entities
                .iter()
                .find(|entity| entity["id"] == "urn:ngsi-ld:Operator:O1")
                .unwrap_or_else(|| panic!("no operator was written: {:?}", outcome.entities));
            assert_eq!(operator["label"]["value"], "City");
        },
    );
}

/// A station observed over time, operated by the operator each observation names.
const OBSERVED_STATION: &str = r#"{
    version: "v4",
    dataModel: "Station",
    identity: { entityName: "{{ code }}" },
    attributes: {
        temperature: { source: "{{ t }}", transformation: "float", properties: { observedAt: { source: "{{ at }}" } } },
        operatedBy: {
            type: "Relationship",
            source: "{{ operator }}",
            target: { entity: "Operator" },
            syntheticEntity: { dataModel: "Operator", identity: { entityName: "{{ operator }}" }, attributes: {} },
        },
    },
}"#;

#[test]
fn an_observed_entity_links_each_synthetic_entity_its_records_name_once_from_the_earliest_record_on_every_run_and_store() {
    let records = json!([
        { "code": "S1", "t": 20.5, "at": "2026-03-01T10:00:00Z", "operator": "O1" },
        { "code": "S1", "t": 21.5, "at": "2026-03-01T11:00:00Z", "operator": "O2" },
        { "code": "S1", "t": 22.5, "at": "2026-03-01T12:00:00Z", "operator": "O1" },
    ]);
    let inputs = [RunInput {
        binding: RunBinding::Mapping(OBSERVED_STATION),
        records,
    }];
    assert_every_run_and_store_writes_the_same(
        |store| run_end_to_end(store, &inputs, &["Station", "Operator"], ""),
        |outcome| {
            let station = outcome
                .entities
                .iter()
                .find(|entity| entity["id"] == "urn:ngsi-ld:Station:S1")
                .unwrap_or_else(|| panic!("no station was written: {:?}", outcome.entities));
            assert_eq!(station["operatedBy"]["object"], "urn:ngsi-ld:Operator:O1");
            let mut operators: Vec<&str> = outcome
                .entities
                .iter()
                .filter(|entity| entity["type"] == "Operator")
                .filter_map(|entity| entity["id"].as_str())
                .collect();
            operators.sort_unstable();
            assert_eq!(operators, ["urn:ngsi-ld:Operator:O1", "urn:ngsi-ld:Operator:O2"]);
        },
    );
}
