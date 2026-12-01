//! Mapping format v5 instances told apart by the `datasetId` each record renders, run end to end:
//! current state keeps one instance per dataset the records name, each from the latest record naming
//! it (ETSI GS CIM 009 v1.9.1 clauses 4.5.5 and 4.5.5.3), in every store and whatever the order of
//! the records.

use crate::end_to_end::{
    harness::{RunBinding, RunInput, RunOutcome, STORES, run_end_to_end},
    sensorthings::SERIES_OUTPUT,
};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, extractor_code::ExtractorCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A forecast declared twice, each declaration naming its dataset from a field of its own.
const TWO_DECLARATIONS: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            temperature: [
                { value: "{{ first }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:{{ m }}", observedAt: "{{ time }}" },
                { value: "{{ second }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:{{ n }}", observedAt: "{{ time }}" },
            ],
        },
    },
}"#;

/// A forecast whose records each name the model they come from.
const FORECAST: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            temperature: {
                value: "{{ t }}",
                as: "number",
                datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                observedAt: "{{ time }}",
            },
        },
    },
}"#;

/// A forecast whose records each name their dataset whole.
const NAMED_DATASET: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            temperature: { value: "{{ t }}", as: "number", datasetId: "{{ dataset }}", observedAt: "{{ time }}" },
        },
    },
}"#;

/// Two models' forecasts in one record, each under a literal `datasetId` and observed at a time of
/// its own.
const LITERAL_DATASETS: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            temperature: [
                { value: "{{ ecmwf }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:ecmwf", observedAt: "{{ ecmwf_time }}" },
                { value: "{{ gfs }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:gfs", observedAt: "{{ gfs_time }}" },
            ],
        },
    },
}"#;

/// A forecast whose records each name their model and the device that measured it, once as a
/// `Relationship` and once as a `ListRelationship`.
const MEASURED_FORECAST: &str = r#"{
    version: "v5",
    entities: {
        forecast: {
            id: "urn:ngsi-ld:WeatherForecast:{{ station }}",
            type: "WeatherForecast",
            temperature: {
                value: "{{ t }}",
                as: "number",
                datasetId: "urn:ngsi-ld:Dataset:{{ model }}",
                observedAt: "{{ time }}",
                measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}" },
                calibratedBy: { type: "ListRelationship", objectList: ["urn:ngsi-ld:Device:{{ device }}"] },
            },
        },
    },
}"#;

/// Every order three records can be listed in, each record named by its index.
pub(crate) const EVERY_ORDER_OF_THREE: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

/// What `mapping` writes on `store` for `records`, listed in `order`, with `output_extra` spliced
/// into the output.
pub(crate) fn run(store: StoreKind, mapping: &'static str, records: &[Value], order: &[usize], output_extra: &str) -> RunOutcome {
    let listed = order.iter().map(|index| records[*index].clone()).collect();
    run_end_to_end(
        store,
        &[RunInput {
            binding: RunBinding::Mapping(mapping),
            records: Value::Array(listed),
        }],
        &["WeatherForecast"],
        output_extra,
    )
}

/// The value, `observedAt` and `datasetId` of each instance of `temperature` the forecast of `S1`
/// carries, in the order they are written, `null` for a member an instance does not carry.
fn temperatures(outcome: &RunOutcome) -> Vec<(Value, Value, Value)> {
    let forecast = outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == "urn:ngsi-ld:WeatherForecast:S1")
        .unwrap_or_else(|| panic!("no forecast was written among {:?}", outcome.entities));
    let instances = match &forecast["temperature"] {
        Value::Array(instances) => instances.clone(),
        Value::Null => Vec::new(),
        instance @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => vec![instance.clone()],
    };
    instances
        .iter()
        .map(|instance| {
            let member = |name: &str| instance.get(name).cloned().unwrap_or(Value::Null);
            (member("value"), member("observedAt"), member("datasetId"))
        })
        .collect()
}

/// The issue's forecast: two `ecmwf` records, at `11:00` and `10:00`, around a `gfs` one at `12:00`.
fn forecasts() -> [Value; 3] {
    [
        json!({ "station": "S1", "model": "ecmwf", "t": 21.5, "time": "2026-03-01T11:00:00Z" }),
        json!({ "station": "S1", "model": "gfs", "t": 22.0, "time": "2026-03-01T12:00:00Z" }),
        json!({ "station": "S1", "model": "ecmwf", "t": 20.0, "time": "2026-03-01T10:00:00Z" }),
    ]
}

