//! What the NGSI-v2 collector's tests share: a mock broker that records the requests it answers in
//! order, the entities it serves and the registrations it lists, the requests of a current and of an
//! incremental read, a collector of either, what it collected, and a read the run stops after its
//! first page.

use crate::{
    collection_end::CollectionEnd,
    collection_findings::CollectionFindings,
    cursor_cycle::CursorCycle,
    cursor_update_slot::CursorUpdateSlot,
    downloader::Downloader,
    error::CollectorError,
    ngsi_v2::{collection_findings::NgsiV2Findings, collector::NgsiV2Collector},
    test_collection::{RUNNING, collect_to_end, snapshot_lines},
};
use cassiopeia_common::{cycle_start::CycleStart, max_body_size::MaxBodySize, request_header::RequestHeaders, user_agent::UserAgent};
use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_ir::payload::FilePayload;
use cassiopeia_ngsi_v2::{
    api_root::ApiRoot,
    broker::NgsiV2Broker,
    entity::entity_key::EntityKey,
    paging::entity_page::PageEntity,
    request::seek_key::SeekKey,
    selection::read_selection::Selection,
};
use cassiopeia_ngsi_v2_cursor::{committed_cursor::CommittedCursor, cursor_update::CursorUpdate};
use chrono::DateTime;
use mockito::{Matcher, Mock, ServerGuard};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tempfile::TempDir;
use url::Url;

/// The snapshot of the broker `madrid-air`: its header, then E1 to E5, created in that order.
const MADRID_AIR: &str = include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/madrid-air-current.jsonl");

/// The parameters every request of a read carries after its selection.
const TAIL: &str = "attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*";

/// The option every request of a read of a broker that knows it ends with.
const OPTION: &str = "&options=skipForwarding";

/// The path and query of the request that asks a broker for its registrations.
pub(crate) const REGISTRATIONS: &str = "/v2/registrations?limit=1";

/// What a broker older than Orion 3.1.0 answers a request that sends `options=skipForwarding` with.
pub(crate) const OPTION_REFUSED: &str = include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/skip-forwarding-refused.json");

/// An answer to the registrations request that lists no registration.
pub(crate) const NO_REGISTRATION: &str = "[]";

/// An answer to the registrations request that lists one registration, as Orion 2.4.0 answered it.
pub(crate) const ONE_REGISTRATION: &str = include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/one-registration.json");

/// When E1 of `madrid-air` was created.
pub(crate) const T0: &str = "2026-11-02T08:00:00.000Z";
/// When E2 of `madrid-air` was created.
pub(crate) const T1: &str = "2026-11-02T08:00:01.000Z";
/// When E3 of `madrid-air` was created.
pub(crate) const T2: &str = "2026-11-02T08:00:02.000Z";
/// When E4 of `madrid-air` was created.
pub(crate) const T3: &str = "2026-11-02T08:00:03.000Z";
/// When E5 of `madrid-air` was created.
pub(crate) const E5_CREATED: &str = "2026-12-02T09:00:00.000Z";

/// The entities E1 to E5 of `madrid-air`, as the broker serves them.
pub(crate) fn madrid_air() -> [Value; 5] {
    let entities: Vec<Value> = MADRID_AIR
        .lines()
        .skip(1)
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["entity"].take())
        .collect();
    <[Value; 5]>::try_from(entities).unwrap()
}

/// The entity a broker served as `value` to a current read.
pub(crate) fn page_entity(value: Value) -> PageEntity {
    keyed_page_entity(value, SeekKey::DateCreated)
}

/// The entity a broker served as `value` to a read that seeks by `key`.
pub(crate) fn keyed_page_entity(value: Value, key: SeekKey) -> PageEntity {
    let Value::Object(served) = value else {
        panic!("expected an object");
    };
    PageEntity::new(served, key)
}

/// An entity `id` of the type `T` in the service path `/A`, created at `created`.
pub(crate) fn created_at(id: &str, created: &str) -> Value {
    json!({
        "id": id,
        "type": "T",
        "servicePath": {"type": "Text", "value": "/A", "metadata": {}},
        "dateCreated": {"type": "DateTime", "value": created, "metadata": {}}
    })
}

/// An entity `id` of the type `T` in the service path `/A`, served without `dateCreated`.
pub(crate) fn undated(id: &str) -> Value {
    json!({"id": id, "type": "T", "servicePath": {"type": "Text", "value": "/A", "metadata": {}}})
}

