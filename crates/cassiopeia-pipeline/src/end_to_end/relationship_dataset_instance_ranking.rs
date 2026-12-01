//! Mapping format v5 relationships told apart by the `datasetId` each record renders, run end to
//! end: current state keeps one instance of a `Relationship` or a `ListRelationship` per dataset the
//! records name, each holding the objects of the latest record naming it (ETSI GS CIM 009 v1.9.1
//! clauses 4.5.5, 4.5.5.3, 4.5.3 and 4.5.22), in every store and whatever the order of the records.

use crate::end_to_end::{
    dataset_instance_ranking::{EVERY_ORDER_OF_THREE, run},
    harness::{RunOutcome, STORES},
    sensorthings::SERIES_OUTPUT,
};
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode},
    context_field::ContextField,
    entity_template_name::EntityTemplateName,
};
use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A forecast whose records each name the model they come from and the device that measured it.
const MEASURED: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            measuredBy: {
                type: "Relationship",
                object: "urn:ngsi-ld:Device:{{ d }}",
                datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                observedAt: "{{ time }}",
            },
        },
    },
}"#;

/// A forecast whose records each name their dataset whole, and the device that measured it.
const MEASURED_IN_NAMED_DATASET: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ d }}", datasetId: "{{ dataset }}", observedAt: "{{ time }}" },
        },
    },
}"#;

/// A forecast whose records each name the model they come from and the devices that measured it.
const CALIBRATED: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            calibratedBy: {
                type: "ListRelationship",
                objectList: { each: "{{ devices | tokens }}", object: "urn:ngsi-ld:Device:{{ item }}" },
                datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                observedAt: "{{ time }}",
            },
        },
    },
}"#;

/// A forecast whose records each name the device that measured it, under one literal dataset.
const MEASURED_IN_LITERAL_DATASET: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            measuredBy: {
                type: "Relationship",
                object: "urn:ngsi-ld:Device:{{ d }}",
                datasetId: "urn:ngsi-ld:Dataset:ecmwf",
                observedAt: "{{ time }}",
            },
        },
    },
}"#;

/// A forecast whose temperature is observed, beside a relationship that names its dataset from the
/// model of each record but is observed at no time.
const UNOBSERVED_MEASURED: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            temperature: { value: "{{ t }}", as: "number", observedAt: "{{ time }}" },
            measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ d }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}" },
        },
    },
}"#;

/// Every instance of `attribute` the forecast of `S1` carries, in the order they are written.
fn instances_of(outcome: &RunOutcome, attribute: &str) -> Vec<Value> {
    let forecast = outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == "urn:ngsi-ld:WeatherForecast:S1")
        .unwrap_or_else(|| panic!("no forecast was written among {:?}", outcome.entities));
    match &forecast[attribute] {
        Value::Array(instances) => instances.clone(),
        Value::Null => Vec::new(),
        instance @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => vec![instance.clone()],
    }
}

/// The `datasetId`, object and `observedAt` of each instance of the `Relationship` `attribute` the
/// forecast of `S1` carries, in the order they are written, `null` for a member an instance does not
/// carry.
fn linked(outcome: &RunOutcome, attribute: &str) -> Vec<(Value, Value, Value)> {
    instances_of(outcome, attribute)
        .iter()
        .map(|instance| {
            let member = |name: &str| instance.get(name).cloned().unwrap_or(Value::Null);
            (member("datasetId"), member("object"), member("observedAt"))
        })
        .collect()
}

/// The `datasetId`, objects and `observedAt` of each instance of the `ListRelationship` `attribute`
/// the forecast of `S1` carries, in the order they are written, `null` for a member an instance does
/// not carry.
fn listed(outcome: &RunOutcome, attribute: &str) -> Vec<(Value, Vec<Value>, Value)> {
    instances_of(outcome, attribute)
        .iter()
        .map(|instance| {
            let member = |name: &str| instance.get(name).cloned().unwrap_or(Value::Null);
            let objects = match &instance["objectList"] {
                Value::Array(entries) => entries.iter().map(|entry| entry["object"].clone()).collect(),
                other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                    panic!("expected the objects of `{attribute}`, got {other}")
                }
            };
            (member("datasetId"), objects, member("observedAt"))
        })
        .collect()
}

/// One record of `S1` observed at `time`, naming the model `model`, when it names one, the device
/// `device`, when it names one, and the devices `devices`, when it names any.
fn record(model: Option<&str>, device: Option<&str>, devices: Option<&str>, time: &str) -> Value {
    let mut record = json!({ "station": "S1", "time": time, "t": 1.0 });
    for (member, value) in [("model", model), ("d", device), ("devices", devices)] {
        if let Some(value) = value {
            record[member] = json!(value);
        }
    }
    record
}

