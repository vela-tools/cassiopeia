//! Incremental reads of a broker: where each starts, what it drops as seen, the update it leaves its
//! cursor, and how it starts again for a changed selection.

use crate::{
    cursor_update_slot::CursorUpdateSlot,
    error::CollectorError,
    ngsi_v2::{
        collection_findings::NgsiV2Findings,
        cursor_selection_changed::CursorSelectionChanged,
        test_collection::{
            MockBroker,
            NO_REGISTRATION,
            ONE_REGISTRATION,
            checked_read,
            collect,
            incremental_collector,
            keyed_request,
            madrid_air,
            modified_request,
            plain_collector,
            seen_at,
            without_the_option,
            written,
        },
    },
    test_collection::snapshot_lines,
};
use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_ngsi_v2::{entity::entity_key::EntityKey, request::seek_key::SeekKey};
use cassiopeia_ngsi_v2_cursor::{committed_cursor::CommittedCursor, cursor_update::CursorUpdate, position::Position};
use chrono::DateTime;
use mockito::Matcher;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::slice;

/// When E1 of `madrid-air` was last modified.
const E1_MODIFIED: &str = "2026-12-02T09:59:41.512Z";
/// When E2 of `madrid-air` was last modified.
const E2_MODIFIED: &str = "2026-12-02T09:58:10.004Z";
/// When E4 of `madrid-air` was last modified.
const E4_MODIFIED: &str = "2026-11-21T12:00:00.000Z";
/// When E5 of `madrid-air` was last modified.
const E5_MODIFIED: &str = "2026-12-02T09:00:00.000Z";

/// The settings of an incremental read through the cursor `madrid-air`, with a lookback of a minute
/// and no initial point.
const READ: &str = r#"{"read": {"incremental": {"cursor": "madrid-air"}}}"#;

/// The selection the cursor records of a read of a broker with `types: ["Device"]`.
const DEVICE: &str = r#"{"types":["Device"]}"#;

/// `entity` as last modified at `modified`.
fn modified_at(mut entity: Value, modified: &str) -> Value {
    entity["dateModified"]["value"] = json!(modified);
    entity
}

/// `entity` with a user's attribute `dateModified` served in the builtin's place.
fn with_users_date_modified(mut entity: Value) -> Value {
    entity["dateModified"]["metadata"] = json!({"dateModified": {"type": "DateTime", "value": E2_MODIFIED}});
    entity
}

/// The cursor that holds the mark `high_water` with `seen`, and recorded the selection `selection`.
fn holding(high_water: &str, seen: SeenEntities<EntityKey>, selection: &str) -> CommittedCursor {
    let high_water = DateTime::parse_from_rfc3339(high_water).unwrap().to_utc();
    CommittedCursor::new(Some(Position::new(high_water, seen)), Some(Box::<str>::from(selection).into()))
}

/// What `before` holds once the update the read left in `slot` is committed.
fn after(slot: &CursorUpdateSlot<CursorUpdate>, before: CommittedCursor) -> CommittedCursor {
    let (held, _) = before.into_parts();
    let (position, selection) = slot.take().unwrap().apply(held);
    CommittedCursor::new(position, Some(selection))
}

/// The finding that the selection of the read of `broker` through `madrid-air` changed.
fn changed(broker: &MockBroker) -> CursorSelectionChanged {
    CursorSelectionChanged::new(broker.root(), "madrid-air".parse().unwrap())
}

#[test]
fn a_first_read_has_only_an_end() {
    let mut broker = MockBroker::new();
    let [e1, e2, e3, e4, e5] = madrid_air();
    broker.serves(&modified_request(None, 0, 1000), &[e3.clone(), e4.clone(), e5.clone(), e2.clone(), e1.clone()]);
    let (collector, slot) = incremental_collector(&broker, READ, &[], CommittedCursor::default());

    let (result, payloads, _scratch) = collect(collector);

    assert_eq!(result.unwrap(), NgsiV2Findings::default());
    assert_eq!(broker.requests(), [modified_request(None, 0, 1000)]);
    assert_eq!(written(payloads), [e3, e4, e5, e2, e1.clone()]);
    assert_eq!(
        after(&slot, CommittedCursor::default()),
        holding(E1_MODIFIED, seen_at(&[(&e1, E1_MODIFIED)]), "{}")
    );
}

