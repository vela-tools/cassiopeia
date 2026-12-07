//! What the NGSI-v2 end-to-end tests share: the fixtures of `tests/fixtures/ngsi-v2`, the mapping
//! each entity type is routed to, and the entities the snapshot `madrid-air-current.jsonl` is written
//! as, whether it is read from its file or from a broker.

use crate::end_to_end::{harness::RunOutcome, mapping_v5::entity};
use cassiopeia_common::store_kind::StoreKind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The entity types the fixture mappings write.
pub(super) const TYPES: [&str; 3] = ["AirQualityObserved", "Device", "Alert"];

/// Each entity type of the fixtures and the mapping written for it.
pub(super) const EVERY_TYPE: [(&str, &str); 3] = [
    ("AirQualityObserved", "air-quality-observed.json5"),
    ("Device", "device.json5"),
    ("Alert", "alert.json5"),
];

/// The fixture `name` of the NGSI-v2 snapshot tests.
pub(super) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ngsi-v2").join(name)
}

/// The entities E1 to E5 of `madrid-air-current.jsonl`, as a broker serves them.
pub(super) fn madrid_air_entities() -> Vec<Value> {
    let snapshot = fs::read_to_string(fixture("madrid-air-current.jsonl")).unwrap();
    snapshot
        .lines()
        .skip(1)
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["entity"].take())
        .collect()
}

/// The `mappings` list of a manifest input that routes each entity type of `routes` to its mapping
/// fixture.
pub(super) fn mappings(routes: &[(&str, &str)]) -> String {
    let mappings: Vec<String> = routes
        .iter()
        .map(|(collection, mapping)| format!(r#"{{ collection: "{collection}", mapping: "{}" }}"#, fixture(mapping).display()))
        .collect();
    format!("[{}]", mappings.join(", "))
}

/// The manifest input that reads the snapshot fixture `snapshot` as `ngsi-v2`, routing each entity
/// type of `routes` to its mapping fixture.
pub(super) fn routed_input(snapshot: &str, routes: &[(&str, &str)]) -> String {
    format!(
        r#"{{ source: "{}", format: "ngsi-v2", mappings: {} }}"#,
        fixture(snapshot).display(),
        mappings(routes)
    )
}

/// What E1 of the fixtures becomes: its id wrapped, its scope its service path, its `NO2` with the
/// time of its `TimeInstant`, its `location` the Point of its `geo:point`, its `refDevice` to the
/// `Device` the other mapping writes for `d-17`.
pub(super) fn e1_station() -> Value {
    json!({
        "id": "urn:ngsi-ld:AirQualityObserved:Madrid-28079004",
        "type": "AirQualityObserved",
        "scope": "/Madrid/Stations",
        "NO2": { "type": "Property", "value": 22, "unitCode": "GQ", "observedAt": "2026-12-02T09:50:00Z" },
        "location": { "type": "GeoProperty", "value": { "type": "Point", "coordinates": [-3.7122, 40.4238] } },
        "refDevice": { "type": "Relationship", "object": "urn:ngsi-ld:Device:d-17", "objectType": "Device" },
        "address": { "type": "Property", "value": { "streetAddress": "Plaza de España", "addressLocality": "Madrid" } },
        "dateObserved": { "type": "Property", "value": "2026-12-02T09:50:00Z", "valueType": "DateTime" },
    })
}

/// What E2 of the fixtures becomes: its NGSI-LD id kept, its `NO2` with the time of its `timestamp`,
/// its `location` its `geo:json` Point.
pub(super) fn e2_station() -> Value {
    json!({
        "id": "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
        "type": "AirQualityObserved",
        "scope": "/Madrid/Stations",
        "NO2": { "type": "Property", "value": 31, "unitCode": "GQ", "observedAt": "2026-12-02T09:55:00Z" },
        "location": { "type": "GeoProperty", "value": { "type": "Point", "coordinates": [-3.6823, 40.4215] } },
        "refDevice": { "type": "Relationship", "object": "urn:ngsi-ld:Device:d-18", "objectType": "Device" },
    })
}

/// What E3 of the fixtures becomes: its name decoded, its maximum read through brackets, and no
/// `comment`, whose value is `null`.
pub(super) fn e3_device() -> Value {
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
pub(super) fn e4_device() -> Value {
    json!({
        "id": "urn:ngsi-ld:Device:d-18",
        "type": "Device",
        "scope": "/Madrid/Devices",
        "name": { "type": "Property", "value": "Sensor B" },
        "batteryLevel": { "type": "Property", "value": 0.6 },
    })
}

/// What E5 of the fixtures becomes: its expiry, and no scope, since its service path is `/`.
pub(super) fn e5_alert() -> Value {
    json!({
        "id": "urn:ngsi-ld:Alert:alert-7",
        "type": "Alert",
        "expiresAt": "2026-12-03T09:00:00Z",
        "description": { "type": "Property", "value": "Road closed" },
    })
}

/// Asserts that `outcome`, of a run on `store`, wrote exactly the five entities E1 to E5 of
/// `madrid-air-current.jsonl` become, each routed to the mapping of its type.
pub(super) fn assert_madrid_air(outcome: &RunOutcome, store: StoreKind) {
    assert_written(outcome, store, &[e1_station(), e2_station(), e3_device(), e4_device(), e5_alert()]);
}

/// Asserts that `outcome`, of a run on `store`, wrote exactly the entities `expected`, each equal to
/// the one written under its id.
pub(super) fn assert_written(outcome: &RunOutcome, store: StoreKind, expected: &[Value]) {
    assert_eq!(outcome.entities.len(), expected.len(), "{store:?}: {:?}", outcome.entities);
    for expected in expected {
        let id = expected["id"].as_str().unwrap();
        assert_eq!(entity(outcome, id), expected, "{store:?}");
    }
}