/// `entity` with a user's attribute `dateCreated` of `value` served in the builtin's place.
pub(crate) fn with_users_date_created(mut entity: Value, value: &str) -> Value {
    entity["dateCreated"] = json!({
        "type": "DateTime",
        "value": value,
        "metadata": {
            "dateCreated": {"type": "DateTime", "value": T0},
            "dateModified": {"type": "DateTime", "value": T0}
        }
    });
    entity
}

/// `entity` without its `servicePath`, as a broker older than Orion 3.11.0 serves it.
pub(crate) fn without_service_path(mut entity: Value) -> Value {
    if let Some(members) = entity.as_object_mut() {
        members.remove("servicePath");
    }
    entity
}

/// The path and query of the request for a page of at most `limit` entities of a current read that
/// selects nothing, seeking from `seek` when it is given and skipping `offset` of them.
pub(crate) fn entities_request(seek: Option<&str>, offset: u64, limit: u16) -> String {
    selected_request("", None, seek, offset, limit)
}

/// The path and query of the request for a page of at most `limit` entities of an incremental read
/// that selects nothing and ends at the start of the cycle every test collects in, seeking from
/// `seek` when it is given, the start of its range or a modification time, and skipping `offset` of
/// them.
pub(crate) fn modified_request(seek: Option<&str>, offset: u64, limit: u16) -> String {
    keyed_request(SeekKey::DateModified, "", None, seek, offset, limit)
}

/// The path and query of the request for a page of at most `limit` entities of a current read whose
/// selection leads the query with `leading`, its `type` and `idPattern` encoded and each followed by
/// `&`, and starts its `q` with the encoded `expression` when it is given, seeking from `seek` when it
/// is given and skipping `offset` of them.
pub(crate) fn selected_request(leading: &str, expression: Option<&str>, seek: Option<&str>, offset: u64, limit: u16) -> String {
    keyed_request(SeekKey::DateCreated, leading, expression, seek, offset, limit)
}

/// The path and query of the request for a page of at most `limit` entities of a read by `key`, a
/// current read by `dateCreated` or an incremental read by `dateModified` that ends at the start of
/// the cycle every test collects in, whose selection leads the query with `leading` and starts its
/// `q` with the encoded `expression` when it is given, seeking from `seek` when it is given and
/// skipping `offset` of them.
pub(crate) fn keyed_request(key: SeekKey, leading: &str, expression: Option<&str>, seek: Option<&str>, offset: u64, limit: u16) -> String {
    let end = match key {
        SeekKey::DateModified => Some(format!("{}%3C{CYCLE_START}", key.builtin())),
        SeekKey::DateCreated => None,
    };
    let key = key.builtin();
    let statements = [expression.map(str::to_owned), seek.map(|from| format!("{key}%3E%3D{from}")), end]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("%3B");
    let q = match statements.as_str() {
        "" => String::new(),
        statements => format!("q={statements}&"),
    };
    let offset = match offset {
        0 => String::new(),
        offset => format!("&offset={offset}"),
    };
    format!("/v2/entities?{leading}{q}{TAIL}&orderBy={key},id,type&limit={limit}{offset}{OPTION}")
}

/// `request`, a request that sends `options=skipForwarding`, as a read of a broker without
/// registrations sends it: without the option, and otherwise the same.
pub(crate) fn without_the_option(request: &str) -> String {
    request.strip_suffix(OPTION).unwrap().to_owned()
}

/// Every request of a read of a broker that refuses the option, in order: `refused`, the first
/// request with the option; the registrations request; the requests `read` makes without the option;
/// and the registrations request again.
pub(crate) fn checked_read(refused: &str, read: &[String]) -> Vec<String> {
    [
        vec![refused.to_owned(), REGISTRATIONS.to_owned()],
        read.to_vec(),
        vec![REGISTRATIONS.to_owned()],
    ]
    .concat()
}

/// The requests of a read of `madrid-air` in pages of two, each seeking from the last creation time
/// of the page before it, in order.
pub(crate) fn five_seeks() -> Vec<String> {
    vec![
        entities_request(None, 0, 2),
        entities_request(Some(T1), 0, 2),
        entities_request(Some(T2), 0, 2),
        entities_request(Some(T3), 0, 2),
        entities_request(Some(E5_CREATED), 0, 2),
    ]
}

