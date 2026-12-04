//! The NGSI-v2 snapshots of `tests/fixtures/ngsi-v2` run end to end, without a broker: each entity
//! type routed to the mapping written for it, the identities those mappings give, and what a
//! snapshot of an older broker, of a user's attributes named like builtins, or of an incremental read
//! writes.

use crate::{
    end_to_end::{
        harness::{RunOutcome, RunSchemas, STORES, attempt_declared_end_to_end, attempt_file_end_to_end, entity_ids},
        mapping_v5::entity,
        mapping_v5_values::assert_silent,
        sensorthings::{SERIES_OUTPUT, instant_times},
    },
    error::PipelineError,
};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode, ingest_code::IngestCode};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The entity types the fixture mappings write.
const TYPES: [&str; 3] = ["AirQualityObserved", "Device", "Alert"];

/// Each entity type of the fixtures and the mapping written for it.
const EVERY_TYPE: [(&str, &str); 3] = [
    ("AirQualityObserved", "air-quality-observed.json5"),
    ("Device", "device.json5"),
    ("Alert", "alert.json5"),
];

/// The fixture `name` of the NGSI-v2 snapshot tests.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ngsi-v2").join(name)
}

/// The manifest input that reads the snapshot fixture `snapshot` as `ngsi-v2`, routing each entity
/// type of `routes` to its mapping fixture.
fn routed_input(snapshot: &str, routes: &[(&str, &str)]) -> String {
    let mappings: Vec<String> = routes
        .iter()
        .map(|(collection, mapping)| format!(r#"{{ collection: "{collection}", mapping: "{}" }}"#, fixture(mapping).display()))
        .collect();
    format!(
        r#"{{ source: "{}", format: "ngsi-v2", mappings: [{}] }}"#,
        fixture(snapshot).display(),
        mappings.join(", ")
    )
}

/// Runs the snapshot fixture `snapshot` on `store`, routing each entity type of `routes` to its
/// mapping fixture, into files with `output_extra` spliced into the output.
fn run_routed(store: StoreKind, snapshot: &str, routes: &[(&str, &str)], output_extra: &str) -> (Result<(), PipelineError>, RunOutcome) {
    attempt_declared_end_to_end(store, &routed_input(snapshot, routes), &RunSchemas::Permissive(&TYPES), output_extra)
}

/// What E1 of the fixtures becomes: its id wrapped, its scope its service path, its `NO2` with the
/// time of its `TimeInstant`, its `refDevice` to the `Device` the other mapping writes for `d-17`.
fn e1_station() -> Value {
    json!({
        "id": "urn:ngsi-ld:AirQualityObserved:Madrid-28079004",
        "type": "AirQualityObserved",
        "scope": "/Madrid/Stations",
        "NO2": { "type": "Property", "value": 22, "unitCode": "GQ", "observedAt": "2026-12-02T09:50:00Z" },
        "refDevice": { "type": "Relationship", "object": "urn:ngsi-ld:Device:d-17", "objectType": "Device" },
        "address": { "type": "Property", "value": { "streetAddress": "Plaza de España", "addressLocality": "Madrid" } },
        "dateObserved": { "type": "Property", "value": "2026-12-02T09:50:00Z", "valueType": "DateTime" },
    })
}

/// What E2 of the fixtures becomes: its NGSI-LD id kept, its `NO2` with the time of its `timestamp`.
fn e2_station() -> Value {
    json!({
        "id": "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
        "type": "AirQualityObserved",
        "scope": "/Madrid/Stations",
        "NO2": { "type": "Property", "value": 31, "unitCode": "GQ", "observedAt": "2026-12-02T09:55:00Z" },
        "refDevice": { "type": "Relationship", "object": "urn:ngsi-ld:Device:d-18", "objectType": "Device" },
    })
}

/// What E3 of the fixtures becomes: its name decoded, its maximum read through brackets, and no
/// `comment`, whose value is `null`.
fn e3_device() -> Value {
    json!({
        "id": "urn:ngsi-ld:Device:d-17",
        "type": "Device",
        "scope": "/Madrid/Devices",
        "name": { "type": "Property", "value": "Sensor <A>" },
        "batteryLevel": { "type": "Property", "value": 0.8 },
        "temperature_max": { "type": "Property", "value": 41.5 },
    })
}

/// What E4 of the fixtures becomes: its NGSI-LD id kept.
fn e4_device() -> Value {
    json!({
        "id": "urn:ngsi-ld:Device:d-18",
        "type": "Device",
        "scope": "/Madrid/Devices",
        "name": { "type": "Property", "value": "Sensor B" },
        "batteryLevel": { "type": "Property", "value": 0.6 },
    })
}

/// What E5 of the fixtures becomes: its expiry, and no scope, since its service path is `/`.
fn e5_alert() -> Value {
    json!({
        "id": "urn:ngsi-ld:Alert:alert-7",
        "type": "Alert",
        "expiresAt": "2026-12-03T09:00:00Z",
        "description": { "type": "Property", "value": "Road closed" },
    })
}

#[test]
fn madrid_air_current_maps_to_entities() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "madrid-air-current.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        assert_eq!(outcome.entities.len(), 5, "{store:?}: {:?}", outcome.entities);
        for expected in [e1_station(), e2_station(), e3_device(), e4_device(), e5_alert()] {
            let id = expected["id"].as_str().unwrap();
            assert_eq!(entity(&outcome, id), &expected, "{store:?}");
        }
        assert_silent(&outcome);
    }
}

