//! A broker the incremental end-to-end runs read: it holds versions of entities, each from a cycle
//! on, and answers each request of a read with the entities the request's bounds, types, limit and
//! offset select, ordered by `dateModified`, as a broker applies them; and a destination broker that
//! keeps what each cycle sent it.

use crate::end_to_end::ngsi_v2_fixtures::{EVERY_TYPE, madrid_air_entities, mappings};
use cassiopeia_ngsi_v2::{api_root::ApiRoot, tenancy::tenant::Tenant};
use cassiopeia_ngsi_v2_cursor::{committed_cursor::CommittedCursor, cursor_store::NgsiV2CursorStore};
use chrono::{DateTime, Utc};
use mockito::{Matcher, Mock, Request, Server, ServerGuard};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use url::Url;

/// One version of an entity a broker holds: the first cycle that sees it, and the entity as served.
struct Version {
    from_cycle: usize,
    entity: Value,
}

/// The instant `text` names.
pub(super) fn instant(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text).unwrap().to_utc()
}

/// When `entity` was last modified, as its builtin `dateModified` says.
fn modified(entity: &Value) -> DateTime<Utc> {
    instant(entity["dateModified"]["value"].as_str().unwrap())
}

/// The `dateModified` bounds of the request `path_and_query`: the start, when it has one, and the
/// end.
fn modified_bounds(path_and_query: &str) -> (Option<DateTime<Utc>>, DateTime<Utc>) {
    let q = query(path_and_query).remove("q").unwrap();
    let start = q.split(';').find_map(|statement| statement.strip_prefix("dateModified>=")).map(instant);
    let end = q.split(';').find_map(|statement| statement.strip_prefix("dateModified<")).map(instant);
    (start, end.unwrap())
}