/// Serves E1 to E5 of `madrid-air` in pages of two, answering each of `requests` with the page a
/// read that seeks from the last creation time of the page before it gets in its turn: E1 and E2, E2
/// and E3, E3 and E4, E4 and E5, then E5. `requests` are those of such a read, such as the five of
/// [`five_seeks`] or the first of them.
pub(crate) fn serve_seeks(broker: &mut MockBroker, requests: &[String]) {
    let entities = madrid_air();
    for (page, request) in requests.iter().enumerate() {
        broker.serves(request, &entities[page..entities.len().min(page + 2)]);
    }
}

/// Collects with `settings`, with a collector that stops once `shutdown` is set, from a broker that
/// answers the first request of [`five_seeks`] with E1 and E2, running `stop` as it answers, and that
/// expects no second request. Asserts that the collection ends as stopped, without the second request
/// and without a payload.
pub(crate) fn assert_stopped_after_the_first_page(settings: &str, shutdown: &'static AtomicBool, stop: impl Fn() + Send + Sync + 'static) {
    let mut broker = MockBroker::new();
    let requests = five_seeks();
    let [e1, e2, ..] = madrid_air();
    let body = Value::Array(vec![e1, e2]).to_string();
    broker
        .server()
        .mock("GET", requests[0].as_str())
        .with_body_from_request(move |_| {
            stop();
            body.clone().into_bytes()
        })
        .expect(1)
        .create();
    let second = broker.server().mock("GET", requests[1].as_str()).expect(0).create();

    let (result, payloads, _scratch) = collect_to_end(collector(&broker, settings, RequestHeaders::default(), shutdown));

    second.assert();
    assert_eq!(result.unwrap(), CollectionEnd::Stopped);
    assert_eq!(payloads.len(), 0);
}

/// The entities of the one snapshot `payloads` holds, after its header, each as served.
pub(crate) fn written(payloads: Vec<FilePayload>) -> Vec<Value> {
    snapshot_lines(payloads).into_iter().skip(1).map(|mut line| line["entity"].take()).collect()
}

/// The ids of `entities`, in order.
pub(crate) fn ids(entities: &[Value]) -> Vec<&str> {
    entities.iter().filter_map(|entity| entity["id"].as_str()).collect()
}

/// A mock broker that records the path and query of every request it answers, in order, and
/// answers only a request that carries the headers it requires.
pub(crate) struct MockBroker {
    /// The server the broker is served from.
    server: ServerGuard,
    /// The headers every request a mock of the broker's own answers must carry, or must not carry,
    /// by name, the registrations request apart.
    required: Vec<(&'static str, Matcher)>,
    /// The requests answered, in order.
    requests: Arc<Mutex<Vec<String>>>,
}

impl MockBroker {
    /// A broker that serves nothing yet, and answers a request whatever its headers.
    pub(crate) fn new() -> MockBroker {
        MockBroker::requiring(Vec::new())
    }