/// The instance of `model` reading the device `device`, observed at `time` on the day of the records.
fn instance(model: &str, device: &str, time: &str) -> (Value, Value, Value) {
    (
        json!(format!("urn:ngsi-ld:Dataset:{model}")),
        json!(format!("urn:ngsi-ld:Device:{device}")),
        json!(format!("2026-03-01T{time}:00Z")),
    )
}

/// The records of the issue's forecast, measured by one device each: `ecmwf` at `11:00` and `gfs` at
/// `12:00`.
fn two_models() -> [Value; 2] {
    [
        record(Some("ecmwf"), Some("D1"), None, "2026-03-01T11:00:00Z"),
        record(Some("gfs"), Some("D2"), None, "2026-03-01T12:00:00Z"),
    ]
}

/// Three records measured by one device each: two `ecmwf` ones, at `10:00` and `11:00`, beside a
/// `gfs` one at `12:00`.
fn three_records() -> [Value; 3] {
    [
        record(Some("ecmwf"), Some("D1"), None, "2026-03-01T10:00:00Z"),
        record(Some("ecmwf"), Some("D3"), None, "2026-03-01T11:00:00Z"),
        record(Some("gfs"), Some("D2"), None, "2026-03-01T12:00:00Z"),
    ]
}

#[test]
fn each_dataset_the_records_name_is_one_relationship_instance_in_the_order_its_dataset_first_appears_in_every_store() {
    for store in STORES {
        for order in [[0, 1], [1, 0]] {
            let outcome = run(store, MEASURED, &two_models(), &order, "");

            // The instances follow the order their datasets first appear in the source: `gfs` first
            // only when its record is listed first.
            let expected = if order[0] == 1 {
                [instance("gfs", "D2", "12:00"), instance("ecmwf", "D1", "11:00")]
            } else {
                [instance("ecmwf", "D1", "11:00"), instance("gfs", "D2", "12:00")]
            };
            assert_eq!(linked(&outcome, "measuredBy"), expected, "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_relationship_instance_takes_the_object_of_the_latest_record_naming_its_dataset_in_every_store_and_order() {
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, MEASURED, &three_records(), &order, "");

            // `gfs` is the first of the datasets only when its record, the third, is listed before
            // both `ecmwf` ones.
            let expected = if order[0] == 2 {
                [instance("gfs", "D2", "12:00"), instance("ecmwf", "D3", "11:00")]
            } else {
                [instance("ecmwf", "D3", "11:00"), instance("gfs", "D2", "12:00")]
            };
            assert_eq!(linked(&outcome, "measuredBy"), expected, "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_dataset_id_rendering_nothing_or_none_names_the_default_relationship_instance_ranked_like_any_other_in_every_store() {
    let records = [
        json!({ "station": "S1", "d": "D1", "time": "2026-03-01T10:00:00Z" }),
        json!({ "station": "S1", "dataset": "@none", "d": "D2", "time": "2026-03-01T11:00:00Z" }),
        json!({ "station": "S1", "dataset": "urn:ngsi-ld:Dataset:a", "d": "D3", "time": "2026-03-01T09:00:00Z" }),
    ];
    let default = (Value::Null, json!("urn:ngsi-ld:Device:D2"), json!("2026-03-01T11:00:00Z"));
    let named = (json!("urn:ngsi-ld:Dataset:a"), json!("urn:ngsi-ld:Device:D3"), json!("2026-03-01T09:00:00Z"));
    for store in STORES {
        for (order, expected) in [([0, 1, 2], [default.clone(), named.clone()]), ([2, 1, 0], [named.clone(), default.clone()])] {
            let outcome = run(store, MEASURED_IN_NAMED_DATASET, &records, &order, "");

            assert_eq!(linked(&outcome, "measuredBy"), expected, "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_newer_record_naming_a_dataset_without_an_object_leaves_its_relationship_instance_out_and_keeps_the_others_in_every_store_and_order() {
    let records = [
        record(Some("a"), Some("D1"), None, "2026-03-01T10:00:00Z"),
        record(Some("b"), Some("D2"), None, "2026-03-01T10:30:00Z"),
        record(Some("a"), None, None, "2026-03-01T11:00:00Z"),
    ];
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, MEASURED, &records, &order, "");

            assert_eq!(linked(&outcome, "measuredBy"), [instance("b", "D2", "10:30")], "{store:?} {order:?}");
        }
    }
}

#[test]
fn each_dataset_s_list_relationship_instance_holds_only_the_objects_of_the_record_it_is_kept_from_in_every_store_and_order() {
    let records = [
        record(Some("ecmwf"), None, Some("D1 D2"), "2026-03-01T10:00:00Z"),
        record(Some("ecmwf"), None, Some("D3 D4"), "2026-03-01T11:00:00Z"),
        record(Some("gfs"), None, Some("D5 D6"), "2026-03-01T12:00:00Z"),
    ];
    let devices = |names: [&str; 2]| names.map(|name| json!(format!("urn:ngsi-ld:Device:{name}"))).to_vec();
    let ecmwf = (json!("urn:ngsi-ld:Dataset:ecmwf"), devices(["D3", "D4"]), json!("2026-03-01T11:00:00Z"));
    let gfs = (json!("urn:ngsi-ld:Dataset:gfs"), devices(["D5", "D6"]), json!("2026-03-01T12:00:00Z"));
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, CALIBRATED, &records, &order, "");

            // Neither a dataset's earlier record nor another dataset's gives an object to an instance.
            let expected = if order[0] == 2 {
                [gfs.clone(), ecmwf.clone()]
            } else {
                [ecmwf.clone(), gfs.clone()]
            };
            assert_eq!(listed(&outcome, "calibratedBy"), expected, "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_relationship_under_a_literal_dataset_id_keeps_the_object_of_the_record_observed_last_in_every_store_and_order() {
    let records = [
        record(None, Some("D1"), None, "2026-03-01T10:00:00Z"),
        record(None, Some("D2"), None, "2026-03-01T12:00:00Z"),
        record(None, Some("D3"), None, "2026-03-01T11:00:00Z"),
    ];
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, MEASURED_IN_LITERAL_DATASET, &records, &order, "");

            assert_eq!(linked(&outcome, "measuredBy"), [instance("ecmwf", "D2", "12:00")], "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_relationship_observed_at_no_time_keeps_its_one_instance_whatever_datasets_its_records_name_in_every_store_and_order() {
    let records = [
        record(Some("ecmwf"), Some("D1"), None, "2026-03-01T11:00:00Z"),
        record(Some("gfs"), Some("D1"), None, "2026-03-01T12:00:00Z"),
        record(Some("icon"), Some("D1"), None, "2026-03-01T10:00:00Z"),
    ];
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, UNOBSERVED_MEASURED, &records, &order, "");

            // The declaration keeps its one instance, named by the record observed last over every
            // time the mapping declares, which is the `gfs` one.
            assert_eq!(
                linked(&outcome, "measuredBy"),
                [(json!("urn:ngsi-ld:Dataset:gfs"), json!("urn:ngsi-ld:Device:D1"), Value::Null)],
                "{store:?} {order:?}"
            );
        }
    }
}