#[test]
fn the_snapshot_of_an_incremental_read_says_so() {
    let mut broker = MockBroker::new();
    broker.serves(&modified_request(None, 0, 1000), &[]);
    let (collector, _slot) = incremental_collector(&broker, READ, &[], CommittedCursor::default());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(snapshot_lines(payloads)[0]["read"], json!("incremental"));
}

#[test]
fn an_initial_point_bounds_a_first_read() {
    let mut broker = MockBroker::new();
    let [e1, e2, _, _, e5] = madrid_air();
    let request = modified_request(Some("2026-12-01T10:00:00Z"), 0, 1000);
    broker.serves(&request, &[e5.clone(), e2.clone(), e1.clone()]);
    let settings = r#"{"read": {"incremental": {"cursor": "madrid-air", "initial": "24h"}}}"#;
    let (collector, _slot) = incremental_collector(&broker, settings, &[], CommittedCursor::default());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(broker.requests(), [request]);
    assert_eq!(written(payloads), [e5, e2, e1]);
}

#[test]
fn a_later_read_starts_a_lookback_behind_the_mark() {
    let mut broker = MockBroker::new();
    let [e1, e2, ..] = madrid_air();
    let request = modified_request(Some("2026-12-02T09:57:10Z"), 0, 1000);
    broker.serves(&request, &[e2.clone(), e1.clone()]);
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), "{}");
    let (collector, slot) = incremental_collector(&broker, READ, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(broker.requests(), [request]);
    assert_eq!(written(payloads), slice::from_ref(&e1));
    assert_eq!(after(&slot, before), holding(E1_MODIFIED, seen_at(&[(&e1, E1_MODIFIED)]), "{}"));
}

#[test]
fn an_entity_changed_again_within_the_lookback_is_written() {
    let mut broker = MockBroker::new();
    let [_, e2, ..] = madrid_air();
    let changed_again = modified_at(e2.clone(), "2026-12-02T09:58:50.000Z");
    broker.serves(&modified_request(Some("2026-12-02T09:57:10Z"), 0, 1000), slice::from_ref(&changed_again));
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), "{}");
    let (collector, slot) = incremental_collector(&broker, READ, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(written(payloads), slice::from_ref(&changed_again));
    assert_eq!(
        after(&slot, before),
        holding("2026-12-02T09:58:50.000Z", seen_at(&[(&changed_again, "2026-12-02T09:58:50.000Z")]), "{}")
    );
}

