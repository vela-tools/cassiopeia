//! A v4 mapping and its migration to mapping format v5 run end to end: both write the same entities
//! in every representation, and the migration reports what the migration guide says it reports
//! differently.

use crate::end_to_end::harness::{RunOutcome, RunSchemas, STORES, attempt_file_end_to_end};
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, expander_code::ExpanderCode};
use cassiopeia_mapping_v4::migration::{migrate::migrate, migrated_mapping::Migration, migration_style::MigrationStyle};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::{fs, path::Path};
use temp_dir::TempDir;

/// The issue's example of a v4 mapping.
const STATIONS: &str = r#"{
    version: "v4",
    dataModel: "WeatherObserved",
    identity: { entityName: "{{ station_id }}" },
    attributes: {
        name: { source: "{{ name }}" },
        temperature: {
            source: "{{ t }}",
            transformation: "float",
            properties: {
                observedAt: { source: "{{ time }}", transformation: "datetime" },
                unitCode: { source: "CEL" },
            },
        },
        refDevice: { type: "Relationship", source: "{{ device_id }}", target: { entity: "Device" } },
        forecast: {
            transformation: "float",
            instances: [
                { source: "{{ ecmwf }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:ecmwf" } } },
                { source: "{{ gfs }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:gfs" } } },
            ],
        },
    },
}"#;

/// Two stations, as the example's CSV holds them.
const STATIONS_CSV: &str =
    "station_id,name,t,time,device_id,ecmwf,gfs\nS1,Ljubljana,21.5,2026-11-12T08:00:00Z,D 1,20.1,20.4\nS2,Maribor,19,2026-11-12T08:05:00Z,D-2,18.2,18.9\n";

/// A v4 mapping joining a street and a house number into an address.
const PLACES: &str = r#"{
    version: "v4",
    dataModel: "Place",
    identity: { entityName: "{{ id }}" },
    attributes: { address: { source: ["{{ street }}", " ", "{{ number }}"] } },
}"#;

/// A v4 asset mapping whose owner is a synthetic entity, written only for a record whose `owner_id`
/// names one.
const ASSETS: &str = r#"{
    version: "v4",
    dataModel: "Asset",
    identity: { entityName: "{{ code }}" },
    attributes: {
        owner: {
            type: "Relationship",
            source: "{{ owner_id }}",
            target: { entity: "Organization" },
            syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ owner_id }}" }, attributes: {} },
        },
    },
}"#;

/// The code an entity whose `id` renders nothing is reported under.
const ID_ABSENT: DiagnosticCode = DiagnosticCode::Expander(ExpanderCode::IdAbsent);

/// The representations every entity is compared in, as the members they splice into the output.
const REPRESENTATIONS: [&str; 3] = ["", r#", representation: "concise""#, r#", representation: "simplified""#];

/// The v5 text `mapping` migrates to.
fn migrated(mapping: &str) -> String {
    match migrate(mapping, Path::new("mapping.json5"), MigrationStyle::Exact).unwrap() {
        Migration::Migrated(migrated) => migrated.text().to_owned(),
        Migration::AlreadyV5 => panic!("the mapping is v4"),
    }
}

/// What `mapping` writes for the input `source` named `file`, on every store, in the representation
/// `output_extra` selects.
fn written(mapping: &str, file: &str, source: &str, entity_types: &[&str], output_extra: &str) -> Vec<RunOutcome> {
    let directory = TempDir::new().unwrap();
    let source_path = directory.path().join(file);
    let mapping_path = directory.path().join("mapping.json5");
    fs::write(&source_path, source).unwrap();
    fs::write(&mapping_path, mapping).unwrap();
    STORES
        .into_iter()
        .map(|store| {
            let (result, outcome) = attempt_file_end_to_end(store, &source_path, &mapping_path, &RunSchemas::Permissive(entity_types), output_extra);
            result.unwrap();
            outcome
        })
        .collect()
}

/// Asserts that `mapping` and its migration write the same entities for the input `source` named
/// `file`, in every representation, and gives the normalized entities of the migration.
fn assert_migration_writes_the_same(mapping: &str, file: &str, source: &str, entity_types: &[&str]) -> Vec<Value> {
    let migrated = migrated(mapping);
    let mut normalized = Vec::new();
    for output_extra in REPRESENTATIONS {
        let v4 = written(mapping, file, source, entity_types, output_extra);
        let v5 = written(&migrated, file, source, entity_types, output_extra);
        for (v4, v5) in v4.iter().zip(&v5) {
            assert_eq!(v4.entities, v5.entities, "{output_extra}");
        }
        if output_extra.is_empty() {
            normalized = v5.into_iter().next().map(|outcome| outcome.entities).unwrap_or_default();
        }
    }
    normalized
}

#[test]
fn the_example_and_its_migration_write_identical_entities_over_one_csv() {
    let entities = assert_migration_writes_the_same(STATIONS, "stations.csv", STATIONS_CSV, &["WeatherObserved"]);

    assert_eq!(entities.len(), 2);
}

#[test]
fn a_joined_address_leaves_out_each_absent_part_and_is_absent_when_every_field_is() {
    let records = json!([
        { "id": 1, "street": "Main", "number": 12 },
        { "id": 2, "number": 12 },
        { "id": 3, "number": 0 },
        { "id": 4 },
    ]);

    let entities = assert_migration_writes_the_same(PLACES, "places.json", &records.to_string(), &["Place"]);

    let addresses = entities
        .iter()
        .map(|entity| entity.get("address").map(|address| &address["value"]))
        .collect::<Vec<Option<&Value>>>();
    assert_eq!(addresses, [Some(&json!("Main 12")), Some(&json!(" 12")), Some(&json!(" 0")), None]);
}

#[test]
fn a_gated_peer_writes_what_v4_writes_and_warns_id_absent_for_each_record_its_guard_refuses() {
    let records = json!([{ "code": "A1", "owner_id": "O1" }, { "code": "A2" }, { "code": "A3" }]).to_string();

    let v4 = written(ASSETS, "assets.json", &records, &["Asset", "Organization"], "");
    let v5 = written(&migrated(ASSETS), "assets.json", &records, &["Asset", "Organization"], "");

    for (v4, v5) in v4.iter().zip(&v5) {
        assert_eq!(v4.entities, v5.entities);
        assert!(v4.coded(ID_ABSENT).is_empty(), "{:?}", v4.diagnostics);
        let absent = v5.coded(ID_ABSENT);
        let [absent] = absent.as_slice() else {
            panic!("the peer's absent `id`s warn once: {:?}", v5.diagnostics);
        };
        assert_eq!(absent.occurrences, 2);
    }
}
