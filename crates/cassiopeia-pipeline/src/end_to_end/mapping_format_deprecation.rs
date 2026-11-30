//! A run warns about each mapping file written in mapping format v4 once, under
//! `mapping-format-deprecated`, however many of its inputs read the file and however many cycles it
//! runs, and never about a mapping file written in mapping format v5.

use crate::end_to_end::harness::{RunOutcome, RunSchemas, RunSetup, RunStop, STORES, attempt_inputs_end_to_end, attempt_setup_end_to_end, entity_ids};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::{
    code::{diagnostic_code::DiagnosticCode, mapping_code::MappingCode},
    context_field::ContextField,
};
use pretty_assertions::assert_eq;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use temp_dir::TempDir;

/// The code the deprecation of mapping format v4 is reported under.
pub(crate) const FORMAT_DEPRECATED: DiagnosticCode = DiagnosticCode::Mapping(MappingCode::FormatDeprecated);

/// The warnings a run counts for each mapping file in format v4 it reads: the one saying the format
/// is deprecated.
pub(crate) const V4_DEPRECATION: u64 = 1;

/// The flag the harness raises once the third cycle of the scheduled run has ended.
static STOPPED_AFTER_THIRD_CYCLE: AtomicBool = AtomicBool::new(false);

/// A station mapping in format v4.
const STATIONS: &str = r#"{
    version: "v4",
    dataModel: "Station",
    identity: { entityName: "{{ code }}" },
    attributes: { name: { source: "{{ name }}" } },
}"#;

/// A place mapping in format v5.
const PLACES: &str = r#"{
    version: "v5",
    entities: {
        place: { id: "urn:ngsi-ld:Place:{{ code }}", type: "Place", name: { value: "{{ name }}" } },
    },
}"#;

/// Two stations.
const STATION_RECORDS: &str = "code,name\nS1,Main\nS2,Harbour\n";

/// Two places.
const PLACE_RECORDS: &str = "code,name\nP1,Square\nP2,Park\n";

/// The entities the stations are written as.
const STATION_IDS: [&str; 2] = ["urn:ngsi-ld:Station:S1", "urn:ngsi-ld:Station:S2"];

/// The mapping files and records of one run, kept in a folder of their own.
struct RunFiles {
    folder: TempDir,
}

impl RunFiles {
    fn new() -> RunFiles {
        RunFiles {
            folder: TempDir::new().unwrap(),
        }
    }