#[test]
fn a_read_with_nothing_new_leaves_the_position() {
    let mut broker = MockBroker::new();
    let [e1, ..] = madrid_air();
    broker.serves(&modified_request(Some("2026-12-02T09:58:41Z"), 0, 1000), slice::from_ref(&e1));
    let before = holding(E1_MODIFIED, seen_at(&[(&e1, E1_MODIFIED)]), "{}");
    let (collector, slot) = incremental_collector(&broker, READ, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(written(payloads), Vec::<Value>::new());
    assert_eq!(after(&slot, before.clone()), before);
}

#[test]
fn an_entity_stamped_behind_its_seen_time_is_written_once() {
    let mut broker = MockBroker::new();
    let [e1, ..] = madrid_air();
    // A node whose clock runs behind stamps the next change of E1 before the time it was seen at.
    let restamped = modified_at(e1.clone(), "2026-12-02T09:59:41.200Z");
    let request = modified_request(Some("2026-12-02T09:58:41Z"), 0, 1000);
    let page = Value::Array(vec![restamped.clone()]).to_string();
    broker.answers_in_turn(&request, &[(200, &page), (200, &page)]);
    let before = holding(E1_MODIFIED, seen_at(&[(&e1, E1_MODIFIED)]), "{}");

    let (first, first_slot) = incremental_collector(&broker, READ, &[], before.clone());
    let (first_result, first_payloads, _first_scratch) = collect(first);
    let between = after(&first_slot, before);
    let (second, second_slot) = incremental_collector(&broker, READ, &[], between.clone());
    let (second_result, second_payloads, _second_scratch) = collect(second);

    first_result.unwrap();
    second_result.unwrap();
    assert_eq!(broker.requests(), [request.clone(), request]);
    assert_eq!(written(first_payloads), slice::from_ref(&restamped));
    assert_eq!(between, holding(E1_MODIFIED, seen_at(&[(&restamped, "2026-12-02T09:59:41.200Z")]), "{}"));
    assert_eq!(written(second_payloads), Vec::<Value>::new());
    assert_eq!(after(&second_slot, between.clone()), between);
}

#[test]
fn the_end_of_the_range_is_the_cycle_start() {
    let mut broker = MockBroker::new();
    let [e1, ..] = madrid_air();
    let request = modified_request(Some("2026-12-02T09:58:41Z"), 0, 1000);
    let page = Value::Array(vec![e1.clone()]).to_string();
    broker.answers_in_turn(&request, &[(200, &page), (200, &page)]);
    let before = holding(E1_MODIFIED, seen_at(&[(&e1, E1_MODIFIED)]), "{}");

    for _attempt in 0..2 {
        let (collector, _slot) = incremental_collector(&broker, READ, &[], before.clone());
        collect(collector).0.unwrap();
    }

    assert_eq!(broker.requests(), [request.clone(), request]);
}

#[test]
fn an_incremental_read_seeks_by_date_modified() {
    let mut broker = MockBroker::new();
    let [e1, e2, e3, e4, e5] = madrid_air();
    let requests = [
        modified_request(None, 0, 2),
        modified_request(Some(E4_MODIFIED), 0, 2),
        modified_request(Some(E5_MODIFIED), 0, 2),
        modified_request(Some(E2_MODIFIED), 0, 2),
        modified_request(Some(E1_MODIFIED), 0, 2),
    ];
    let pages = [
        vec![e3.clone(), e4.clone()],
        vec![e4.clone(), e5.clone()],
        vec![e5.clone(), e2.clone()],
        vec![e2.clone(), e1.clone()],
        vec![e1.clone()],
    ];
    for (request, page) in requests.iter().zip(&pages) {
        broker.serves(request, page);
    }
    let settings = r#"{"pageSize": 2, "read": {"incremental": {"cursor": "madrid-air"}}}"#;
    let (collector, _slot) = incremental_collector(&broker, settings, &[], CommittedCursor::default());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(broker.requests(), requests);
    assert_eq!(written(payloads), [e3, e4, e5, e2, e1]);
}

#[test]
fn an_entity_limit_commits_the_mark_it_reached() {
    let mut broker = MockBroker::new();
    let [e1, e2, e3, e4, e5] = madrid_air();
    broker.serves(&modified_request(None, 0, 1000), &[e3.clone(), e4.clone(), e5.clone(), e2, e1]);
    let settings = r#"{"limits": {"entities": 3}, "read": {"incremental": {"cursor": "madrid-air"}}}"#;
    let (collector, slot) = incremental_collector(&broker, settings, &[], CommittedCursor::default());

    let (result, payloads, _scratch) = collect(collector);

    assert!(result.unwrap().limit_reached().is_some());
    assert_eq!(written(payloads), [e3, e4, e5.clone()]);
    assert_eq!(
        after(&slot, CommittedCursor::default()),
        holding(E5_MODIFIED, seen_at(&[(&e5, E5_MODIFIED)]), "{}")
    );
}

#[test]
fn a_page_of_entities_dropped_as_seen_is_not_counted() {
    let mut broker = MockBroker::new();
    let [e1, e2, _, _, e5] = madrid_air();
    let e5 = modified_at(e5, "2026-12-02T09:59:50.000Z");
    let first = modified_request(Some("2026-12-02T09:54:41Z"), 0, 2);
    let second = modified_request(Some(E1_MODIFIED), 0, 2);
    broker.serves(&first, &[e2.clone(), e1.clone()]);
    broker.serves(&second, &[e1.clone(), e5.clone()]);
    let third = broker
        .server()
        .mock("GET", modified_request(Some("2026-12-02T09:59:50.000Z"), 0, 2).as_str())
        .expect(0)
        .create();
    let before = holding(E1_MODIFIED, seen_at(&[(&e2, E2_MODIFIED), (&e1, E1_MODIFIED)]), "{}");
    let settings = r#"{"pageSize": 2, "limits": {"pages": 1}, "read": {"incremental": {"cursor": "madrid-air", "lookback": "5m"}}}"#;
    let (collector, slot) = incremental_collector(&broker, settings, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);

    third.assert();
    assert!(result.unwrap().limit_reached().is_some());
    assert_eq!(broker.requests(), [first, second]);
    assert_eq!(written(payloads), slice::from_ref(&e5));
    assert_eq!(
        after(&slot, before),
        holding(
            "2026-12-02T09:59:50.000Z",
            seen_at(&[(&e2, E2_MODIFIED), (&e1, E1_MODIFIED), (&e5, "2026-12-02T09:59:50.000Z")]),
            "{}"
        )
    );
}

#[test]
fn a_broker_without_registrations_is_read_incrementally_without_the_option() {
    let mut broker = MockBroker::new();
    let [e1, e2, e3, e4, e5] = madrid_air();
    let refused = modified_request(None, 0, 1000);
    broker.refuses_the_option(&refused);
    broker.lists_registrations(&[NO_REGISTRATION, NO_REGISTRATION]);
    broker.serves(&without_the_option(&refused), &[e3, e4, e5, e2, e1]);
    let (collector, slot) = incremental_collector(&broker, READ, &[], CommittedCursor::default());

    let (result, payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(broker.requests(), checked_read(&refused, &[without_the_option(&refused)]));
    assert_eq!(written(payloads).len(), 5);
    assert!(slot.take().is_some());
}

#[test]
fn a_registration_found_after_the_last_page_fails_the_read_and_fills_no_slot() {
    let mut broker = MockBroker::new();
    let [e1, ..] = madrid_air();
    let refused = modified_request(None, 0, 1000);
    broker.refuses_the_option(&refused);
    broker.lists_registrations(&[NO_REGISTRATION, ONE_REGISTRATION]);
    broker.serves(&without_the_option(&refused), slice::from_ref(&e1));
    let (collector, slot) = incremental_collector(&broker, READ, &[], CommittedCursor::default());

    let (result, _payloads, _scratch) = collect(collector);

    assert!(matches!(result, Err(CollectorError::BrokerForwards { .. })), "{result:?}");
    assert_eq!(broker.requests(), checked_read(&refused, &[without_the_option(&refused)]));
    assert_eq!(slot.take(), None);
}

#[test]
fn a_collection_that_names_no_type_sends_no_type_and_records_a_selection_without_types() {
    let mut broker = MockBroker::new();
    let [e1, ..] = madrid_air();
    let request = modified_request(None, 0, 1000);
    broker.serves(&request, slice::from_ref(&e1));
    let (collector, slot) = incremental_collector(&broker, READ, &["A,B", "Device"], CommittedCursor::default());

    let (result, _payloads, _scratch) = collect(collector);

    result.unwrap();
    assert_eq!(broker.requests(), [request]);
    assert_eq!(slot.take().map(|update| update.selection().as_str().to_owned()).as_deref(), Some("{}"));
}

#[test]
fn an_entity_with_an_unknown_modification_time_is_written_and_not_recorded() {
    let mut broker = MockBroker::new();
    let [e1, e2, ..] = madrid_air();
    let users = with_users_date_modified(e1);
    broker.serves(&modified_request(Some("2026-12-02T09:57:10Z"), 0, 1000), slice::from_ref(&users));
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), "{}");
    let (collector, slot) = incremental_collector(&broker, READ, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);

    let findings = result.unwrap();
    let undated = findings.entities_undated().unwrap();
    assert_eq!((undated.count().get(), undated.key()), (1, SeekKey::DateModified));
    assert_eq!(written(payloads), [users]);
    assert_eq!(after(&slot, before.clone()), before);
}

