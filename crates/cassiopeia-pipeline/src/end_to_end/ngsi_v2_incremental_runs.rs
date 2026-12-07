//! Incremental reads of an NGSI-v2 broker end to end: scheduled cycles that write only what changed
//! into a broker and into files, a cycle that fails or is stopped and commits nothing, the range each
//! cycle reads up to, a cursor another run holds, a cursor of each kind in one run, a temporal mirror,
//! a changed selection, and a cursor reset between two runs.
//!
//! A scheduled cycle starts at the clock's whole second, so a range's end is asserted against the
//! cycle it belongs to rather than as a fixed instant, while every start a mark gives is exact.

use crate::{
    end_to_end::{
        harness::{RunOutput, RunSchemas, RunSetup, RunStop, attempt_inputs_setup_end_to_end, attempt_setup_end_to_end},
        incremental_reads::{PM10, RivmServer, committed, pm10_high_water},
        ngsi_v2_fixtures::{TYPES, assert_written, e1_station, e2_station, e3_device, e5_alert, fixture, madrid_air_entities},
        ngsi_v2_modified_broker::{ModifiedBroker, changed, instant},
        sensorthings::SERIES_OUTPUT,
    },
    error::PipelineError,
};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_cursor_store::{reset_target::ResetTarget, store_error::StoreError};
use cassiopeia_diagnostic::code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode, run_code::RunCode};
use cassiopeia_ngsi_v2_cursor::{cursor_store::NgsiV2CursorStore, cursor_store_error::NgsiV2CursorError, position::Position};
use chrono::{DateTime, SubsecRound, Utc};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use temp_dir::TempDir;

/// Two cycles a second apart.
const TWO_CYCLES: &str = r#"{ mode: "every", value: "1s", repeat: 2 }"#;

/// The path of every upsert a destination broker answers.
const UPSERT: &str = r"^/ngsi-ld/v1/entityOperations/upsert";

/// The path of every request to a destination broker's temporal API.
const TEMPORAL: &str = r"^/ngsi-ld/v1/temporal/entities";

/// When E3 of `madrid-air` changes before the second cycle.
const E3_CHANGED: &str = "2026-12-02T10:00:20.000Z";

/// When `pm25` of the temporal mirror's E1 changes before the second cycle.
const PM25_CHANGED: &str = "2026-12-02T10:00:20.000Z";

/// The ids every entity E1 to E5 of `madrid-air` is written under, sorted.
const MADRID_AIR_IDS: [&str; 5] = [
    "urn:ngsi-ld:AirQualityObserved:Madrid-28079004",
    "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
    "urn:ngsi-ld:Alert:alert-7",
    "urn:ngsi-ld:Device:d-17",
    "urn:ngsi-ld:Device:d-18",
];

/// The flag the broker raises as it answers the first page of the run stopped between two pages.
static STOPPED_BETWEEN_PAGES: AtomicBool = AtomicBool::new(false);

/// The high-water mark the cursor `madrid-air` of `broker` holds in `cursors`, if it holds one.
fn mark(broker: &ModifiedBroker, cursors: &Path) -> Option<DateTime<Utc>> {
    broker.committed(cursors).position().map(Position::high_water)
}

/// The ids of `entities`, sorted.
fn sorted_ids(entities: &[Value]) -> Vec<&str> {
    let mut ids: Vec<&str> = entities.iter().filter_map(|entity| entity["id"].as_str()).collect();
    ids.sort_unstable();
    ids
}

/// `madrid-air` with E3's `batteryLevel` changed to 0.7 before the second cycle.
fn with_e3_changed_in_cycle_two() -> ModifiedBroker {
    let broker = ModifiedBroker::madrid_air();
    let e3 = madrid_air_entities().swap_remove(2);
    broker.hold(2, changed(e3, E3_CHANGED, "batteryLevel", json!(0.7)));
    broker
}

