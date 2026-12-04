//! An NGSI-v2 broker read end to end: one cycle from a broker the test serves to a file output, whose
//! entities are those the same entities give when they are read from a snapshot file, a broker older
//! than Orion 3.1.0, asked for its registrations in every cycle, a broker the read cannot use, which
//! fails the input, and a read a limit stops, whose cycle carries on with what it read.

use crate::{
    end_to_end::{
        harness::{RunSchemas, STORES, attempt_declared_end_to_end, attempt_scheduled_end_to_end},
        mapping_v5_values::assert_silent,
        ngsi_v2_fixtures::{EVERY_TYPE, TYPES, assert_madrid_air, assert_written, e1_station, e2_station, e3_device, fixture, mappings},
    },
    error::PipelineError,
};
use cassiopeia_collector::error::CollectorError;
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode, ingest_code::IngestCode};
use mockito::{Matcher, Mock, ServerGuard};
use pretty_assertions::assert_eq;
use serde_json::Value;
use std::{fs, path::PathBuf, sync::Mutex};

/// The path and query of the request for a page of at most `limit` entities of the types the input's
/// mappings route, in the order they name them, seeking from `seek` when it is given.
fn page_request(seek: Option<&str>, limit: u16) -> String {
    let q = match seek {
        Some(from) => format!("q=dateCreated%3E%3D{from}&"),
        None => String::new(),
    };
    format!(
        "/v2/entities?type=AirQualityObserved,Device,Alert&{q}attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*&orderBy=dateCreated,id,type&limit={limit}&options=skipForwarding"
    )
}

/// The path and query of the first request of a read with the default page size.
fn first_page() -> String {
    page_request(None, 1000)
}

/// The path and query of the request that asks a broker for its registrations.
const REGISTRATIONS: &str = "/v2/registrations?limit=1";

/// The fixture `name`, as a broker answers with it.
fn answer(name: &str) -> String {
    fs::read_to_string(fixture(name)).unwrap()
}

/// [`first_page`] as a read of a broker without registrations sends it: without the option.
fn first_page_without_the_option() -> String {
    first_page().strip_suffix("&options=skipForwarding").unwrap().to_owned()
}

/// Answers [`first_page`] `times` times as a broker older than Orion 3.1.0 does: with `400`, as a
/// request that sends `options=skipForwarding`.
fn refuses_the_option(server: &mut ServerGuard, times: usize) -> Mock {
    server
        .mock("GET", first_page().as_str())
        .with_status(400)
        .with_body(answer("skip-forwarding-refused.json"))
        .expect(times)
        .create()
}

/// Answers the registrations request of the tenant `smartcity`, sent without `Fiware-ServicePath`,
/// with each of `lists` in turn, once each.
fn lists_registrations(server: &mut ServerGuard, lists: Vec<String>) -> Mock {
    let times = lists.len();
    let lists = Mutex::new(lists.into_iter());
    server
        .mock("GET", REGISTRATIONS)
        .match_header("fiware-service", "smartcity")
        .match_header("fiware-servicepath", Matcher::Missing)
        .with_body_from_request(move |_| lists.lock().unwrap().next().unwrap_or_default().into_bytes())
        .expect(times)
        .create()
}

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
    broker_input_reading(server, "")
}

/// The manifest input of [`broker_input`], whose `ngsiV2` settings add `settings`, each member
/// preceded by a comma.
fn broker_input_reading(server: &ServerGuard, settings: &str) -> String {
    format!(
        r#"{{ source: "{}/v2", format: "ngsi-v2", ngsiV2: {{ tenant: "smartcity"{settings} }}, mappings: {} }}"#,
        server.url(),
        mappings(&EVERY_TYPE)
    )
}

#[test]
fn a_read_of_a_broker_writes_the_entities_its_snapshot_file_gives() {
    for store in STORES {
        let mut server = mockito::Server::new();
        let page = server
            .mock("GET", first_page().as_str())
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
    server.mock("GET", first_page().as_str()).with_body(madrid_air_page()).expect(1).create();

    let (result, outcome) = attempt_declared_end_to_end(StoreKind::DashMap, &broker_input(&server), &RunSchemas::Permissive(&TYPES), "");

    result.unwrap();
    assert_eq!(outcome.temporary_files_read, [["input-0.jsonl"]]);
    assert_eq!(outcome.temporary_entries_after_cycles, [Vec::<PathBuf>::new()]);
    assert_eq!(outcome.temporary_entries_after_run, Vec::<PathBuf>::new());
}

#[test]
fn a_broker_that_refuses_the_option_and_holds_a_registration_fails_the_input_as_unavailable() {
    let mut server = mockito::Server::new();
    let refused = refuses_the_option(&mut server, 1);
    let registrations = lists_registrations(&mut server, vec![answer("one-registration.json")]);

    let (result, outcome) = attempt_declared_end_to_end(StoreKind::DashMap, &broker_input(&server), &RunSchemas::Permissive(&TYPES), "");

    let error = result.unwrap_err();
    refused.assert();
    registrations.assert();
    assert!(matches!(&error, PipelineError::Collector(CollectorError::BrokerForwards { .. })), "{error:?}");
    assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Ingest(IngestCode::SourceUnavailable));
    assert!(error.to_string().contains("Orion 3.1.0"), "{error}");
    assert_eq!(outcome.entities, Vec::<Value>::new());
    assert_eq!(outcome.temporary_entries_after_run, Vec::<PathBuf>::new());
}