    /// A broker that serves nothing yet, and answers only a request whose headers match `required`,
    /// the registrations request apart, which carries the headers its own mock asks for.
    pub(crate) fn requiring(required: Vec<(&'static str, Matcher)>) -> MockBroker {
        MockBroker {
            server: mockito::Server::new(),
            required,
            requests: Arc::default(),
        }
    }

    /// The broker's API root, `{server}/v2`.
    pub(crate) fn root(&self) -> ApiRoot {
        ApiRoot::try_from(Url::parse(&format!("{}/v2", self.server.url())).unwrap()).unwrap()
    }

    /// The server, to serve something other than a page of entities.
    pub(crate) const fn server(&mut self) -> &mut ServerGuard {
        &mut self.server
    }

    /// Answers the request `request` once with `entities`, as a page.
    pub(crate) fn serves(&mut self, request: &str, entities: &[Value]) -> Mock {
        self.serves_text(request, &Value::Array(entities.to_vec()).to_string())
    }

    /// Answers the request `request` once with the page `page`, written as the broker writes it.
    pub(crate) fn serves_text(&mut self, request: &str, page: &str) -> Mock {
        self.answers_in_turn(request, &[(200, page)])
    }

    /// Answers the request `request` once with `400` and the description a broker older than Orion
    /// 3.1.0 refuses `options=skipForwarding` with.
    pub(crate) fn refuses_the_option(&mut self, request: &str) -> Mock {
        self.answers_in_turn(request, &[(400, OPTION_REFUSED)])
    }

    /// Answers the request `request` with each of `answers` in turn, a status and a body, once each.
    pub(crate) fn answers_in_turn(&mut self, request: &str, answers: &[(usize, &str)]) -> Mock {
        // Each mock owns the matchers it requires, while the broker keeps them for the next one.
        self.answers(request, self.required.clone(), answers)
    }

    /// Answers the registrations request with each of `lists` in turn, once each, when it carries no
    /// `Fiware-ServicePath`.
    pub(crate) fn lists_registrations(&mut self, lists: &[&str]) -> Mock {
        self.lists_registrations_carrying(Vec::new(), lists)
    }

    /// Answers the registrations request with each of `lists` in turn, once each, when it carries the
    /// headers `carried` asks for and no `Fiware-ServicePath`.
    pub(crate) fn lists_registrations_carrying(&mut self, carried: Vec<(&'static str, Matcher)>, lists: &[&str]) -> Mock {
        let answers: Vec<(usize, &str)> = lists.iter().map(|&list| (200, list)).collect();
        self.answers_registrations_carrying(carried, &answers)
    }

    /// Answers the registrations request with each of `answers` in turn, a status and a body, once
    /// each, when it carries no `Fiware-ServicePath`.
    pub(crate) fn answers_registrations(&mut self, answers: &[(usize, &str)]) -> Mock {
        self.answers_registrations_carrying(Vec::new(), answers)
    }

    /// Expects no registrations request: the mock answers none, and asserts that none was made.
    pub(crate) fn asks_no_registrations(&mut self) -> Mock {
        self.answers_registrations(&[])
    }

    /// Answers the registrations request with each of `answers` in turn, once each, when it carries
    /// the headers `carried` asks for and no `Fiware-ServicePath`.
    fn answers_registrations_carrying(&mut self, mut carried: Vec<(&'static str, Matcher)>, answers: &[(usize, &str)]) -> Mock {
        carried.push(("fiware-servicepath", Matcher::Missing));
        self.answers(REGISTRATIONS, carried, answers)
    }

    /// Answers the request `request`, when it carries the headers `required` asks for, with each of
    /// `answers` in turn, a status and a body, once each, and records every request it answers. A
    /// request beyond the answers is answered `501`, as one no mock answers is.
    fn answers(&mut self, request: &str, required: Vec<(&'static str, Matcher)>, answers: &[(usize, &str)]) -> Mock {
        let times = answers.len();
        let answers: Arc<Vec<(usize, String)>> = Arc::new(answers.iter().map(|&(status, body)| (status, body.to_owned())).collect());
        let turns = Arc::new(AtomicUsize::new(0));
        let (requests, statuses, status_turns) = (Arc::clone(&self.requests), Arc::clone(&answers), Arc::clone(&turns));
        required
            .into_iter()
            .fold(self.server.mock("GET", request), |mock, (name, matcher)| mock.match_header(name, matcher))
            // A read sends its requests one at a time, and mockito decides an answer's status before
            // its body, so the status takes the request's turn and the body reads the turn taken.
            .with_status_code_from_request(move |answered| {
                requests.lock().unwrap().push(answered.path_and_query().to_owned());
                let turn = status_turns.fetch_add(1, Ordering::SeqCst);
                statuses.get(turn).map_or(501, |(status, _)| *status)
            })
            .with_header("content-type", "application/json")
            .with_body_from_request(move |_| {
                let turn = turns.load(Ordering::SeqCst) - 1;
                answers.get(turn).map(|(_, body)| body.clone()).unwrap_or_default().into_bytes()
            })
            .expect(times)
            .create()
    }

    /// The path and query of every request a mock of the broker's own answered, in order: a mock made
    /// on [`MockBroker::server`] records none.
    pub(crate) fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

/// The start of the cycle every test collects in, as a request writes it.
const CYCLE_START: &str = "2026-12-02T10:00:00Z";

/// The start of the cycle every test collects in, 2026-12-02T10:00:00Z.
pub(crate) fn cycle_start() -> CycleStart {
    CycleStart::at(DateTime::parse_from_rfc3339(CYCLE_START).unwrap().to_utc())
}

/// A collector of `broker` with the settings `settings`, for an input whose mappings route the
/// collections `collections`, with the input's request headers `headers`, resuming `cursor` when it is
/// given, that stops once `shutdown` is set.
fn collector_of(
    broker: &MockBroker,
    settings: &str,
    collections: &[&str],
    cursor: Option<CursorCycle<CommittedCursor, CursorUpdate>>,
    headers: RequestHeaders,
    shutdown: &'static AtomicBool,
) -> Box<NgsiV2Collector> {
    let downloader = test_downloader(headers, shutdown);
    let broker = NgsiV2Broker::new(broker.root(), serde_json::from_str(settings).unwrap());
    let selection = Selection::of_input(broker.settings(), collections.iter().copied());
    Box::new(NgsiV2Collector::new(broker, selection, cursor, cycle_start(), downloader, shutdown))
}

/// A downloader that sends the input's request headers `headers` with every request, and stops once
/// `shutdown` is set.
pub(crate) fn test_downloader(headers: RequestHeaders, shutdown: &'static AtomicBool) -> Downloader {
    Downloader::new(UserAgent::from("cassiopeia/test".to_owned()), headers, MaxBodySize::default(), shutdown)
}

/// A collector of `broker` with the settings `settings`, an incremental read, for an input whose
/// mappings route the collections `collections`, resuming `committed`, with no request headers, that
/// nobody stops, and the slot it leaves its update in.
pub(crate) fn incremental_collector(
    broker: &MockBroker,
    settings: &str,
    collections: &[&str],
    committed: CommittedCursor,
) -> (Box<NgsiV2Collector>, CursorUpdateSlot<CursorUpdate>) {
    let slot = CursorUpdateSlot::default();
    let cursor = CursorCycle::new(committed, slot.clone());
    let collector = collector_of(broker, settings, collections, Some(cursor), RequestHeaders::default(), &RUNNING);
    (collector, slot)
}

/// The key of the entity `entity`, as the broker served it.
pub(crate) fn key_of(entity: &Value) -> EntityKey {
    EntityKey::of(entity.as_object().unwrap()).unwrap()
}

/// `entities`, each seen at the modification time given for it.
pub(crate) fn seen_at(entities: &[(&Value, &str)]) -> SeenEntities<EntityKey> {
    let mut seen = SeenEntities::default();
    for (entity, time) in entities {
        seen.insert(key_of(entity), DateTime::parse_from_rfc3339(time).unwrap().to_utc());
    }
    seen
}

/// A collector of `broker` with the settings `settings`, for an input of one mapping, with the
/// input's request headers `headers`, that stops once `shutdown` is set.
pub(crate) fn collector(broker: &MockBroker, settings: &str, headers: RequestHeaders, shutdown: &'static AtomicBool) -> Box<NgsiV2Collector> {
    collector_of(broker, settings, &[], None, headers, shutdown)
}

/// A collector of `broker` with the settings `settings`, for an input of one mapping, with no
/// request headers, that nobody stops.
pub(crate) fn plain_collector(broker: &MockBroker, settings: &str) -> Box<NgsiV2Collector> {
    collector(broker, settings, RequestHeaders::default(), &RUNNING)
}

/// A collector of `broker` with the settings `settings`, for an input whose mappings route the
/// collections `collections`, with no request headers, that nobody stops.
pub(crate) fn routing_collector(broker: &MockBroker, settings: &str, collections: &[&str]) -> Box<NgsiV2Collector> {
    collector_of(broker, settings, collections, None, RequestHeaders::default(), &RUNNING)
}

/// Runs `collector`, which nobody stops, in a scratch folder of its own, returning the findings it
/// collected with, or how it failed, every payload it sent, and the scratch folder, which holds what
/// it wrote until it is dropped.
pub(crate) fn collect(collector: Box<NgsiV2Collector>) -> (Result<NgsiV2Findings, CollectorError>, Vec<FilePayload>, TempDir) {
    let (result, payloads, scratch) = collect_to_end(collector);
    let findings = result.map(|end| match end {
        CollectionEnd::Collected(CollectionFindings::NgsiV2(findings)) => *findings,
        CollectionEnd::Collected(CollectionFindings::Files | CollectionFindings::SensorThings(_)) => {
            panic!("an NGSI-v2 collector collected something else")
        }
        CollectionEnd::Stopped => panic!("a collector nobody stops was stopped"),
    });
    (findings, payloads, scratch)
}