#[test]
fn a_series_keeps_every_observation_of_every_dataset_s_relationship_in_every_store() {
    let records = [
        record(Some("ecmwf"), Some("D1"), None, "2026-03-01T11:00:00Z"),
        record(Some("gfs"), Some("D2"), None, "2026-03-01T12:00:00Z"),
        record(Some("ecmwf"), Some("D3"), None, "2026-03-01T10:00:00Z"),
    ];
    for store in STORES {
        let outcome = run(store, MEASURED, &records, &[0, 1, 2], SERIES_OUTPUT);

        let mut observations = linked(&outcome, "measuredBy");
        observations.sort_by(|a, b| a.2.as_str().cmp(&b.2.as_str()));
        assert_eq!(
            observations,
            [
                instance("ecmwf", "D3", "10:00"),
                instance("ecmwf", "D1", "11:00"),
                instance("gfs", "D2", "12:00")
            ],
            "{store:?}"
        );
    }
}

#[test]
fn a_relationship_instance_whose_dataset_id_is_no_uri_is_dropped_and_reported_once_as_a_property_s_is_in_every_store_and_order() {
    let records = [
        json!({ "station": "S1", "dataset": "urn:ngsi-ld:Dataset:a", "d": "D1", "time": "2026-03-01T10:00:00Z" }),
        json!({ "station": "S1", "dataset": "not a uri", "d": "D2", "time": "2026-03-01T11:00:00Z" }),
    ];
    for store in STORES {
        for order in [[0, 1], [1, 0]] {
            let outcome = run(store, MEASURED_IN_NAMED_DATASET, &records, &order, "");

            assert_eq!(linked(&outcome, "measuredBy"), [instance("a", "D1", "10:00")], "{store:?} {order:?}");
            let refused = outcome.coded(DiagnosticCode::Extractor(ExtractorCode::DatasetIdNotAUri));
            assert_eq!(refused.len(), 1, "{store:?} {order:?}: {:?}", outcome.diagnostics);
            assert_eq!(refused[0].occurrences, 1, "{store:?} {order:?}");
            assert_eq!(
                refused[0].defining,
                [
                    ContextField::EntityTemplate(EntityTemplateName::new("forecast")),
                    ContextField::Attribute(AttributePath::top_level(NameBuf::new("measuredBy").unwrap()))
                ],
                "{store:?} {order:?}"
            );
            assert!(refused[0].headline.contains("`not a uri`"), "{store:?} {order:?}: {}", refused[0].headline);
        }
    }
}