#[test]
fn the_check_is_made_in_every_cycle() {
    let mut server = mockito::Server::new();
    let refused = refuses_the_option(&mut server, 2);
    // The registrations are listed before and after the read of the first cycle, and a registration
    // made between the two cycles is listed before the read of the second.
    let registrations = lists_registrations(&mut server, vec![String::from("[]"), String::from("[]"), answer("one-registration.json")]);
    let page = server
        .mock("GET", first_page_without_the_option().as_str())
        .with_body(madrid_air_page())
        .expect(1)
        .create();

    let (result, outcome) = attempt_scheduled_end_to_end(
        StoreKind::DashMap,
        &broker_input(&server),
        &RunSchemas::Permissive(&TYPES),
        "",
        r#"{ mode: "every", value: "1s", repeat: 2 }"#,
    );

    let error = result.unwrap_err();
    refused.assert();
    registrations.assert();
    page.assert();
    assert!(matches!(&error, PipelineError::Collector(CollectorError::BrokerForwards { .. })), "{error:?}");
    assert_eq!(DiagnosticCode::from(&error), DiagnosticCode::Ingest(IngestCode::SourceUnavailable));
    // The second cycle read no page, so the entities written are those the first cycle wrote.
    assert_eq!(outcome.cycle_lines(), ["#00001 completed"]);
    assert_madrid_air(&outcome, StoreKind::DashMap);
    assert_eq!(outcome.temporary_entries_after_run, Vec::<PathBuf>::new());
}

#[test]
fn entities_served_without_a_creation_time_are_written_and_counted_once_among_the_runs_warnings() {
    let mut server = mockito::Server::new();
    let mut entities = madrid_air_entities();
    for entity in &mut entities[2..4] {
        entity.as_object_mut().unwrap().remove("dateCreated");
    }
    server
        .mock("GET", first_page().as_str())
        .with_body(Value::Array(entities).to_string())
        .expect(1)
        .create();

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

#[test]
fn a_read_stopped_by_its_page_limit_completes_its_cycle_with_what_it_read_and_one_warning() {
    let mut server = mockito::Server::new();
    let entities = madrid_air_entities();
    let [e2_created, e3_created] = [&entities[1], &entities[2]].map(|entity| entity["dateCreated"]["value"].as_str().unwrap());
    let pages = [
        server
            .mock("GET", page_request(None, 2).as_str())
            .with_body(Value::Array(entities[..2].to_vec()).to_string())
            .expect(1)
            .create(),
        server
            .mock("GET", page_request(Some(e2_created), 2).as_str())
            .with_body(Value::Array(entities[1..3].to_vec()).to_string())
            .expect(1)
            .create(),
    ];

    let (result, outcome) = attempt_scheduled_end_to_end(
        StoreKind::DashMap,
        &broker_input_reading(&server, ", pageSize: 2, limits: { pages: 2 }"),
        &RunSchemas::Permissive(&TYPES),
        "",
        r#"{ mode: "every", value: "1s", repeat: 1 }"#,
    );

    result.unwrap();
    pages.iter().for_each(Mock::assert);
    assert_eq!(outcome.cycle_lines(), ["#00001 completed"]);
    assert_written(&outcome, StoreKind::DashMap, &[e1_station(), e2_station(), e3_device()]);
    let reported = outcome.coded(DiagnosticCode::Collect(CollectCode::LimitReached));
    assert_eq!(reported.len(), 1, "{:?}", outcome.diagnostics);
    let not_made = format!("the request `{}{}` was not made", server.url(), page_request(Some(e3_created), 2));
    assert!(
        reported[0].headline.contains("`limits.pages: 2` stopped the read") && reported[0].headline.ends_with(&not_made),
        "{}",
        reported[0].headline
    );
    assert_eq!(outcome.codes().len(), 1, "{:?}", outcome.diagnostics);
    assert_eq!(outcome.warnings, 1);
}
