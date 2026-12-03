//! The instances the items of an attribute declaration's `each` give, run end to end over several
//! records of one entity: ranked per `datasetId` when the mapping declares an `observedAt` (ETSI GS
//! CIM 009 v1.9.1 clauses 4.5.5 and 4.5.5.3), merged with the record otherwise, every observation
//! kept in a series, and taken whole from the first mapping that gives the attribute, in every store
//! and whatever the order of the records.

use crate::end_to_end::{
    harness::{RunBinding, RunInput, RunOutcome, STORES, run_end_to_end},
    sensorthings::SERIES_OUTPUT,
};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, resolver_code::ResolverCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The issue's mapping `M`: the total count, and one instance of it per vehicle type.
const M: &str = r#"{ version: "v5", entities: { station: {
    id: "urn:ngsi-ld:Station:{{ id }}",
    type: "Station",
    count: [
        { value: "{{ total }}" },
        { each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}", kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:{{ item.t }}" } },
    ],
} } }"#;

/// The issue's mapping `M-time`: `M` with an `observedAt` on both elements of `count`.
const M_TIME: &str = r#"{ version: "v5", entities: { station: {
    id: "urn:ngsi-ld:Station:{{ id }}",
    type: "Station",
    count: [
        { value: "{{ total }}", observedAt: "{{ time }}" },
        {
            each: "{{ types }}",
            value: "{{ item.n }}",
            datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}",
            observedAt: "{{ time }}",
            kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:{{ item.t }}" },
        },
    ],
} } }"#;

/// A second mapping of the station, declaring only its total count.
const TOTAL: &str = r#"{ version: "v5", entities: { station: {
    id: "urn:ngsi-ld:Station:{{ id }}",
    type: "Station",
    count: { value: "{{ total }}" },
} } }"#;

/// The issue's record `R1`.
fn r1() -> Value {
    json!({ "id": "s1", "total": 7, "time": "2026-11-26T10:00:00Z", "types": [{ "t": "bike", "n": 2 }, { "t": "ebike", "n": 5 }] })
}

/// The issue's record `R2`, counting the bikes `n`.
fn r2(n: &Value) -> Value {
    json!({ "id": "s1", "total": 6, "time": "2026-11-26T10:05:00Z", "types": [{ "t": "bike", "n": n }] })
}

/// What `mapping` writes on `store` for `records`, listed in `order`, with `output_extra` spliced into
/// the output.
fn run_listed(store: StoreKind, mapping: &'static str, records: &[Value], order: &[usize], output_extra: &str) -> RunOutcome {
    run_end_to_end(
        store,
        &[RunInput {
            binding: RunBinding::Mapping(mapping),
            records: Value::Array(order.iter().map(|index| records[*index].clone()).collect()),
        }],
        &["Station"],
        output_extra,
    )
}

