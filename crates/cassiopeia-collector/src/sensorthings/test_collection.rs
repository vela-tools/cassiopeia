//! What the SensorThings collector's tests share: a collector of a mock server, and the findings it
//! collected with.

use crate::{
    collection_end::CollectionEnd,
    collection_findings::CollectionFindings,
    cursor_cycle::CursorCycle,
    downloader::Downloader,
    error::CollectorError,
    sensorthings::{collection_findings::SensorThingsFindings, collector::SensorThingsCollector, unread_check::UnreadCheck},
    test_collection::{RUNNING, collect_to_end},
};
use cassiopeia_common::{cycle_start::CycleStart, masked_url::MaskedUrl, max_body_size::MaxBodySize, request_header::RequestHeaders, user_agent::UserAgent};
use cassiopeia_ir::payload::FilePayload;
use cassiopeia_sensorthings::{service::SensorThingsService, service_root::ServiceRoot};
use cassiopeia_sensorthings_cursor::{cursor_update::CursorUpdate, positions::Positions};
use chrono::DateTime;
use mockito::ServerGuard;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;
use url::Url;

/// The service root of the mock server, `{server}/v1.1`.
pub(crate) fn root(server: &ServerGuard) -> ServiceRoot {
    ServiceRoot::try_from(Url::parse(&format!("{}/v1.1", server.url())).unwrap()).unwrap()
}

/// The mock server's service root as the source a finding of its read names.
pub(crate) fn source(server: &ServerGuard) -> MaskedUrl {
    MaskedUrl::plain(root(server).into())
}

/// The start of the cycle every test collects in, 2026-11-12T10:00:00Z.
pub(crate) fn cycle_start() -> CycleStart {
    CycleStart::at(DateTime::parse_from_rfc3339("2026-11-12T10:00:00Z").unwrap().to_utc())
}

/// A collector of the mock server's root with the settings `settings` and the request headers
/// `headers`, in a cycle after the run's check for unread `MultiDatastreams`, that stops once
/// `shutdown` is set.
pub(crate) fn collector(server: &ServerGuard, settings: &str, headers: RequestHeaders, shutdown: &'static AtomicBool) -> Box<SensorThingsCollector> {
    limited_collector(server, settings, headers, MaxBodySize::default(), shutdown)
}

/// A collector like [`collector`] that reads no response body past `maximum`.
pub(crate) fn limited_collector(
    server: &ServerGuard,
    settings: &str,
    headers: RequestHeaders,
    maximum: MaxBodySize,
    shutdown: &'static AtomicBool,
) -> Box<SensorThingsCollector> {
    let downloader = Downloader::new(UserAgent::from("cassiopeia/test".to_owned()), headers, maximum, shutdown);
    let service = SensorThingsService::new(root(server), serde_json::from_str(settings).unwrap());
    Box::new(SensorThingsCollector::new(
        service,
        None,
        UnreadCheck::Done,
        cycle_start(),
        downloader,
        shutdown,
    ))
}

/// A collector of the mock server's root with the settings `settings`, in the cycle that checks for
/// unread `MultiDatastreams`, that nobody stops.
pub(crate) fn checking_collector(server: &ServerGuard, settings: &str) -> Box<SensorThingsCollector> {
    let downloader = Downloader::new(
        UserAgent::from("cassiopeia/test".to_owned()),
        RequestHeaders::default(),
        MaxBodySize::default(),
        &RUNNING,
    );
    let service = SensorThingsService::new(root(server), serde_json::from_str(settings).unwrap());
    Box::new(SensorThingsCollector::new(service, None, UnreadCheck::Due, cycle_start(), downloader, &RUNNING))
}

/// A collector of the mock server's root with the settings `settings`, resuming from `cursor`, that
/// nobody stops.
pub(crate) fn resuming_collector(server: &ServerGuard, settings: &str, cursor: CursorCycle<Positions, CursorUpdate>) -> Box<SensorThingsCollector> {
    let downloader = Downloader::new(
        UserAgent::from("cassiopeia/test".to_owned()),
        RequestHeaders::default(),
        MaxBodySize::default(),
        &RUNNING,
    );
    let service = SensorThingsService::new(root(server), serde_json::from_str(settings).unwrap());
    Box::new(SensorThingsCollector::new(
        service,
        Some(cursor),
        UnreadCheck::Done,
        cycle_start(),
        downloader,
        &RUNNING,
    ))
}

/// Runs `collector`, which nobody stops, in a scratch folder of its own, returning the findings it
/// collected with, or how it failed, every payload it sent, and the scratch folder, which holds what
/// it wrote until it is dropped.
pub(crate) fn collect(collector: Box<SensorThingsCollector>) -> (Result<SensorThingsFindings, CollectorError>, Vec<FilePayload>, TempDir) {
    let (result, payloads, scratch) = collect_to_end(collector);
    let findings = result.map(|end| match end {
        CollectionEnd::Collected(CollectionFindings::SensorThings(findings)) => findings,
        CollectionEnd::Collected(CollectionFindings::Files | CollectionFindings::NgsiV2(_)) => panic!("a SensorThings collector collected something else"),
        CollectionEnd::Stopped => panic!("a collector nobody stops was stopped"),
    });
    (findings, payloads, scratch)
}