#[test]
fn a_failed_read_fills_no_slot() {
    let mut broker = MockBroker::new();
    let [_, _, e3, e4, _] = madrid_air();
    broker.serves(&modified_request(None, 0, 2), &[e3, e4]);
    let failing = modified_request(Some(E4_MODIFIED), 0, 2);
    let refusals = broker.server().mock("GET", failing.as_str()).with_status(500).expect(3).create();
    let settings = r#"{"pageSize": 2, "read": {"incremental": {"cursor": "madrid-air"}}}"#;
    let (collector, slot) = incremental_collector(&broker, settings, &[], CommittedCursor::default());

    let (result, _payloads, _scratch) = collect(collector);

    refusals.assert();
    assert!(matches!(result, Err(CollectorError::HttpStatus { .. })), "{result:?}");
    assert_eq!(slot.take(), None);
}

#[test]
fn an_incremental_read_without_a_cursor_fails() {
    let mut broker = MockBroker::new();
    let untouched = broker.server().mock("GET", Matcher::Any).expect(0).create();

    let (result, payloads, _scratch) = collect(plain_collector(&broker, READ));

    untouched.assert();
    assert!(payloads.is_empty());
    let error = result.unwrap_err();
    assert!(
        matches!(&error, CollectorError::CursorWithheld { url } if url.url() == broker.root().url()),
        "{error:?}"
    );
}