#[test]
fn consecutive_cycles_write_each_change_once() {
    let source = with_e3_changed_in_cycle_two();
    let destination = source.destination(UPSERT, None);
    let cursors = TempDir::new().unwrap();
    let output = destination.output("");
    let setup = RunSetup {
        output: RunOutput::Declared(&output),
        schedule: Some(TWO_CYCLES),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&RunSchemas::Permissive(&TYPES), "")
    };

    let (result, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);

    result.unwrap();
    assert_eq!(outcome.cycle_lines(), ["#00001 completed", "#00002 completed"]);
    assert_eq!(sorted_ids(&destination.sent_in(1)), MADRID_AIR_IDS);
    assert_eq!(sorted_ids(&destination.sent_in(2)), ["urn:ngsi-ld:Device:d-17"]);
    assert_eq!(source.starts(), [None, Some(instant("2026-12-02T09:58:41Z"))]);
    assert_eq!(mark(&source, cursors.path()), Some(instant(E3_CHANGED)));
}

#[test]
fn two_cycles_into_files_rewrite_only_the_file_of_what_changed() {
    let source = with_e3_changed_in_cycle_two();
    let cursors = TempDir::new().unwrap();
    let schemas = RunSchemas::Permissive(&TYPES);
    let setup = RunSetup {
        schedule: Some(TWO_CYCLES),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&schemas, "")
    };

    let (result, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);

    result.unwrap();
    let mut e3_changed = e3_device();
    e3_changed["batteryLevel"]["value"] = json!(0.7);
    assert_written(&outcome, StoreKind::DashMap, &[e1_station(), e2_station(), e3_changed, e5_alert()]);
}

#[test]
fn a_failed_cycle_commits_nothing_and_its_entities_are_sent_again() {
    let source = ModifiedBroker::madrid_air();
    let destination = source.destination(UPSERT, Some(1));
    let cursors = TempDir::new().unwrap();
    let output = destination.output("");
    let setup = RunSetup {
        output: RunOutput::Declared(&output),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&RunSchemas::Permissive(&TYPES), "")
    };

    let (failed, _) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);
    let after_failure = mark(&source, cursors.path());
    let (resumed, _) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);

    assert!(failed.is_err());
    assert_eq!(after_failure, None);
    resumed.unwrap();
    assert_eq!(sorted_ids(&destination.sent_in(2)), MADRID_AIR_IDS);
    assert_eq!(source.starts(), [None, None]);
}

#[test]
fn a_stopped_cycle_commits_nothing() {
    let source = ModifiedBroker::new(Some(&STOPPED_BETWEEN_PAGES));
    for entity in madrid_air_entities() {
        source.hold(1, entity);
    }
    let cursors = TempDir::new().unwrap();
    let schemas = RunSchemas::Permissive(&TYPES);
    let setup = RunSetup {
        cursors: Some(cursors.path()),
        stop: RunStop::raised_by(&STOPPED_BETWEEN_PAGES),
        ..RunSetup::files(&schemas, "")
    };

    let (result, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(", pageSize: 2"), &setup);

    result.unwrap();
    assert!(STOPPED_BETWEEN_PAGES.load(Ordering::SeqCst));
    assert!(
        outcome.messages.iter().any(|message| message.starts_with("Run stopped (")),
        "{:?}",
        outcome.messages
    );
    assert_eq!(outcome.errors, 0);
    assert_eq!(source.answered(), 1);
    assert_eq!(mark(&source, cursors.path()), None);
}

#[test]
fn each_scheduled_run_ends_at_its_own_start() {
    let source = ModifiedBroker::madrid_air();
    let cursors = TempDir::new().unwrap();
    let schemas = RunSchemas::Permissive(&TYPES);
    let setup = RunSetup {
        schedule: Some(TWO_CYCLES),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&schemas, "")
    };

    let (result, _) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);

    result.unwrap();
    let ends = source.ends();
    assert_eq!(ends.len(), 2);
    assert!(ends.iter().all(|end| *end == end.trunc_subsecs(0)), "{ends:?}");
    assert!(ends[0] < ends[1], "{ends:?}");
}

