//! A response body larger than an input's `maxBodySize` fails that input under
//! `collect-body-too-large`, while every other input of its cycle is read as it is when any input
//! fails, and a scheduled run asks the source again in its next cycle.

use crate::{
    end_to_end::{
        harness::{RunOutcome, RunSchemas, RunSetup, RunStop, attempt_inputs_setup_end_to_end, entity_ids},
        station_mappings::STATION_NAME,
    },
    error::PipelineError,
};
use cassiopeia_collector::{error::CollectorError, oversize::Oversize};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode, run_code::RunCode};
use mockito::ServerGuard;
use pretty_assertions::assert_eq;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use temp_dir::TempDir;

/// The flag the harness raises once the scheduled test's second cycle has ended: the harness counts
/// the cycles that get past reading their inputs, and the first fails while reading.
static STOPPED_AFTER_SECOND_CYCLE: AtomicBool = AtomicBool::new(false);

/// The CSV document every input reads that is not too large: two stations, 32 bytes.
const STATIONS: &str = "id,name\nS1,Centrum\nS2,Haven\n";

/// The entities the stations are written as.
const STATION_IDS: [&str; 2] = ["urn:ngsi-ld:Station:S1", "urn:ngsi-ld:Station:S2"];

/// The schemas the stations validate against.
const SCHEMAS: RunSchemas<'static> = RunSchemas::Permissive(&["Station"]);

/// A CSV document of the stations padded to 1025 bytes, one byte past `1KiB`.
fn oversized_stations() -> String {
    format!("{STATIONS:<1025}")
}

/// The manifest input that reads the mock server `server`'s `path` with the mapping at `mapping`,
/// with `extra` members beside them.
fn declared(server: &ServerGuard, path: &str, mapping: &Path, extra: &str) -> String {
    format!(r#"{{ source: "{}{path}", mapping: "{}"{extra} }}"#, server.url(), mapping.display())
}

/// The station mapping, written into `directory`.
fn station_mapping(directory: &TempDir) -> PathBuf {
    let mapping = directory.path().join("stations.json5");
    fs::write(&mapping, STATION_NAME).unwrap();
    mapping
}

/// The failure of a body too large `error` is, with the URL it names.
fn too_large_url(error: &PipelineError) -> String {
    let PipelineError::Collector(CollectorError::BodyTooLarge {
        url,
        oversize: Oversize::Declared(1025),
        ..
    }) = error
    else {
        panic!("expected a body too large, not {error:?}");
    };
    url.to_string()
}

/// The one cycle `outcome` reports failed.
fn failed_cycle(outcome: &RunOutcome) -> (String, Vec<String>) {
    let failed = outcome.coded(DiagnosticCode::Run(RunCode::CycleFailed));
    let [failed] = failed.as_slice() else {
        panic!("one cycle failed, so one failure is reported: {:?}", outcome.diagnostics);
    };
    (failed.headline.clone(), failed.causes.clone())
}

#[test]
fn of_two_inputs_the_first_answered_past_its_maximum_fails_the_cycle_once_the_second_is_read() {
    let mut server = mockito::Server::new();
    let first = server.mock("GET", "/north.csv").with_body(oversized_stations()).expect(1).create();
    let second = server.mock("GET", "/south.csv").with_body(STATIONS).expect(1).create();
    let directory = TempDir::new().unwrap();
    let mapping = station_mapping(&directory);
    let inputs = [
        declared(&server, "/north.csv", &mapping, r#", maxBodySize: "1KiB""#),
        declared(&server, "/south.csv", &mapping, ""),
    ];

    let (result, outcome) = attempt_inputs_setup_end_to_end(StoreKind::DashMap, &inputs, &RunSetup::files(&SCHEMAS, ""));

    let error = result.unwrap_err();
    first.assert();
    second.assert();
    assert_eq!(too_large_url(&error), format!("{}/north.csv", server.url()));
    assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Collect(CollectCode::BodyTooLarge));
    assert!(outcome.entities.is_empty(), "{:?}", outcome.entities);
}

#[test]
fn a_scheduled_source_answered_past_its_maximum_fails_its_cycle_and_is_read_in_the_next() {
    let mut server = mockito::Server::new();
    let oversized = server.mock("GET", "/stations.csv").with_body(oversized_stations()).expect(1).create();
    let whole = server.mock("GET", "/stations.csv").with_body(STATIONS).expect(1).create();
    let directory = TempDir::new().unwrap();
    let mapping = station_mapping(&directory);
    let inputs = [declared(&server, "/stations.csv", &mapping, r#", maxBodySize: "1KiB""#)];
    let setup = RunSetup {
        schedule: Some(r#"{ mode: "every", value: "1s" }"#),
        on_failure: Some(r#""continue""#),
        stop: RunStop::after_cycles(&STOPPED_AFTER_SECOND_CYCLE, 1),
        ..RunSetup::files(&SCHEMAS, "")
    };

    let (result, outcome) = attempt_inputs_setup_end_to_end(StoreKind::DashMap, &inputs, &setup);

    let error = result.unwrap_err();
    oversized.assert();
    whole.assert();
    assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Collect(CollectCode::BodyTooLarge));
    let (headline, causes) = failed_cycle(&outcome);
    assert!(headline.ends_with("#00001 failed"), "{headline}");
    assert!(
        causes
            .iter()
            .any(|cause| cause.contains("stations.csv' is larger than the 1KiB an input may read")),
        "{causes:?}"
    );
    assert_eq!(entity_ids(&outcome), STATION_IDS);
}