#[test]
fn relationships_name_the_entities_the_other_mapping_writes() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "madrid-air-current.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        let devices: Vec<&Value> = outcome
            .entities
            .iter()
            .filter(|written| written["type"] == "Device")
            .map(|device| &device["id"])
            .collect();
        let objects: Vec<&Value> = outcome
            .entities
            .iter()
            .filter(|written| written["type"] == "AirQualityObserved")
            .map(|station| &station["refDevice"]["object"])
            .collect();
        assert_eq!(objects.len(), 2, "{store:?}");
        assert!(objects.iter().all(|object| devices.contains(object)), "{store:?}: {objects:?} {devices:?}");
    }
}

#[test]
fn an_entity_type_without_a_mapping_is_left_unmapped() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "madrid-air-current.jsonl", &[("Device", "device.json5")], "");
        result.unwrap();

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Device:d-17", "urn:ngsi-ld:Device:d-18"], "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:d-17"), &e3_device(), "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:d-18"), &e4_device(), "{store:?}");
        // Each type no entry names is reported once, counting its entities.
        let mut unmatched: Vec<(&str, u64)> = outcome
            .coded(DiagnosticCode::Expander(ExpanderCode::CollectionUnmatched))
            .iter()
            .map(|reported| (reported.headline.as_str(), reported.occurrences))
            .collect();
        unmatched.sort_unstable();
        assert_eq!(
            unmatched,
            [
                ("No mapping is bound to the source collection 'AirQualityObserved'", 2),
                ("No mapping is bound to the source collection 'Alert'", 1)
            ],
            "{store:?}"
        );
        assert_eq!(outcome.diagnostics.len(), 2, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn one_mapping_takes_every_record_of_a_detected_snapshot() {
    for store in STORES {
        let (result, outcome) = attempt_file_end_to_end(
            store,
            &fixture("madrid-air-current.jsonl"),
            &fixture("device.json5"),
            &RunSchemas::Permissive(&TYPES),
            "",
        );
        result.unwrap();

        assert_eq!(
            entity_ids(&outcome),
            [
                "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
                "urn:ngsi-ld:Device:Madrid-28079004",
                "urn:ngsi-ld:Device:alert-7",
                "urn:ngsi-ld:Device:d-17",
                "urn:ngsi-ld:Device:d-18",
            ],
            "{store:?}"
        );
        assert!(outcome.entities.iter().all(|written| written["type"] == "Device"), "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:d-17"), &e3_device(), "{store:?}");
        assert_silent(&outcome);
    }
}

#[test]
fn an_incremental_snapshot_maps_as_a_current_one() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "madrid-air-incremental.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        assert_eq!(outcome.entities.len(), 2, "{store:?}: {:?}", outcome.entities);
        assert_eq!(entity(&outcome, "urn:ngsi-ld:AirQualityObserved:Madrid-28079004"), &e1_station(), "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:AirQualityObserved:Madrid-28079008"), &e2_station(), "{store:?}");
        assert_silent(&outcome);
    }
}

