//! Reads of a broker older than Orion 3.1.0, which refuses `options=skipForwarding`: asked for its
//! registrations before the read's first page and after its last, read without the option while it
//! holds none, and refused once it holds one or cannot list them.

use crate::{
    collection_end::CollectionEnd,
    error::CollectorError,
    ngsi_v2::test_collection::{
        MockBroker,
        NO_REGISTRATION,
        ONE_REGISTRATION,
        OPTION_REFUSED,
        REGISTRATIONS,
        T0,
        T1,
        collect,
        collector,
        created_at,
        entities_request,
        five_seeks,
        ids,
        madrid_air,
        plain_collector,
        serve_five_seeks,
        without_the_option,
        written,
    },
    test_collection::{RUNNING, collect_to_end, rendered},
};
use cassiopeia_common::request_header::{RequestHeader, RequestHeaders};
use cassiopeia_ir::payload::FilePayload;
use cassiopeia_ngsi_v2::snapshot::entity_line::EntityLine;
use mockito::Matcher;
use pretty_assertions::assert_eq;
use serde_json::json;
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
};

/// When E1 and E2 of a broker older than Orion 2.5.0 were created, in whole seconds.
const WHOLE_SECOND: &str = "2026-11-02T08:00:00.00Z";

/// The requests of [`five_seeks`], each without the option, as a read of a broker without
/// registrations makes them.
fn five_seeks_without_the_option() -> Vec<String> {
    five_seeks().iter().map(|request| without_the_option(request)).collect()
}

/// Every request of a read of a broker that refuses the option, in order: `refused`, the first
/// request with the option; the registrations request; the requests `read` makes without the option;
/// and the registrations request again.
fn checked_read(refused: &str, read: &[String]) -> Vec<String> {
    [
        vec![refused.to_owned(), REGISTRATIONS.to_owned()],
        read.to_vec(),
        vec![REGISTRATIONS.to_owned()],
    ]
    .concat()
}

/// Collects from a broker that refuses the option and answers its registrations request with each
/// of `answers` in turn, and asserts that the input fails as `RegistrationsUnlisted`, naming the
/// request, `options=skipForwarding`, Orion 1.13.0 and `named`, after one registrations request per
/// answer and nothing else, with nothing written.
fn assert_unlisted(answers: &[(usize, &str)], named: &str) {
    let mut broker = MockBroker::new();
    let refused = entities_request(None, 0, 1000);
    broker.refuses_the_option(&refused);
    let registrations = broker.answers_registrations(answers);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, "{}"));

    let error = result.unwrap_err();
    registrations.assert();
    let check = format!("{}{REGISTRATIONS}", broker.server().url());
    assert!(
        matches!(&error, CollectorError::RegistrationsUnlisted { url, .. } if url.as_str() == check),
        "{named}: {error:?}"
    );
    let message = rendered(&error);
    for expected in ["`options=skipForwarding`", "Orion 1.13.0", named] {
        assert!(message.contains(expected), "{expected}: {message}");
    }
    assert_eq!(
        broker.requests(),
        [vec![refused], vec![REGISTRATIONS.to_owned(); answers.len()]].concat(),
        "{named}"
    );
    assert_eq!(payloads.len(), 0, "{named}");
}

#[test]
fn a_broker_without_registrations_is_read_without_the_option() {
    let mut broker = MockBroker::new();
    let refused = entities_request(None, 0, 2);
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations(&[NO_REGISTRATION, NO_REGISTRATION]);
    serve_five_seeks(&mut broker, &five_seeks_without_the_option());

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    let findings = result.unwrap();
    registrations.assert();
    assert_eq!(broker.requests(), checked_read(&refused, &five_seeks_without_the_option()));
    assert_eq!(written(payloads), madrid_air());
    assert_eq!(findings.entities_undated(), None);
    assert_eq!(findings.service_paths_unreported(), None);
}

#[test]
fn a_registration_found_after_the_last_page_fails_the_read() {
    let mut broker = MockBroker::new();
    let refused = entities_request(None, 0, 2);
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations(&[NO_REGISTRATION, ONE_REGISTRATION]);
    serve_five_seeks(&mut broker, &five_seeks_without_the_option());

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    let error = result.unwrap_err();
    registrations.assert();
    let check = format!("{}{REGISTRATIONS}", broker.server().url());
    assert!(matches!(&error, CollectorError::BrokerForwards { url } if url.as_str() == check), "{error:?}");
    assert_eq!(broker.requests(), checked_read(&refused, &five_seeks_without_the_option()));
    assert_eq!(payloads.len(), 0);
}

