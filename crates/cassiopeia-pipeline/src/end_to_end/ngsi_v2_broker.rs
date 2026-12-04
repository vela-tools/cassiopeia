//! An NGSI-v2 broker read end to end: one cycle from a broker the test serves to a file output, whose
//! entities are those the same entities give when they are read from a snapshot file, and a broker
//! the read cannot use, which fails the input.

use crate::{
    end_to_end::{
        harness::{RunSchemas, STORES, attempt_declared_end_to_end},
        mapping_v5_values::assert_silent,
        ngsi_v2_fixtures::{EVERY_TYPE, TYPES, assert_madrid_air, fixture, mappings},
    },
    error::PipelineError,
};
use cassiopeia_collector::error::CollectorError;
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode, ingest_code::IngestCode};
use mockito::ServerGuard;
use pretty_assertions::assert_eq;
use serde_json::Value;
use std::{fs, path::PathBuf};

/// The path and query of the first request of a read with the default page size, of the types the
/// input's mappings route, in the order they name them.
const FIRST_PAGE: &str = "/v2/entities?type=AirQualityObserved,Device,Alert&attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*&orderBy=dateCreated,id,type&limit=1000&options=skipForwarding";

/// The entities E1 to E5 of `madrid-air-current.jsonl`, as a broker serves them.
fn madrid_air_entities() -> Vec<Value> {
    let snapshot = fs::read_to_string(fixture("madrid-air-current.jsonl")).unwrap();
    snapshot
        .lines()
        .skip(1)
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["entity"].take())
        .collect()
}

/// The entities E1 to E5 of `madrid-air-current.jsonl`, as one page a broker answers with.
fn madrid_air_page() -> String {
    Value::Array(madrid_air_entities()).to_string()
}

/// The manifest input that reads the entity types the mapping fixtures route, of the tenant
/// `smartcity` of the broker `server` serves, routing each type to its mapping fixture.
fn broker_input(server: &ServerGuard) -> String {
    format!(
        r#"{{ source: "{}/v2", format: "ngsi-v2", ngsiV2: {{ tenant: "smartcity" }}, mappings: {} }}"#,
        server.url(),
        mappings(&EVERY_TYPE)
    )
}

#[test]
fn a_read_of_a_broker_writes_the_entities_its_snapshot_file_gives() {
    for store in STORES {
        let mut server = mockito::Server::new();
        let page = server
            .mock("GET", FIRST_PAGE)
            .match_header("fiware-service", "smartcity")
            .with_body(madrid_air_page())
            .expect(1)
            .create();

        let (result, outcome) = attempt_declared_end_to_end(store, &broker_input(&server), &RunSchemas::Permissive(&TYPES), "");

        result.unwrap();
        page.assert();
        assert_madrid_air(&outcome, store);
        assert_silent(&outcome);
    }
}

#[test]
fn a_read_of_a_broker_whose_cycle_completed_leaves_no_snapshot_behind() {
    let mut server = mockito::Server::new();
    server.mock("GET", FIRST_PAGE).with_body(madrid_air_page()).expect(1).create();

    let (result, outcome) = attempt_declared_end_to_end(StoreKind::DashMap, &broker_input(&server), &RunSchemas::Permissive(&TYPES), "");

    result.unwrap();
    assert_eq!(outcome.temporary_files_read, [["input-0.jsonl"]]);
    assert_eq!(outcome.temporary_entries_after_cycles, [Vec::<PathBuf>::new()]);
    assert_eq!(outcome.temporary_entries_after_run, Vec::<PathBuf>::new());
}

#[test]
fn a_broker_older_than_the_reader_needs_fails_the_input_as_unavailable() {
    let mut server = mockito::Server::new();
    server
        .mock("GET", FIRST_PAGE)
        .with_status(400)
        .with_body(r#"{"error":"BadRequest","description":"Invalid value for URI param /options/"}"#)
        .expect(1)
        .create();

    let (result, outcome) = attempt_declared_end_to_end(StoreKind::DashMap, &broker_input(&server), &RunSchemas::Permissive(&TYPES), "");

    let error = result.unwrap_err();
    assert!(
        matches!(&error, PipelineError::Collector(CollectorError::SkipForwardingUnknown { .. })),
        "{error:?}"
    );
    assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Ingest(IngestCode::SourceUnavailable));
    assert!(error.to_string().contains("older than Orion 3.1.0"), "{error}");
    assert_eq!(outcome.temporary_entries_after_run, Vec::<PathBuf>::new());
}

#[test]
fn entities_served_without_a_creation_time_are_written_and_counted_once_among_the_runs_warnings() {
    let mut server = mockito::Server::new();
    let mut entities = madrid_air_entities();
    for entity in &mut entities[2..4] {
        entity.as_object_mut().unwrap().remove("dateCreated");
    }
    server.mock("GET", FIRST_PAGE).with_body(Value::Array(entities).to_string()).expect(1).create();

    let (result, outcome) = attempt_declared_end_to_end(StoreKind::DashMap, &broker_input(&server), &RunSchemas::Permissive(&TYPES), "");

    result.unwrap();
    assert_madrid_air(&outcome, StoreKind::DashMap);
    let reported = outcome.coded(DiagnosticCode::Collect(CollectCode::EntitiesUndated));
    assert_eq!(reported.len(), 1, "{:?}", outcome.diagnostics);
    assert!(
        reported[0]
            .headline
            .contains("served 2 entities without the builtin `dateCreated`, or with a user's attribute of that name in its place"),
        "{}",
        reported[0].headline
    );
    assert!(
        reported[0].headline.ends_with(": `d-17` of type `Device` in `/Madrid/Devices`, and 1 more"),
        "{}",
        reported[0].headline
    );
    assert_eq!(outcome.codes().len(), 1, "{:?}", outcome.diagnostics);
    assert_eq!(outcome.warnings, 1);
}