/// The request of the first page of an incremental read with `types: ["Device", "Alert"]`, from
/// `start` when it is given.
fn device_and_alert_request(start: Option<&str>, limit: u16) -> String {
    keyed_request(SeekKey::DateModified, "type=Device,Alert&", None, start, 0, limit)
}

#[test]
fn a_changed_selection_starts_from_the_initial_point() {
    let mut broker = MockBroker::new();
    let [_, e2, e3, e4, e5] = madrid_air();
    let request = device_and_alert_request(None, 1000);
    broker.serves(&request, &[e3.clone(), e4.clone(), e5.clone()]);
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), DEVICE);
    let settings = r#"{"types": ["Device", "Alert"], "read": {"incremental": {"cursor": "madrid-air"}}}"#;
    let (collector, slot) = incremental_collector(&broker, settings, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);

    assert_eq!(result.unwrap().cursor_selection_changed(), Some(&changed(&broker)));
    assert_eq!(broker.requests(), [request]);
    assert_eq!(written(payloads), [e3, e4, e5.clone()]);
    assert_eq!(
        after(&slot, before),
        holding(E5_MODIFIED, seen_at(&[(&e5, E5_MODIFIED)]), r#"{"types":["Alert","Device"]}"#)
    );
}

#[test]
fn a_changed_selection_starts_from_its_initial_point_when_it_has_one() {
    let mut broker = MockBroker::new();
    let [_, e2, _, _, e5] = madrid_air();
    let request = device_and_alert_request(Some("2026-12-01T10:00:00Z"), 1000);
    broker.serves(&request, &[e5]);
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), DEVICE);
    let settings = r#"{"types": ["Device", "Alert"], "read": {"incremental": {"cursor": "madrid-air", "initial": "24h"}}}"#;
    let (collector, _slot) = incremental_collector(&broker, settings, &[], before);

    let (result, _payloads, _scratch) = collect(collector);

    assert!(result.unwrap().cursor_selection_changed().is_some());
    assert_eq!(broker.requests(), [request]);
}