/// The instances of `count` of the station `s1`, each its value, `observedAt`, `datasetId` and the
/// object of its `kind`, `null` for what an instance does not carry, in the order they are written.
fn counts(outcome: &RunOutcome) -> Vec<(Value, Value, Value, Value)> {
    let station = outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == "urn:ngsi-ld:Station:s1")
        .unwrap_or_else(|| panic!("no station was written among {:?}", outcome.entities));
    let instances = match &station["count"] {
        Value::Array(instances) => instances.clone(),
        Value::Null => Vec::new(),
        instance @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => vec![instance.clone()],
    };
    instances
        .iter()
        .map(|instance| {
            let member = |name: &str| instance.get(name).cloned().unwrap_or(Value::Null);
            (
                member("value"),
                member("observedAt"),
                member("datasetId"),
                instance["kind"].get("object").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// The instance of `value`, observed at `observed_at`, of the dataset of the vehicle type `kind`, or
/// the default instance when there is none.
fn count(value: i64, observed_at: &str, kind: Option<&str>) -> (Value, Value, Value, Value) {
    (
        json!(value),
        json!(observed_at),
        kind.map_or(Value::Null, |kind| json!(format!("urn:ngsi-ld:Dataset:{kind}"))),
        kind.map_or(Value::Null, |kind| json!(format!("urn:ngsi-ld:Kind:{kind}"))),
    )
}

#[test]
fn each_item_s_dataset_is_one_instance_from_the_latest_record_naming_it_in_every_store_and_order() {
    let records = [r1(), r2(&json!(1))];
    for store in STORES {
        for order in [[0, 1], [1, 0]] {
            assert_eq!(
                counts(&run_listed(store, M_TIME, &records, &order, "")),
                [
                    count(6, "2026-11-26T10:05:00Z", None),
                    count(1, "2026-11-26T10:05:00Z", Some("bike")),
                    count(5, "2026-11-26T10:00:00Z", Some("ebike")),
                ],
                "{store:?} {order:?}"
            );
        }
    }
}

#[test]
fn a_newer_item_naming_a_dataset_without_a_value_leaves_its_instance_out_in_every_store_and_order() {
    let records = [r1(), r2(&json!(null))];
    for store in STORES {
        for order in [[0, 1], [1, 0]] {
            assert_eq!(
                counts(&run_listed(store, M_TIME, &records, &order, "")),
                [count(6, "2026-11-26T10:05:00Z", None), count(5, "2026-11-26T10:00:00Z", Some("ebike"))],
                "{store:?} {order:?}"
            );
        }
    }
}

#[test]
fn a_series_keeps_every_instance_of_every_record_as_an_observation_in_every_store() {
    for store in STORES {
        let mut observations = counts(&run_listed(store, M_TIME, &[r1(), r2(&json!(1))], &[0, 1], SERIES_OUTPUT));
        observations.sort_by(|a, b| (a.1.as_str(), a.2.as_str()).cmp(&(b.1.as_str(), b.2.as_str())));

        assert_eq!(
            observations,
            [
                count(7, "2026-11-26T10:00:00Z", None),
                count(2, "2026-11-26T10:00:00Z", Some("bike")),
                count(5, "2026-11-26T10:00:00Z", Some("ebike")),
                count(6, "2026-11-26T10:05:00Z", None),
                count(1, "2026-11-26T10:05:00Z", Some("bike")),
            ],
            "{store:?}"
        );
    }
}

#[test]
fn without_an_observed_at_the_attribute_comes_whole_from_the_first_record_and_the_merge_is_reported() {
    let records = [r1(), r2(&json!(1))];
    for store in STORES {
        let outcome = run_listed(store, M, &records, &[0, 1], "");
        let unobserved = |value: i64, kind: Option<&str>| {
            let (value, _, dataset, object) = count(value, "", kind);
            (value, Value::Null, dataset, object)
        };

        assert_eq!(
            counts(&outcome),
            [unobserved(7, None), unobserved(2, Some("bike")), unobserved(5, Some("ebike"))],
            "{store:?}"
        );
        assert!(
            outcome.codes().contains(&DiagnosticCode::Resolver(ResolverCode::RecordsMerged)),
            "{store:?} {:?}",
            outcome.diagnostics
        );
    }
}

#[test]
fn a_later_mapping_declaring_the_attribute_without_each_adds_nothing_to_it_in_every_store() {
    let record = json!([{ "id": "s1", "total": 7, "types": [{ "t": "bike", "n": 2 }, { "t": "ebike", "n": 5 }] }]);
    for store in STORES {
        let outcome = run_end_to_end(
            store,
            &[
                RunInput {
                    binding: RunBinding::Mapping(M),
                    records: record.clone(),
                },
                RunInput {
                    binding: RunBinding::Mapping(TOTAL),
                    records: record.clone(),
                },
            ],
            &["Station"],
            "",
        );
        let unobserved = |value: i64, kind: Option<&str>| {
            let (value, _, dataset, object) = count(value, "", kind);
            (value, Value::Null, dataset, object)
        };

        assert_eq!(
            counts(&outcome),
            [unobserved(7, None), unobserved(2, Some("bike")), unobserved(5, Some("ebike"))],
            "{store:?}"
        );
    }
}