#[test]
fn a_cursor_in_use_stops_a_second_run_before_any_request() {
    let source = ModifiedBroker::madrid_air();
    let cursors = TempDir::new().unwrap();
    let held = source.open_cursor(cursors.path());
    let schemas = RunSchemas::Permissive(&TYPES);
    let setup = RunSetup {
        cursors: Some(cursors.path()),
        ..RunSetup::files(&schemas, "")
    };

    let (result, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);

    let error = result.unwrap_err();
    assert!(
        matches!(&error, PipelineError::NgsiV2Cursor(NgsiV2CursorError::Store(StoreError::InUse { cursor })) if cursor.as_str() == "madrid-air"),
        "{error:?}"
    );
    assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Run(RunCode::CursorUnusable));
    assert_eq!(source.answered(), 0);
    assert_eq!(outcome.entities, Vec::<Value>::new());
    drop(held);
}

#[test]
fn a_sensorthings_and_an_ngsi_v2_cursor_commit_in_one_cycle() {
    let broker = ModifiedBroker::madrid_air();
    let server = RivmServer::new(None);
    server.hold(PM10, 1, 1, "06:00", 30.0);
    let cursors = TempDir::new().unwrap();
    let schemas = RunSchemas::Permissive(&TYPES);
    let setup = RunSetup {
        cursors: Some(cursors.path()),
        ..RunSetup::files(&schemas, SERIES_OUTPUT)
    };
    let declared = [server.declared(), broker.declared(r#", types: ["AirQualityObserved"]"#)];

    let (result, _) = attempt_inputs_setup_end_to_end(StoreKind::DashMap, &declared, &setup);

    result.unwrap();
    assert_eq!(pm10_high_water(&committed(&server, cursors.path())), Some(instant("2026-11-12T06:00:00Z")));
    assert_eq!(mark(&broker, cursors.path()), Some(instant("2026-12-02T09:59:41.512Z")));
}

/// E1 as a temporal mirror's test reads it: two attributes alone, `pm10` last modified at
/// `pm10_modified` and `pm25` holding `pm25` and last modified at `pm25_modified`, which is when E1
/// was last modified too.
fn e1_with_two_readings(pm10_modified: &str, pm25: f64, pm25_modified: &str) -> Value {
    let reading =
        |value: Value, modified: &str| json!({"type": "Number", "value": value, "metadata": {"dateModified": {"type": "DateTime", "value": modified}}});
    json!({
        "id": "Madrid-28079004",
        "type": "AirQualityObserved",
        "servicePath": {"type": "Text", "value": "/Madrid/Stations", "metadata": {}},
        "dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z", "metadata": {}},
        "dateModified": {"type": "DateTime", "value": pm25_modified, "metadata": {}},
        "pm10": reading(json!(20), pm10_modified),
        "pm25": reading(json!(pm25), pm25_modified),
    })
}

/// The `observedAt` of every instance of the attribute `name` among `entities`.
fn observed(entities: &[Value], name: &str) -> Vec<String> {
    entities
        .iter()
        .flat_map(|entity| entity[name].as_array().cloned().unwrap_or_default())
        .map(|instance| instance["observedAt"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_temporal_mirror_stamps_each_attribute_with_its_own_time() {
    let source = ModifiedBroker::new(None);
    source.hold(1, e1_with_two_readings("2026-12-02T09:30:00.000Z", 12.0, "2026-12-02T09:59:41.512Z"));
    source.hold(2, e1_with_two_readings("2026-12-02T09:30:00.000Z", 14.0, PM25_CHANGED));
    let destination = source.destination(TEMPORAL, None);
    let cursors = TempDir::new().unwrap();
    let output = destination.output(r#", operation: "temporal", temporal: { representation: "series" }"#);
    let mapping = format!(
        r#"[{{ collection: "AirQualityObserved", mapping: "{}" }}]"#,
        fixture("air-quality-modified.json5").display()
    );
    let setup = RunSetup {
        output: RunOutput::Declared(&output),
        schedule: Some(TWO_CYCLES),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&RunSchemas::Permissive(&TYPES), "")
    };

    let (result, _) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared_with("", &mapping), &setup);

    result.unwrap();
    let (first, second) = (destination.sent_in(1), destination.sent_in(2));
    assert_eq!(observed(&first, "pm10"), ["2026-12-02T09:30:00Z"]);
    assert_eq!(observed(&first, "pm25"), ["2026-12-02T09:59:41.512Z"]);
    assert_eq!(observed(&second, "pm10"), ["2026-12-02T09:30:00Z"]);
    assert_eq!(observed(&second, "pm25"), ["2026-12-02T10:00:20Z"]);
}

#[test]
fn a_changed_selection_reads_every_entity_it_selects_once_with_one_warning() {
    let source = ModifiedBroker::madrid_air();
    let destination = source.destination(UPSERT, None);
    let cursors = TempDir::new().unwrap();
    let output = destination.output("");
    let first_run = RunSetup {
        output: RunOutput::Declared(&output),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&RunSchemas::Permissive(&TYPES), "")
    };
    let second_run = RunSetup {
        output: RunOutput::Declared(&output),
        schedule: Some(TWO_CYCLES),
        cursors: Some(cursors.path()),
        ..RunSetup::files(&RunSchemas::Permissive(&TYPES), "")
    };

    let (devices, _) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(r#", types: ["Device"]"#), &first_run);
    let (widened, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(r#", types: ["Device", "Alert"]"#), &second_run);

    devices.unwrap();
    widened.unwrap();
    assert_eq!(sorted_ids(&destination.sent_in(1)), ["urn:ngsi-ld:Device:d-17", "urn:ngsi-ld:Device:d-18"]);
    assert_eq!(
        sorted_ids(&destination.sent_in(2)),
        ["urn:ngsi-ld:Alert:alert-7", "urn:ngsi-ld:Device:d-17", "urn:ngsi-ld:Device:d-18"]
    );
    assert_eq!(destination.sent_in(3), Vec::<Value>::new());
    let changed = outcome.coded(DiagnosticCode::Collect(CollectCode::CursorSelectionChanged));
    assert_eq!(changed.len(), 1, "{:?}", outcome.diagnostics);
    assert!(
        changed[0].headline.starts_with("Cursor 'madrid-air' recorded another selection"),
        "{}",
        changed[0].headline
    );
    assert_eq!(
        source.types(),
        [Some("Device".to_owned()), Some("Device,Alert".to_owned()), Some("Device,Alert".to_owned())]
    );
    assert_eq!(source.starts(), [None, None, Some(instant("2026-12-02T08:59:00Z"))]);
}

#[test]
fn a_reset_cursor_is_read_from_a_lookback_behind_its_new_mark() {
    let source = ModifiedBroker::madrid_air();
    let cursors = TempDir::new().unwrap();
    let schemas = RunSchemas::Permissive(&TYPES);
    let setup = RunSetup {
        cursors: Some(cursors.path()),
        ..RunSetup::files(&schemas, "")
    };

    let (first, _) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);
    NgsiV2CursorStore::open_existing(cursors.path(), "madrid-air".parse().unwrap())
        .unwrap()
        .reset(ResetTarget::HighWater(instant("2026-12-02T09:00:00Z")))
        .unwrap();
    let (reset, outcome) = attempt_setup_end_to_end(StoreKind::DashMap, &source.declared(""), &setup);

    first.unwrap();
    reset.unwrap();
    assert_eq!(source.starts(), [None, Some(instant("2026-12-02T08:59:00Z"))]);
    let second = &source.requests()[1];
    let q = second.split(['?', '&']).find(|parameter| parameter.starts_with("q="));
    assert!(q.is_some_and(|q| q.starts_with("q=dateModified%3E%3D2026-12-02T08:59:00Z%3B")), "{second}");
    assert!(
        outcome.coded(DiagnosticCode::Collect(CollectCode::CursorSelectionChanged)).is_empty(),
        "{:?}",
        outcome.diagnostics
    );
}
