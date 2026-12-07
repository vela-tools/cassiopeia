//! The mappings `cassiopeia ngsi-v2 scaffold` writes from `madrid-air-current.jsonl`, kept in
//! `tests/fixtures/ngsi-v2/scaffold`, run over the snapshot they were written from: they load, and
//! every entity is written, none lost to an id or a scope.

use crate::end_to_end::{
    harness::{RunSchemas, STORES, attempt_declared_end_to_end},
    mapping_v5_values::assert_silent,
    ngsi_v2_fixtures::{TYPES, assert_written, e1_station, e2_station, e3_device, e4_device, e5_alert, routed_input},
};
use serde_json::json;

/// Each entity type of the snapshot and the mapping the scaffold wrote for it, as its
/// `mappings.json5` lists them.
const SCAFFOLDED: [(&str, &str); 3] = [
    ("AirQualityObserved", "scaffold/AirQualityObserved.json5"),
    ("Alert", "scaffold/Alert.json5"),
    ("Device", "scaffold/Device.json5"),
];

#[test]
fn a_scaffolded_mapping_loads_and_runs() {
    for store in STORES {
        let (result, outcome) = attempt_declared_end_to_end(
            store,
            &routed_input("madrid-air-current.jsonl", &SCAFFOLDED),
            &RunSchemas::Permissive(&TYPES),
            "",
        );
        result.unwrap();

        // Without `--percent-decode` a name is written as the broker served it.
        let mut device = e3_device();
        device["name"]["value"] = json!("Sensor%20%3CA%3E");
        assert_written(&outcome, store, &[e1_station(), e2_station(), device, e4_device(), e5_alert()]);
        assert_silent(&outcome);
    }
}
