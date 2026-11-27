//! A series run folds every record of an entity into the one temporal entity it writes. An attribute
//! without `observedAt` is kept from the entity's first record in the source, whichever order the
//! records reach the fold in and whichever of them is the oldest, and the file lists the entities in
//! the order of their first records. Each observation keeps the objects its own record gives a
//! relationship observed with it, and a relationship without `observedAt` the objects joined across
//! every record.

use crate::end_to_end::{
    harness::{RunBinding, listed_ids, run_csv_end_to_end},
    repeated_runs::assert_every_run_and_store_writes_the_same,
    sensorthings::{SERIES_OUTPUT, entity},
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A sensor with a `temperature` it observes and a `status` it does not.
const SENSOR: &str = r#"{
    version: "v4",
    dataModel: "Sensor",
    identity: { entityName: "{{ code }}" },
    attributes: {
        status: { source: "{{ status }}" },
        temperature: { source: "{{ t }}", transformation: "integer", properties: { observedAt: { source: "{{ time }}" } } },
    },
}"#;

/// Three records of each of two sensors, interleaved and newest first, each with a status of its own.
const READINGS: &str = "code,status,t,time\n\
                        S2,warm,21,2026-03-01T12:00:00Z\n\
                        S1,ok,20,2026-03-01T12:00:00Z\n\
                        S2,cold,19,2026-03-01T11:00:00Z\n\
                        S1,warn,18,2026-03-01T11:00:00Z\n\
                        S2,off,17,2026-03-01T10:00:00Z\n\
                        S1,idle,16,2026-03-01T10:00:00Z\n";

#[test]
fn an_attribute_without_observed_at_the_records_disagree_on_is_kept_from_the_first_record_in_the_source_on_every_run_and_store() {
    assert_every_run_and_store_writes_the_same(
        |store| run_csv_end_to_end(store, READINGS, &RunBinding::Mapping(SENSOR), &["Sensor"], SERIES_OUTPUT),
        |outcome| {
            assert_eq!(listed_ids(&outcome.entities), ["urn:ngsi-ld:Sensor:S2", "urn:ngsi-ld:Sensor:S1"]);
            // Each sensor's first record in the source is its newest, so the status kept is neither
            // the oldest record's nor the last record's.
            assert_eq!(entity(outcome, "urn:ngsi-ld:Sensor:S2")["status"]["value"], "warm");
            assert_eq!(entity(outcome, "urn:ngsi-ld:Sensor:S1")["status"]["value"], "ok");
        },
    );
}

/// A sensor whose readings each name the station they were read at and the device that read them,
/// and the line serving the station, which they do not observe.
const LINKED_SENSOR: &str = r#"{
    version: "v5",
    entities: {
        sensor: {
            id: "urn:ngsi-ld:Sensor:{{ code }}",
            type: "Sensor",
            atStation: { type: "Relationship", object: "urn:ngsi-ld:Station:{{ station }}", observedAt: "{{ time }}" },
            temperature: {
                value: "{{ t }}",
                as: "integer",
                observedAt: "{{ time }}",
                measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device }}" },
            },
            servedBy: { type: "ListRelationship", objectList: ["urn:ngsi-ld:Line:{{ line }}"] },
        },
    },
}"#;

/// Three readings of one sensor, newest first, each at a station, by a device and on a line of its
/// own but the last, which shares the first one's line.
const LINKED_READINGS: &str = "code,station,device,line,t,time\n\
                               S1,C,D3,L2,18,2026-03-01T12:00:00Z\n\
                               S1,A,D1,L1,16,2026-03-01T10:00:00Z\n\
                               S1,B,D2,L2,17,2026-03-01T11:00:00Z\n";

/// The `observedAt` of each instance of the series attribute `attribute`, in the order written, with
/// the object `object` reads off it.
fn observed_objects(attribute: &Value, object: impl Fn(&Value) -> &Value) -> Vec<(Value, Value)> {
    attribute
        .as_array()
        .expect("a series attribute is an array of instances")
        .iter()
        .map(|instance| (instance["observedAt"].clone(), object(instance).clone()))
        .collect()
}

#[test]
fn each_observation_keeps_its_own_record_s_objects_of_an_observed_relationship_and_an_unobserved_one_joins_every_record_s_on_every_run_and_store() {
    assert_every_run_and_store_writes_the_same(
        |store| run_csv_end_to_end(store, LINKED_READINGS, &RunBinding::Mapping(LINKED_SENSOR), &["Sensor"], SERIES_OUTPUT),
        |outcome| {
            let sensor = entity(outcome, "urn:ngsi-ld:Sensor:S1");
            let at = |time: &str, object: &str| (json!(format!("2026-03-01T{time}:00Z")), json!(object));
            assert_eq!(
                observed_objects(&sensor["atStation"], |instance| &instance["object"]),
                [
                    at("10:00", "urn:ngsi-ld:Station:A"),
                    at("11:00", "urn:ngsi-ld:Station:B"),
                    at("12:00", "urn:ngsi-ld:Station:C"),
                ]
            );
            assert_eq!(
                observed_objects(&sensor["temperature"], |instance| &instance["measuredBy"]["object"]),
                [
                    at("10:00", "urn:ngsi-ld:Device:D1"),
                    at("11:00", "urn:ngsi-ld:Device:D2"),
                    at("12:00", "urn:ngsi-ld:Device:D3"),
                ]
            );
            // The line is not observed, so it holds the lines of every record, each once at the place
            // of the earliest record naming it, as current-state output does.
            assert_eq!(
                sensor["servedBy"]["objectList"],
                json!([{ "object": "urn:ngsi-ld:Line:L2" }, { "object": "urn:ngsi-ld:Line:L1" }])
            );
        },
    );
}