    /// Writes `content` into the file `name` of the folder and returns its path.
    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.folder.path().join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

/// The manifest input reading the records at `source` through the mapping file at `mapping`.
fn input(source: &Path, mapping: &Path) -> String {
    format!(r#"{{ source: "{}", mapping: "{}" }}"#, source.display(), mapping.display())
}

/// Runs the `declared` inputs once on `store`, validating `Station` and `Place` entities against an
/// accept-anything schema, and returns what the run wrote and reported.
fn run(store: StoreKind, declared: &[String]) -> RunOutcome {
    let (result, outcome) = attempt_inputs_end_to_end(store, declared, &["Station", "Place"]);
    result.unwrap();
    outcome
}

/// The mapping files the run's deprecation warnings name, in the order it reported them.
fn deprecated_documents(outcome: &RunOutcome) -> Vec<&ContextField> {
    outcome.coded(FORMAT_DEPRECATED).iter().flat_map(|diagnostic| &diagnostic.defining).collect()
}

#[test]
fn one_v4_mapping_file_warns_once_naming_the_file_the_removal_release_and_the_migrate_command() {
    for store in STORES {
        let files = RunFiles::new();
        let mapping = files.write("stations.json5", STATIONS);
        let source = files.write("stations.csv", STATION_RECORDS);

        let outcome = run(store, &[input(&source, &mapping)]);

        let warnings = outcome.coded(FORMAT_DEPRECATED);
        let [warning] = warnings.as_slice() else {
            panic!("one deprecation warning must be reported on {store:?}: {:?}", outcome.diagnostics);
        };
        let path = mapping.display();
        assert_eq!(
            warning.headline,
            format!("Mapping `{path}` uses mapping format v4, which Cassiopeia 1.7.0 removes"),
            "{store:?}"
        );
        assert_eq!(
            warning.causes,
            [format!(
                "Convert it with `cassiopeia mapping migrate {path}`. If something it relies on can't be written in v5, open an issue in the Cassiopeia repository before 1.7.0"
            )],
            "{store:?}"
        );
        assert_eq!(warning.defining, [ContextField::MappingDocument(mapping.clone())], "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(entity_ids(&outcome), STATION_IDS, "{store:?}");
    }
}

#[test]
fn a_v4_and_a_v5_mapping_file_warn_once_for_the_v4_file() {
    for store in STORES {
        let files = RunFiles::new();
        let stations = files.write("stations.json5", STATIONS);
        let places = files.write("places.json5", PLACES);
        let declared = [
            input(&files.write("stations.csv", STATION_RECORDS), &stations),
            input(&files.write("places.csv", PLACE_RECORDS), &places),
        ];

        let outcome = run(store, &declared);

        assert_eq!(deprecated_documents(&outcome), [&ContextField::MappingDocument(stations)], "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(
            entity_ids(&outcome),
            [
                "urn:ngsi-ld:Place:P1",
                "urn:ngsi-ld:Place:P2",
                "urn:ngsi-ld:Station:S1",
                "urn:ngsi-ld:Station:S2"
            ],
            "{store:?}"
        );
    }
}

#[test]
fn one_v4_mapping_file_read_by_two_inputs_warns_once() {
    for store in STORES {
        let files = RunFiles::new();
        let mapping = files.write("stations.json5", STATIONS);
        let declared = [
            input(&files.write("north.csv", "code,name\nS1,Main\n"), &mapping),
            input(&files.write("south.csv", "code,name\nS2,Harbour\n"), &mapping),
        ];

        let outcome = run(store, &declared);

        assert_eq!(deprecated_documents(&outcome), [&ContextField::MappingDocument(mapping)], "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(entity_ids(&outcome), STATION_IDS, "{store:?}");
    }
}

#[test]
fn one_v4_mapping_file_named_by_three_paths_warns_once_under_the_first() {
    for store in STORES {
        let files = RunFiles::new();
        let mapping = files.write("stations.json5", STATIONS);
        fs::create_dir(files.folder.path().join("inputs")).unwrap();
        let declared = [
            input(&files.write("north.csv", "code,name\nS1,Main\n"), &mapping),
            input(
                &files.write("south.csv", "code,name\nS2,Harbour\n"),
                &files.folder.path().join(".").join("stations.json5"),
            ),
            input(
                &files.write("east.csv", "code,name\nS3,Pier\n"),
                &files.folder.path().join("inputs").join("..").join("stations.json5"),
            ),
        ];

        let outcome = run(store, &declared);

        assert_eq!(deprecated_documents(&outcome), [&ContextField::MappingDocument(mapping)], "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(
            entity_ids(&outcome),
            ["urn:ngsi-ld:Station:S1", "urn:ngsi-ld:Station:S2", "urn:ngsi-ld:Station:S3"],
            "{store:?}"
        );
    }
}

#[test]
fn a_scheduled_run_of_three_cycles_over_one_v4_mapping_file_warns_once() {
    let files = RunFiles::new();
    let mapping = files.write("stations.json5", STATIONS);
    let source = files.write("stations.csv", STATION_RECORDS);
    let schemas = RunSchemas::Permissive(&["Station"]);
    let setup = RunSetup {
        schedule: Some(r#"{ mode: "every", value: "1s" }"#),
        stop: RunStop::after_cycles(&STOPPED_AFTER_THIRD_CYCLE, 3),
        ..RunSetup::files(&schemas, "")
    };

    let (result, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &input(&source, &mapping), &setup);

    result.unwrap();
    assert_eq!(outcome.temporary_entries_after_cycles.len(), 3, "three cycles must end");
    assert_eq!(deprecated_documents(&outcome), [&ContextField::MappingDocument(mapping)]);
    assert_eq!(outcome.warnings, V4_DEPRECATION, "{:?}", outcome.diagnostics);
}

#[test]
fn a_v5_mapping_file_never_warns() {
    for store in STORES {
        let files = RunFiles::new();
        let mapping = files.write("places.json5", PLACES);
        let source = files.write("places.csv", PLACE_RECORDS);

        let outcome = run(store, &[input(&source, &mapping)]);

        assert!(outcome.coded(FORMAT_DEPRECATED).is_empty(), "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(outcome.warnings, 0, "{store:?}: {:?}", outcome.diagnostics);
        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Place:P1", "urn:ngsi-ld:Place:P2"], "{store:?}");
    }
}