fn ecmwf() -> (Value, Value, Value) {
    (json!(21.5), json!("2026-03-01T11:00:00Z"), json!("urn:ngsi-ld:Dataset:ecmwf"))
}

fn gfs() -> (Value, Value, Value) {
    (json!(22.0), json!("2026-03-01T12:00:00Z"), json!("urn:ngsi-ld:Dataset:gfs"))
}

#[test]
fn each_dataset_the_records_name_is_one_instance_from_the_latest_record_naming_it_in_every_store_and_order() {
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, FORECAST, &forecasts(), &order, "");

            // The instances follow the order their datasets first appear in the source: `gfs` first
            // only when its record is listed first.
            let expected = if order[0] == 1 { [gfs(), ecmwf()] } else { [ecmwf(), gfs()] };
            assert_eq!(temperatures(&outcome), expected, "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_dataset_id_rendering_nothing_or_none_names_the_default_instance_in_every_store() {
    let records = [
        json!({ "station": "S1", "t": 1.0, "time": "2026-03-01T10:00:00Z" }),
        json!({ "station": "S1", "dataset": "@none", "t": 2.0, "time": "2026-03-01T11:00:00Z" }),
        json!({ "station": "S1", "dataset": "urn:ngsi-ld:Dataset:a", "t": 3.0, "time": "2026-03-01T09:00:00Z" }),
    ];
    let default = (json!(2.0), json!("2026-03-01T11:00:00Z"), Value::Null);
    let named = (json!(3.0), json!("2026-03-01T09:00:00Z"), json!("urn:ngsi-ld:Dataset:a"));
    for store in STORES {
        for (order, expected) in [([0, 1, 2], [default.clone(), named.clone()]), ([2, 1, 0], [named.clone(), default.clone()])] {
            let outcome = run(store, NAMED_DATASET, &records, &order, "");

            assert_eq!(temperatures(&outcome), expected, "{store:?} {order:?}");
        }
    }
}

#[test]
fn a_newer_record_naming_a_dataset_without_a_value_leaves_its_instance_out_and_keeps_the_others_in_every_store_and_order() {
    let records = [
        json!({ "station": "S1", "model": "a", "t": 1.0, "time": "2026-03-01T10:00:00Z" }),
        json!({ "station": "S1", "model": "b", "t": 2.0, "time": "2026-03-01T10:30:00Z" }),
        json!({ "station": "S1", "model": "a", "time": "2026-03-01T11:00:00Z" }),
    ];
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, FORECAST, &records, &order, "");

            assert_eq!(
                temperatures(&outcome),
                [(json!(2.0), json!("2026-03-01T10:30:00Z"), json!("urn:ngsi-ld:Dataset:b"))],
                "{store:?} {order:?}"
            );
        }
    }
}

#[test]
fn a_dataset_two_declarations_name_is_one_instance_from_the_latest_record_naming_it_in_every_store_and_order() {
    let records = [
        json!({ "station": "S1", "m": "a", "n": "a", "first": 1.0, "second": 2.0, "time": "2026-03-01T10:00:00Z" }),
        json!({ "station": "S1", "m": "b", "n": "a", "first": 3.0, "second": 4.0, "time": "2026-03-01T11:00:00Z" }),
    ];
    for store in STORES {
        for order in [[0, 1], [1, 0]] {
            let outcome = run(store, TWO_DECLARATIONS, &records, &order, "");

            // Each declaration writes the instances it gives in the order their datasets first appear.
            assert_eq!(
                temperatures(&outcome),
                [
                    (json!(3.0), json!("2026-03-01T11:00:00Z"), json!("urn:ngsi-ld:Dataset:b")),
                    (json!(4.0), json!("2026-03-01T11:00:00Z"), json!("urn:ngsi-ld:Dataset:a")),
                ],
                "{store:?} {order:?}"
            );
            assert_eq!(outcome.warnings, 0, "{store:?} {order:?} {:?}", outcome.diagnostics);
        }
    }
}

#[test]
fn one_record_naming_a_dataset_through_two_declarations_keeps_the_first_instance_with_a_warning_in_every_store() {
    let records = [json!({ "station": "S1", "m": "a", "n": "a", "first": 1.0, "second": 2.0, "time": "2026-03-01T10:00:00Z" })];
    for store in STORES {
        let outcome = run(store, TWO_DECLARATIONS, &records, &[0], "");

        assert_eq!(
            temperatures(&outcome),
            [(json!(1.0), json!("2026-03-01T10:00:00Z"), json!("urn:ngsi-ld:Dataset:a"))],
            "{store:?}"
        );
        assert_eq!(outcome.codes(), [DiagnosticCode::Extractor(ExtractorCode::DatasetIdDuplicate)], "{store:?}");
    }
}