#[test]
fn a_broker_with_a_registration_is_refused() {
    let mut broker = MockBroker::new();
    let refused = entities_request(None, 0, 1000);
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations(&[ONE_REGISTRATION]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, "{}"));

    let error = result.unwrap_err();
    registrations.assert();
    let check = format!("{}{REGISTRATIONS}", broker.server().url());
    assert!(matches!(&error, CollectorError::BrokerForwards { url } if url.as_str() == check), "{error:?}");
    let message = error.to_string();
    for named in ["`options=skipForwarding`", "Orion 3.1.0", "registration of a context provider", check.as_str()] {
        assert!(message.contains(named), "{named}: {message}");
    }
    assert_eq!(broker.requests(), [refused, REGISTRATIONS.to_owned()]);
    assert_eq!(payloads.len(), 0);
}

#[test]
fn a_broker_that_cannot_list_its_registrations_fails_naming_the_status_and_orion_1_13_0() {
    for status in [404, 405, 403] {
        assert_unlisted(&[(status, "")], &format!("answered {status}"));
    }
}

#[test]
fn a_broker_without_a_registrations_resource_fails_as_one_that_cannot_list_them() {
    // Orion 1.12.0, which has no `/v2/registrations`, answers the request so.
    assert_unlisted(
        &[(400, r#"{"error":"BadRequest","description":"service not found"}"#)],
        "answered 400 Bad Request",
    );
}

#[test]
fn a_registrations_request_that_keeps_failing_is_unlisted_once_its_attempts_are_spent() {
    assert_unlisted(&[(503, ""), (503, ""), (503, "")], "answered 503 Service Unavailable");
}

#[test]
fn a_list_of_registrations_that_is_no_json_fails_naming_what_it_is() {
    assert_unlisted(
        &[(200, "<html><body>Sign in</body></html>")],
        "answered with no list of registrations / the list of registrations is no JSON / ",
    );
}

#[test]
fn a_check_after_the_last_page_that_fails_fails_as_any_request_of_the_read() {
    let mut broker = MockBroker::new();
    let refused = entities_request(None, 0, 2);
    broker.refuses_the_option(&refused);
    let registrations = broker.answers_registrations(&[(200, NO_REGISTRATION), (404, "")]);
    serve_five_seeks(&mut broker, &five_seeks_without_the_option());

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    let error = result.unwrap_err();
    registrations.assert();
    let check = format!("{}{REGISTRATIONS}", broker.server().url());
    assert!(
        matches!(&error, CollectorError::HttpStatus { url, status, .. } if status.as_u16() == 404 && url.to_string() == check),
        "{error:?}"
    );
    assert_eq!(broker.requests(), checked_read(&refused, &five_seeks_without_the_option()));
    assert_eq!(payloads.len(), 0);
}

#[test]
fn the_registrations_request_carries_the_tenant_and_no_service_path() {
    let mut broker = MockBroker::requiring(vec![
        ("fiware-service", Matcher::Exact("smartcity".to_owned())),
        ("fiware-servicepath", Matcher::Exact("/Madrid/#,/Lisbon".to_owned())),
        ("x-auth-token", Matcher::Exact("t".to_owned())),
    ]);
    let refused = entities_request(None, 0, 2);
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations_carrying(
        vec![
            ("fiware-service", Matcher::Exact("smartcity".to_owned())),
            ("x-auth-token", Matcher::Exact("t".to_owned())),
        ],
        &[NO_REGISTRATION, NO_REGISTRATION],
    );
    serve_five_seeks(&mut broker, &five_seeks_without_the_option());
    let headers = RequestHeaders::new(vec![RequestHeader::new("X-Auth-Token", "t").unwrap()]);

    let (result, _payloads, _scratch) = collect(collector(
        &broker,
        r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#", "/Lisbon"], "pageSize": 2}"#,
        headers,
        &RUNNING,
    ));

    result.unwrap();
    registrations.assert();
    assert_eq!(broker.requests(), checked_read(&refused, &five_seeks_without_the_option()));
}

#[test]
fn a_broker_that_knows_the_option_is_not_asked() {
    let mut broker = MockBroker::new();
    serve_five_seeks(&mut broker, &five_seeks());
    let registrations = broker.asks_no_registrations();

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    result.unwrap();
    registrations.assert();
    assert_eq!(broker.requests(), five_seeks());
    assert_eq!(written(payloads), madrid_air());
}

#[test]
fn a_refusal_of_the_option_after_the_first_page_fails_as_a_bad_request() {
    let mut broker = MockBroker::new();
    let [e1, e2, ..] = madrid_air();
    let first = entities_request(None, 0, 2);
    let second = entities_request(Some(T1), 0, 2);
    broker.serves(&first, &[e1, e2]);
    broker.refuses_the_option(&second);
    let registrations = broker.asks_no_registrations();

    let (result, _payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    let error = result.unwrap_err();
    registrations.assert();
    let url = format!("{}{second}", broker.server().url());
    assert!(
        matches!(&error, CollectorError::HttpStatus { url: refused, status, .. } if status.as_u16() == 400 && refused.to_string() == url),
        "{error:?}"
    );
    assert_eq!(broker.requests(), [first, second]);
}

#[test]
fn whole_second_times_are_paged_inside_their_instant() {
    let mut broker = MockBroker::new();
    let [e1, e2] = ["E1", "E2"].map(|id| created_at(id, WHOLE_SECOND));
    let e3 = created_at("E3", "2026-11-02T08:00:01.00Z");
    let refused = entities_request(None, 0, 2);
    let read = [
        entities_request(None, 0, 2),
        entities_request(Some(WHOLE_SECOND), 0, 2),
        entities_request(Some(WHOLE_SECOND), 2, 2),
    ]
    .map(|request| without_the_option(&request));
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations(&[NO_REGISTRATION, NO_REGISTRATION]);
    broker.serves(&read[0], &[e1.clone(), e2.clone()]);
    broker.serves(&read[1], &[e1, e2]);
    broker.serves(&read[2], &[e3]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    result.unwrap();
    registrations.assert();
    assert!(read[1].contains("?q=dateCreated%3E%3D2026-11-02T08:00:00.00Z&attrs="), "{}", read[1]);
    assert_eq!(broker.requests(), checked_read(&refused, &read));
    assert_eq!(ids(&written(payloads)), ["E1", "E2", "E3"]);
}

#[test]
fn a_builtin_served_after_a_users_attribute_of_its_name_is_the_one_read() {
    let mut broker = MockBroker::new();
    // An Orion older than 2.0.0 serves the user's attribute `dateCreated`, and the builtin of that
    // name after it, under one key.
    let e1 = format!(
        r#"[{{"id":"E1","type":"T","servicePath":{{"type":"Text","value":"/A","metadata":{{}}}},"dateCreated":{{"type":"DateTime","value":"2050-01-01T00:00:00.000Z","metadata":{{"dateCreated":{{"type":"DateTime","value":"{T0}"}},"dateModified":{{"type":"DateTime","value":"{T0}"}}}}}},"dateCreated":{{"type":"DateTime","value":"{T0}","metadata":{{}}}}}}]"#
    );
    let refused = entities_request(None, 0, 1);
    let read = [entities_request(None, 0, 1), entities_request(Some(T0), 0, 1), entities_request(Some(T0), 1, 1)].map(|request| without_the_option(&request));
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations(&[NO_REGISTRATION, NO_REGISTRATION]);
    broker.serves_text(&read[0], &e1);
    broker.serves_text(&read[1], &e1);
    broker.serves(&read[2], &[]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 1}"#));

    let findings = result.unwrap();
    registrations.assert();
    assert_eq!(broker.requests(), checked_read(&refused, &read));
    assert!(broker.requests().iter().all(|request| !request.contains("2050")), "{:?}", broker.requests());
    assert_eq!(findings.entities_undated(), None);
    let [payload] = <[FilePayload; 1]>::try_from(payloads).unwrap();
    let snapshot = fs::read_to_string(payload.path()).unwrap();
    let lines: Vec<&str> = snapshot.lines().collect();
    assert_eq!(lines.len(), 2, "{snapshot}");
    // The snapshot reader refuses an entity that names a member twice, so the line holds one
    // `dateCreated`, the builtin.
    let line = serde_json::from_str::<EntityLine>(lines[1]).unwrap();
    assert_eq!(line.entity()["id"], "E1");
    assert_eq!(line.entity()["dateCreated"], json!({"type": "DateTime", "value": T0, "metadata": {}}));
    assert!(!lines[1].contains("2050"), "{}", lines[1]);
}

static STOPPED_AT_THE_REFUSAL: AtomicBool = AtomicBool::new(false);

#[test]
fn a_stop_before_the_registrations_request_ends_the_read_as_stopped_and_requests_nothing_more() {
    let mut broker = MockBroker::new();
    broker
        .server()
        .mock("GET", entities_request(None, 0, 1000).as_str())
        .with_status(400)
        .with_body_from_request(|_| {
            STOPPED_AT_THE_REFUSAL.store(true, Ordering::Release);
            OPTION_REFUSED.as_bytes().to_vec()
        })
        .expect(1)
        .create();
    let registrations = broker.asks_no_registrations();

    let (result, payloads, _scratch) = collect_to_end(collector(&broker, "{}", RequestHeaders::default(), &STOPPED_AT_THE_REFUSAL));

    registrations.assert();
    assert_eq!(result.unwrap(), CollectionEnd::Stopped);
    assert_eq!(payloads.len(), 0);
}