#[test]
fn a_current_read_into_series_files_gives_one_instance_per_attribute() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "madrid-air-current.jsonl", &EVERY_TYPE, SERIES_OUTPUT);
        result.unwrap();

        assert_eq!(outcome.entities.len(), 5, "{store:?}: {:?}", outcome.entities);
        for (id, time) in [
            ("urn:ngsi-ld:AirQualityObserved:Madrid-28079004", "2026-12-02T09:50:00Z"),
            ("urn:ngsi-ld:AirQualityObserved:Madrid-28079008", "2026-12-02T09:55:00Z"),
        ] {
            assert_eq!(instant_times(&entity(&outcome, id)["NO2"]), [time], "{store:?} {id}");
        }
    }
}

#[test]
fn two_service_paths_never_merge() {
    for store in STORES {
        let (result, outcome) = attempt_file_end_to_end(
            store,
            &fixture("two-service-paths.jsonl"),
            &fixture("device-by-service-path.json5"),
            &RunSchemas::Permissive(&TYPES),
            "",
        );
        result.unwrap();

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Device:A:d-1", "urn:ngsi-ld:Device:B:d-1"], "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:A:d-1")["name"]["value"], "Sensor A", "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:B:d-1")["name"]["value"], "Sensor B", "{store:?}");
        assert_silent(&outcome);
    }
}

#[test]
fn an_old_brokers_entities_are_written_without_a_scope() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "old-broker.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        let mut station = e1_station();
        station.as_object_mut().unwrap().remove("scope");
        let mut device = e3_device();
        device.as_object_mut().unwrap().remove("scope");
        assert_eq!(outcome.entities.len(), 2, "{store:?}: {:?}", outcome.entities);
        assert_eq!(entity(&outcome, "urn:ngsi-ld:AirQualityObserved:Madrid-28079004"), &station, "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:Device:d-17"), &device, "{store:?}");
        assert_silent(&outcome);
    }
}

#[test]
fn a_users_service_path_attribute_gives_no_scope() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "shadowed-builtins.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        assert_eq!(entity(&outcome, "urn:ngsi-ld:AirQualityObserved:Madrid-28079004"), &e1_station(), "{store:?}");
        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:AirQualityObserved:Madrid-28079099").get("scope"),
            None,
            "{store:?}"
        );
        // The second entity holds no attribute the mapping reads, and a plain reference to an absent
        // attribute resolves to nothing without a warning, so neither entity warns.
        assert_silent(&outcome);
    }
}

#[test]
fn entity_lines_a_record_cannot_hold_are_reported_once_and_the_rest_are_written() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "misshapen-entities.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:AirQualityObserved:Madrid-28079004"], "{store:?}");
        assert_eq!(entity(&outcome, "urn:ngsi-ld:AirQualityObserved:Madrid-28079004"), &e1_station(), "{store:?}");
        let reported = outcome.coded(DiagnosticCode::Ingest(IngestCode::EntitiesMisshapen));
        assert_eq!(reported.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(
            reported[0].headline,
            format!(
                "In `{}`, 3 entity lines or members were left out: the entity on line 2 lacks an `id` or a `type` that is text, so it gives no record, and 2 more",
                fixture("misshapen-entities.jsonl").display()
            ),
            "{store:?}"
        );
        assert_eq!(reported[0].occurrences, 3, "{store:?}");
        assert_eq!(outcome.codes().len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(outcome.warnings, 3, "{store:?}");
    }
}

#[test]
fn members_that_are_no_attribute_are_reported_once_and_the_attributes_are_written() {
    for store in STORES {
        let (result, outcome) = run_routed(store, "misshapen-members.jsonl", &EVERY_TYPE, "");
        result.unwrap();

        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:Device:a"),
            &json!({
                "id": "urn:ngsi-ld:Device:a",
                "type": "Device",
                "name": { "type": "Property", "value": "Sensor C" },
                "batteryLevel": { "type": "Property", "value": 0.5 },
            }),
            "{store:?}"
        );
        let reported = outcome.coded(DiagnosticCode::Ingest(IngestCode::EntitiesMisshapen));
        assert_eq!(reported.len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(
            reported[0].headline,
            format!(
                "In `{}`, 2 entity lines or members were left out: the member `x` of the entity on line 2 is no object with a text `type`, so it is no attribute, and 1 more",
                fixture("misshapen-members.jsonl").display()
            ),
            "{store:?}"
        );
        assert_eq!(reported[0].occurrences, 2, "{store:?}");
        assert_eq!(outcome.codes().len(), 1, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(outcome.warnings, 2, "{store:?}");
    }
}