#[test]
fn literal_dataset_ids_keep_one_instance_per_declaration_each_from_the_record_observed_last_in_it_in_every_store() {
    let records = [
        json!({ "station": "S1", "ecmwf": 21.5, "ecmwf_time": "2026-03-01T11:00:00Z", "gfs": 22.0, "gfs_time": "2026-03-01T09:00:00Z" }),
        json!({ "station": "S1", "ecmwf": 23.5, "ecmwf_time": "2026-03-01T10:00:00Z", "gfs": 24.0, "gfs_time": "2026-03-01T12:00:00Z" }),
    ];
    for store in STORES {
        for order in [[0, 1], [1, 0]] {
            let outcome = run(store, LITERAL_DATASETS, &records, &order, "");

            assert_eq!(
                temperatures(&outcome),
                [
                    (json!(21.5), json!("2026-03-01T11:00:00Z"), json!("urn:ngsi-ld:Dataset:ecmwf")),
                    (json!(24.0), json!("2026-03-01T12:00:00Z"), json!("urn:ngsi-ld:Dataset:gfs")),
                ],
                "{store:?} {order:?}"
            );
        }
    }
}

#[test]
fn a_series_keeps_every_observation_of_every_dataset_in_every_store() {
    for store in STORES {
        let outcome = run(store, FORECAST, &forecasts(), &[0, 1, 2], SERIES_OUTPUT);

        let mut observations = temperatures(&outcome);
        observations.sort_by(|a, b| a.1.as_str().cmp(&b.1.as_str()));
        assert_eq!(
            observations,
            [(json!(20.0), json!("2026-03-01T10:00:00Z"), json!("urn:ngsi-ld:Dataset:ecmwf")), ecmwf(), gfs(),],
            "{store:?}"
        );
    }
}

/// The `datasetId` of each instance of `temperature` the forecast of `S1` carries, in the order they
/// are written, with the object of its nested `measuredBy` and the objects of its nested
/// `calibratedBy`.
fn measurements(outcome: &RunOutcome) -> Vec<(Value, Value, Vec<Value>)> {
    let forecast = outcome
        .entities
        .iter()
        .find(|entity| entity["id"] == "urn:ngsi-ld:WeatherForecast:S1")
        .unwrap_or_else(|| panic!("no forecast was written among {:?}", outcome.entities));
    let Value::Array(instances) = &forecast["temperature"] else {
        panic!("expected the instances of `temperature`, got {forecast}");
    };
    instances
        .iter()
        .map(|instance| {
            let calibrated = match &instance["calibratedBy"]["objectList"] {
                Value::Array(objects) => objects.iter().map(|object| object["object"].clone()).collect(),
                other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                    panic!("expected the objects of `calibratedBy`, got {other}")
                }
            };
            (instance["datasetId"].clone(), instance["measuredBy"]["object"].clone(), calibrated)
        })
        .collect()
}

#[test]
fn each_dataset_s_instance_takes_the_relationships_nested_beneath_it_from_the_record_it_is_kept_from_in_every_store_and_order() {
    let devices = ["E1", "G", "E2"];
    let records: Vec<Value> = forecasts()
        .into_iter()
        .zip(devices)
        .map(|(mut record, device)| {
            record["device"] = json!(device);
            record
        })
        .collect();
    let device = |name: &str| json!(format!("urn:ngsi-ld:Device:{name}"));
    for store in STORES {
        for order in EVERY_ORDER_OF_THREE {
            let outcome = run(store, MEASURED_FORECAST, &records, &order, "");

            // An instance's sub-attributes are kept with it (ETSI GS CIM 009 v1.9.1 clause 4.5.5.3),
            // so the objects of its relationships are those of the latest record naming its
            // dataset, the `11:00` one for `ecmwf`, whichever order the records are listed in.
            let ecmwf = (json!("urn:ngsi-ld:Dataset:ecmwf"), device("E1"), vec![device("E1")]);
            let gfs = (json!("urn:ngsi-ld:Dataset:gfs"), device("G"), vec![device("G")]);
            let expected = if order[0] == 1 { [gfs, ecmwf] } else { [ecmwf, gfs] };
            assert_eq!(measurements(&outcome), expected, "{store:?} {order:?}");
        }
    }
}
