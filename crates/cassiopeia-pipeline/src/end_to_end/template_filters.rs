use crate::end_to_end::{
    harness::{RunBinding, RunInput, RunOutcome, STORES, entity_ids, run_end_to_end},
    mapping_format_deprecation::V4_DEPRECATION,
};
use cassiopeia_common::store_kind::StoreKind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A station whose `codes` are split through `tokens` into a `ListProperty`, and whose
/// `temperature` names its dataset through `ascii_id`.
const STATION: &str = r#"{
    version: "v4",
    dataModel: "WeatherObserved",
    identity: { entityName: "{{ id }}" },
    attributes: {
        codes: { type: "ListProperty", source: "{{ codes | tokens }}" },
        temperature: {
            source: "{{ temperature }}",
            transformation: "float",
            properties: { datasetId: { source: "urn:ngsi-ld:Dataset:{{ name | ascii_id }}" } },
        },
    },
}"#;

/// Runs the [`STATION`] mapping over `records`.
fn run_stations(store: StoreKind, records: Value) -> RunOutcome {
    run_end_to_end(
        store,
        &[RunInput {
            binding: RunBinding::Mapping(STATION),
            records,
        }],
        &["WeatherObserved"],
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
fn a_list_property_read_through_tokens_writes_one_item_per_code() {
    for store in STORES {
        let outcome = run_stations(store, json!([{ "id": "S1", "codes": "744 777, 320", "temperature": 21.5, "name": "E7W" }]));

        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:WeatherObserved:S1")["codes"],
            json!({ "type": "ListProperty", "valueList": ["744", "777", "320"] }),
            "{store:?}"
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_dataset_id_read_through_ascii_id_writes_the_cleaned_name() {
    for store in STORES {
        let outcome = run_stations(store, json!([{ "id": "S1", "codes": "744", "temperature": 21.5, "name": "München Hbf" }]));

        assert_eq!(
            entity(&outcome, "urn:ngsi-ld:WeatherObserved:S1")["temperature"]["datasetId"],
            "urn:ngsi-ld:Dataset:MunchenHbf",
            "{store:?}"
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_missing_null_or_empty_field_read_through_tokens_or_ascii_id_gives_nothing_without_a_warning() {
    for store in STORES {
        let outcome = run_stations(
            store,
            json!([
                { "id": "S2", "temperature": 22.5 },
                { "id": "S3", "codes": null, "temperature": 23.5, "name": null },
                { "id": "S4", "codes": "", "temperature": 24.5, "name": "" },
            ]),
        );

        assert_eq!(
            entity_ids(&outcome),
            [
                "urn:ngsi-ld:WeatherObserved:S2",
                "urn:ngsi-ld:WeatherObserved:S3",
                "urn:ngsi-ld:WeatherObserved:S4"
            ],
            "{store:?}"
        );
        for id in [
            "urn:ngsi-ld:WeatherObserved:S2",
            "urn:ngsi-ld:WeatherObserved:S3",
            "urn:ngsi-ld:WeatherObserved:S4",
        ] {
            let station = entity(&outcome, id);
            assert!(station.get("codes").is_none(), "{store:?}: {station:?}");
            assert!(station["temperature"].get("value").is_some(), "{store:?}: {station:?}");
            assert!(station["temperature"].get("datasetId").is_none(), "{store:?}: {station:?}");
        }
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}
