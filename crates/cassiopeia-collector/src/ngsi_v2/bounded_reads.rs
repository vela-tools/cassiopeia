//! Reads of a broker bounded by their limits and paced by their delay: a read stops at the first
//! limit it meets, keeps what it wrote and records the limit, and waits between two consecutive
//! requests, a wait the run's stop ends at once.

use crate::{
    limit_reached::LimitReached,
    ngsi_v2::test_collection::{
        MockBroker,
        NO_REGISTRATION,
        REGISTRATIONS,
        assert_stopped_after_the_first_page,
        collect,
        entities_request,
        five_seeks,
        ids,
        madrid_air,
        plain_collector,
        serve_seeks,
        without_the_option,
        written,
    },
};
use cassiopeia_common::masked_url::MaskedUrl;
use cassiopeia_ngsi_v2::settings::entity_limit::EntityLimit;
use cassiopeia_paged_read::page_limit::PageLimit;
use pretty_assertions::assert_eq;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use url::Url;

/// The ids of E1, E2 and E3 of `madrid-air`.
const FIRST_THREE: [&str; 3] = ["Madrid-28079004", "urn:ngsi-ld:AirQualityObserved:Madrid-28079008", "d-17"];

/// The source a finding of a read of `broker` names: its API root.
fn source(broker: &MockBroker) -> MaskedUrl {
    MaskedUrl::plain(broker.root().url().clone())
}

/// The URL of `request`, a path and query, as `broker` is asked it.
fn url(broker: &MockBroker, request: &str) -> Url {
    broker.root().url().join(request).unwrap()
}

/// The finding that the entity limit `entities` stopped the read of `broker`.
fn entity_limit_reached(broker: &MockBroker, entities: u64) -> LimitReached {
    LimitReached::after_entity(source(broker), EntityLimit::try_from(entities).unwrap())
}

#[test]
fn the_page_limit_stops_the_read_with_a_warning() {
    let mut broker = MockBroker::new();
    let requests = five_seeks();
    serve_seeks(&mut broker, &requests[..2]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "limits": {"pages": 2}}"#));

    let findings = result.unwrap();
    assert_eq!(broker.requests(), requests[..2]);
    assert_eq!(ids(&written(payloads)), FIRST_THREE);
    assert_eq!(
        findings.limit_reached(),
        Some(&LimitReached::before_request(
            source(&broker),
            PageLimit::try_from(2).unwrap(),
            url(&broker, &requests[2])
        ))
    );
}

#[test]
fn a_page_limit_met_by_the_last_short_page_records_no_limit() {
    let mut broker = MockBroker::new();
    serve_seeks(&mut broker, &five_seeks());

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "limits": {"pages": 5}}"#));

    assert_eq!(result.unwrap().limit_reached(), None);
    assert_eq!(broker.requests(), five_seeks());
    assert_eq!(written(payloads), madrid_air());
}

#[test]
fn the_entity_limit_stops_the_read_with_a_warning() {
    let mut broker = MockBroker::new();
    let requests = five_seeks();
    serve_seeks(&mut broker, &requests[..2]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "limits": {"entities": 3}}"#));

    let findings = result.unwrap();
    assert_eq!(broker.requests(), requests[..2]);
    assert_eq!(ids(&written(payloads)), FIRST_THREE);
    assert_eq!(findings.limit_reached(), Some(&entity_limit_reached(&broker, 3)));
}

#[test]
fn an_entity_limit_reached_inside_a_page_writes_nothing_more_of_it() {
    let mut broker = MockBroker::new();
    let requests = five_seeks();
    serve_seeks(&mut broker, &requests[..1]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "limits": {"entities": 1}}"#));

    let findings = result.unwrap();
    assert_eq!(broker.requests(), requests[..1]);
    assert_eq!(ids(&written(payloads)), FIRST_THREE[..1]);
    assert_eq!(findings.limit_reached(), Some(&entity_limit_reached(&broker, 1)));
}

#[test]
fn an_entity_limit_reached_on_the_last_short_page_records_no_limit() {
    let mut broker = MockBroker::new();
    broker.serves(&entities_request(None, 0, 1000), &madrid_air());

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"limits": {"entities": 5}}"#));

    assert_eq!(result.unwrap().limit_reached(), None);
    assert_eq!(written(payloads), madrid_air());
}

#[test]
fn an_entity_limit_reached_at_the_end_of_a_full_page_is_recorded_though_nothing_follows() {
    let mut broker = MockBroker::new();
    let requests = five_seeks();
    serve_seeks(&mut broker, &requests[..4]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "limits": {"entities": 5}}"#));

    let findings = result.unwrap();
    // Only the fifth request would tell that the broker holds no sixth entity.
    assert_eq!(broker.requests(), requests[..4]);
    assert_eq!(written(payloads), madrid_air());
    assert_eq!(findings.limit_reached(), Some(&entity_limit_reached(&broker, 5)));
}

#[test]
fn the_default_limits_record_no_limit_for_the_five_entities() {
    let mut broker = MockBroker::new();
    serve_seeks(&mut broker, &five_seeks());

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

    assert_eq!(result.unwrap().limit_reached(), None);
    assert_eq!(broker.requests(), five_seeks());
    assert_eq!(written(payloads), madrid_air());
}

#[test]
fn only_pages_of_entities_count_toward_the_page_limit() {
    let mut broker = MockBroker::new();
    let refused = entities_request(None, 0, 2);
    let read: Vec<String> = five_seeks().iter().map(|request| without_the_option(request)).collect();
    broker.refuses_the_option(&refused);
    let registrations = broker.lists_registrations(&[NO_REGISTRATION, NO_REGISTRATION]);
    serve_seeks(&mut broker, &read[..1]);

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "limits": {"pages": 1}}"#));

    let findings = result.unwrap();
    registrations.assert();
    assert_eq!(
        broker.requests(),
        [refused, REGISTRATIONS.to_owned(), read[0].clone(), REGISTRATIONS.to_owned()]
    );
    assert_eq!(ids(&written(payloads)), FIRST_THREE[..2]);
    assert_eq!(
        findings.limit_reached(),
        Some(&LimitReached::before_request(
            source(&broker),
            PageLimit::try_from(1).unwrap(),
            url(&broker, &read[1])
        ))
    );
}

#[test]
fn the_delay_spaces_requests() {
    let mut broker = MockBroker::new();
    serve_seeks(&mut broker, &five_seeks());
    let started = Instant::now();

    let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2, "delay": "50ms"}"#));

    let took = started.elapsed();
    result.unwrap();
    assert_eq!(broker.requests(), five_seeks());
    assert_eq!(written(payloads), madrid_air());
    // Four waits of 50 milliseconds lie between five requests. A loaded machine only adds to that.
    assert!(took >= Duration::from_millis(200), "took {took:?}");
}

static STOPPED_IN_THE_WAIT: AtomicBool = AtomicBool::new(false);

#[test]
fn a_stop_while_the_read_waits_between_two_requests_ends_it_as_stopped_at_once() {
    let started = Instant::now();

    // The run is stopped once the read has gone past its check before the second request, so the
    // stop finds it waiting its turn.
    assert_stopped_after_the_first_page(r#"{"pageSize": 2, "delay": "60s"}"#, &STOPPED_IN_THE_WAIT, || {
        thread::spawn(|| {
            thread::sleep(Duration::from_millis(300));
            STOPPED_IN_THE_WAIT.store(true, Ordering::Release);
        });
    });

    assert!(started.elapsed() < Duration::from_secs(30), "took {:?}", started.elapsed());
}