#[test]
fn a_selection_whose_lists_are_written_in_another_order_resumes_its_position() {
    let mut broker = MockBroker::new();
    let [e1, e2, ..] = madrid_air();
    let request = device_and_alert_request(Some("2026-12-02T09:57:10Z"), 1000);
    broker.serves(&request, &[e2.clone(), e1]);
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), r#"{"types":["Alert","Device"]}"#);
    let settings = r#"{"types": ["Device", "Alert"], "read": {"incremental": {"cursor": "madrid-air"}}}"#;
    let (collector, _slot) = incremental_collector(&broker, settings, &[], before);

    let (result, _payloads, _scratch) = collect(collector);

    assert_eq!(result.unwrap().cursor_selection_changed(), None);
    assert_eq!(broker.requests(), [request]);
}

#[test]
fn a_changed_selection_whose_read_fails_is_found_changed_again_by_the_next_cycle() {
    let mut broker = MockBroker::new();
    let [_, e2, e3, e4, e5] = madrid_air();
    let first = device_and_alert_request(None, 2);
    let second = keyed_request(SeekKey::DateModified, "type=Device,Alert&", None, Some(E4_MODIFIED), 0, 2);
    let first_page = Value::Array(vec![e3, e4.clone()]).to_string();
    let second_page = Value::Array(vec![e4, e5.clone()]).to_string();
    broker.answers_in_turn(&first, &[(200, &first_page), (200, &first_page)]);
    broker.answers_in_turn(&second, &[(500, ""), (500, ""), (500, ""), (200, &second_page)]);
    broker.serves(
        &keyed_request(SeekKey::DateModified, "type=Device,Alert&", None, Some(E5_MODIFIED), 0, 2),
        &[e5],
    );
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), DEVICE);
    let settings = r#"{"types": ["Device", "Alert"], "pageSize": 2, "read": {"incremental": {"cursor": "madrid-air"}}}"#;

    let (failing, failed_slot) = incremental_collector(&broker, settings, &[], before.clone());
    let (failed, _payloads, _scratch) = collect(failing);
    let (next, _next_slot) = incremental_collector(&broker, settings, &[], before);
    let (result, _payloads, _scratch) = collect(next);

    assert!(failed.is_err());
    assert_eq!(failed_slot.take(), None);
    assert_eq!(result.unwrap().cursor_selection_changed(), Some(&changed(&broker)));
    assert_eq!(broker.requests().iter().filter(|request| **request == first).count(), 2);
}

#[test]
fn a_changed_selection_records_itself_even_when_nothing_is_written() {
    let mut broker = MockBroker::new();
    let [_, e2, ..] = madrid_air();
    let request = keyed_request(SeekKey::DateModified, "type=Alert&", Some("severity%3D%3Dhigh"), None, 0, 1000);
    broker.answers_in_turn(&request, &[(200, "[]"), (200, "[]")]);
    let before = holding(E2_MODIFIED, seen_at(&[(&e2, E2_MODIFIED)]), DEVICE);
    let settings = r#"{"types": ["Alert"], "q": "severity==high", "read": {"incremental": {"cursor": "madrid-air"}}}"#;
    let (collector, slot) = incremental_collector(&broker, settings, &[], before.clone());

    let (result, payloads, _scratch) = collect(collector);
    let committed = after(&slot, before);
    let (next, _next_slot) = incremental_collector(&broker, settings, &[], committed.clone());
    let (next_result, _next_payloads, _next_scratch) = collect(next);

    assert!(result.unwrap().cursor_selection_changed().is_some());
    assert_eq!(written(payloads), Vec::<Value>::new());
    assert_eq!(
        committed,
        CommittedCursor::new(None, Some(Box::<str>::from(r#"{"q":"severity==high","types":["Alert"]}"#).into()))
    );
    assert_eq!(next_result.unwrap().cursor_selection_changed(), None);
    assert_eq!(broker.requests(), [request.clone(), request]);
}