/// The parameters of the request `path_and_query`, decoded.
fn query(path_and_query: &str) -> BTreeMap<String, String> {
    Url::parse(&format!("http://broker{path_and_query}"))
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

/// The page `versions` give the request `path_and_query` in the cycle `cycle`: the newest version of
/// each entity seen by then, of the types the request selects, modified within its bounds, ordered by
/// `dateModified`, id and type, past its offset and up to its limit.
fn page(versions: &[Version], cycle: usize, path_and_query: &str) -> Value {
    let parameters = query(path_and_query);
    let (start, end) = modified_bounds(path_and_query);
    let types: Option<Vec<&str>> = parameters.get("type").map(|types| types.split(',').collect());
    let limit: usize = parameters["limit"].parse().unwrap();
    let offset: usize = parameters.get("offset").map_or(0, |offset| offset.parse().unwrap());
    let newest: BTreeMap<&str, &Value> = versions
        .iter()
        .filter(|version| version.from_cycle <= cycle)
        .map(|version| (version.entity["id"].as_str().unwrap(), &version.entity))
        .collect();
    let mut selected: Vec<&Value> = newest
        .into_values()
        .filter(|entity| types.as_ref().is_none_or(|types| types.contains(&entity["type"].as_str().unwrap())))
        .filter(|entity| start.is_none_or(|start| start <= modified(entity)) && modified(entity) < end)
        .collect();
    selected.sort_by_key(|entity| (modified(entity), entity["id"].as_str().unwrap(), entity["type"].as_str().unwrap()));
    Value::Array(selected.into_iter().skip(offset).take(limit).cloned().collect())
}

/// A broker of the tenant `smartcity` that holds versions of entities and answers every entities
/// request as a broker applies its bounds, recording each request.
///
/// Every entities request starts a cycle: a run that reads it in pages of the default size makes
/// one request per cycle, so a version held from cycle 2 on is what the second cycle, or the second
/// run, that reads the broker sees.
pub(super) struct ModifiedBroker {
    server: ServerGuard,
    versions: Arc<Mutex<Vec<Version>>>,
    cycles: Arc<AtomicUsize>,
    answered: Arc<Mutex<Vec<String>>>,
    _mock: Mock,
}

impl ModifiedBroker {
    /// A broker that holds nothing yet, raising `stop` as it answers its first request, when given.
    pub(super) fn new(stop: Option<&'static AtomicBool>) -> ModifiedBroker {
        let mut server = Server::new();
        let versions: Arc<Mutex<Vec<Version>>> = Arc::default();
        let cycles: Arc<AtomicUsize> = Arc::default();
        let answered: Arc<Mutex<Vec<String>>> = Arc::default();
        let mock = {
            let (versions, cycles, answered) = (Arc::clone(&versions), Arc::clone(&cycles), Arc::clone(&answered));
            server
                .mock("GET", Matcher::Regex(r"^/v2/entities\?".to_owned()))
                .match_header("fiware-service", "smartcity")
                .with_body_from_request(move |request: &Request| {
                    let path = request.path_and_query().to_owned();
                    let cycle = cycles.fetch_add(1, Ordering::SeqCst) + 1;
                    let answer = page(&versions.lock().unwrap(), cycle, &path);
                    answered.lock().unwrap().push(path);
                    if let Some(stop) = stop
                        && cycle == 1
                    {
                        stop.store(true, Ordering::SeqCst);
                    }
                    answer.to_string().into_bytes()
                })
                .create()
        };
        ModifiedBroker {
            server,
            versions,
            cycles,
            answered,
            _mock: mock,
        }
    }

    /// A broker that holds E1 to E5 of `madrid-air-current.jsonl` from the first cycle on.
    pub(super) fn madrid_air() -> ModifiedBroker {
        let broker = ModifiedBroker::new(None);
        for entity in madrid_air_entities() {
            broker.hold(1, entity);
        }
        broker
    }

    /// Holds `entity` from the cycle `from_cycle` on, in place of an earlier version of it.
    pub(super) fn hold(&self, from_cycle: usize, entity: Value) {
        self.versions.lock().unwrap().push(Version { from_cycle, entity });
    }

    /// The broker's API root, `{server}/v2`.
    pub(super) fn root(&self) -> ApiRoot {
        ApiRoot::try_from(Url::parse(&format!("{}/v2", self.server.url())).unwrap()).unwrap()
    }

    /// The input that reads the broker's tenant `smartcity` incrementally through the cursor
    /// `madrid-air`, routing each entity type to its mapping fixture, whose `ngsiV2` settings add
    /// `settings`, each member preceded by a comma.
    pub(super) fn declared(&self, settings: &str) -> String {
        self.declared_with(settings, &mappings(&EVERY_TYPE))
    }

    /// The input of [`ModifiedBroker::declared`] with the mappings `mappings`, as a manifest writes
    /// its `mapping` or `mappings` member's value after the member's name.
    pub(super) fn declared_with(&self, settings: &str, mappings: &str) -> String {
        format!(
            r#"{{ source: "{}/v2", format: "ngsi-v2", ngsiV2: {{ tenant: "smartcity", read: {{ incremental: {{ cursor: "madrid-air" }} }}{settings} }}, mappings: {mappings} }}"#,
            self.server.url()
        )
    }

    /// The start of the range of every request answered, in order, when it has one.
    pub(super) fn starts(&self) -> Vec<Option<DateTime<Utc>>> {
        self.answered.lock().unwrap().iter().map(|request| modified_bounds(request).0).collect()
    }

    /// The end of the range of every request answered, in order.
    pub(super) fn ends(&self) -> Vec<DateTime<Utc>> {
        self.answered.lock().unwrap().iter().map(|request| modified_bounds(request).1).collect()
    }

    /// The `type` parameter of every request answered, in order, when it has one.
    pub(super) fn types(&self) -> Vec<Option<String>> {
        self.answered.lock().unwrap().iter().map(|request| query(request).remove("type")).collect()
    }

    /// The path and query of every request answered, in order, as it was sent.
    pub(super) fn requests(&self) -> Vec<String> {
        self.answered.lock().unwrap().clone()
    }

    /// How many requests the broker answered.
    pub(super) fn answered(&self) -> usize {
        self.answered.lock().unwrap().len()
    }

    /// What the cursor `madrid-air` of the broker holds in `cursors`, once no run holds it.
    pub(super) fn committed(&self, cursors: &Path) -> CommittedCursor {
        self.open_cursor(cursors).committed().unwrap()
    }

    /// The cursor `madrid-air` of the broker's tenant `smartcity` in `cursors`, opened.
    pub(super) fn open_cursor(&self, cursors: &Path) -> NgsiV2CursorStore {
        let tenant = Tenant::try_from("smartcity".to_owned()).unwrap();
        NgsiV2CursorStore::open(cursors, "madrid-air".parse().unwrap(), self.root(), Some(tenant)).unwrap()
    }

    /// A destination broker whose `endpoint`, a path pattern, answers `500` while this broker is in
    /// its cycle `failing`, when given, and `201` otherwise, keeping the body of every request it
    /// accepts with the cycle it came in.
    pub(super) fn destination(&self, endpoint: &str, failing: Option<usize>) -> Destination {
        let mut server = Server::new();
        let accepted: Arc<Mutex<Vec<(usize, Value)>>> = Arc::default();
        let (cycles, kept) = (Arc::clone(&self.cycles), Arc::clone(&accepted));
        let mock = server
            .mock("POST", Matcher::Regex(endpoint.to_owned()))
            .with_status_code_from_request(move |request: &Request| {
                let cycle = cycles.load(Ordering::SeqCst);
                if failing == Some(cycle) {
                    return 500;
                }
                kept.lock().unwrap().push((cycle, serde_json::from_slice(request.body().unwrap()).unwrap()));
                201
            })
            .create();
        Destination { server, accepted, _mock: mock }
    }
}

/// A destination broker the test serves, and the body of every request it accepted, with the cycle
/// of the broker read that it came in.
pub(super) struct Destination {
    server: ServerGuard,
    accepted: Arc<Mutex<Vec<(usize, Value)>>>,
    _mock: Mock,
}

impl Destination {
    /// The `output` object of a manifest that writes to this broker with `members` beside its target
    /// and URL, each preceded by a comma.
    pub(super) fn output(&self, members: &str) -> String {
        format!(r#"{{ target: "context-broker", url: "{}/"{members} }}"#, self.server.url())
    }

    /// Every entity the bodies the broker accepted in the cycle `cycle` hold, in order: an upsert's
    /// body is an array of entities, a temporal request's one entity.
    pub(super) fn sent_in(&self, cycle: usize) -> Vec<Value> {
        self.accepted
            .lock()
            .unwrap()
            .iter()
            .filter(|(accepted, _)| *accepted == cycle)
            .flat_map(|(_, body)| body.as_array().cloned().unwrap_or_else(|| vec![body.clone()]))
            .collect()
    }
}

/// `entity` as modified at `modified`, with the attribute `name` holding `value`.
pub(super) fn changed(mut entity: Value, modified: &str, name: &str, value: Value) -> Value {
    entity["dateModified"]["value"] = json!(modified);
    entity[name]["value"] = value;
    entity
}
