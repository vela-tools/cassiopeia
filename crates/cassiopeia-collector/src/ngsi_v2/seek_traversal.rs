use crate::{
    downloader::Downloader,
    error::CollectorError,
    ngsi_v2::{
        collection_findings::NgsiV2Findings,
        remembered_entities::RememberedEntities,
        tenancy_headers::tenancy_headers,
        undated_count::UndatedCount,
        unreported_path_count::UnreportedPathCount,
    },
    request_pacing::RequestPacing,
    snapshot_failure::unwritable,
    stop_check::StopCheck,
};
use cassiopeia_common::{masked_url::MaskedUrl, request_header::RequestHeaders};
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    paging::{
        entity_page::EntityPage,
        page_end::{NextPage, page_end},
        page_position::PagePosition,
    },
    request::{entities_request::entities_request, error_answer::ErrorAnswer},
    selection::read_selection::Selection,
    snapshot::{entity_line::EntityLine, writer::SnapshotWriter},
};
use http::StatusCode;
use std::{io::Write, path::Path};
use url::Url;

/// Reads every entity `selection` asks for of `broker`'s tenant into `snapshot`, after its header,
/// page by page, and returns what the read found that the cycle carries on past.
///
/// The read seeks by creation time rather than skipping by offset, as
/// [`page_end`] decides after each page, and writes each entity of a page except one it remembers
/// having written. One page is held in memory at a time. Before each request it fails once the run is
/// being stopped, then waits its turn. The requests carry the input's headers, and beside them the
/// tenancy headers: the tenant of the broker's settings, and the service paths of `selection`.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] when a tenancy header cannot be written,
/// [`CollectorError::Interrupted`] once the run is being stopped,
/// [`CollectorError::SkipForwardingUnknown`] when the broker refuses `options=skipForwarding`,
/// [`CollectorError::NgsiV2Page`] for a body that is no page of entities, every error
/// [`Downloader::fetch`] returns, and [`CollectorError::Io`] when the snapshot at `path` cannot be
/// written.
pub(crate) fn read_current<W: Write>(
    broker: &NgsiV2Broker,
    selection: &Selection,
    mut downloader: Downloader,
    stop: &StopCheck,
    mut snapshot: SnapshotWriter<W>,
    path: &Path,
) -> Result<NgsiV2Findings, CollectorError> {
    let settings = broker.settings();
    let headers = tenancy_headers(settings.tenant(), selection.service_paths())?;
    // A current read waits nothing between its requests.
    let mut pacing = RequestPacing::new(None);
    let mut undated = UndatedCount::default();
    let mut unreported_paths = UnreportedPathCount::of_read(selection);
    let mut remembered = RememberedEntities::default();
    let mut position = PagePosition::default();
    loop {
        stop.ensure_running()?;
        stop.wait_turn(&mut pacing)?;
        let request = entities_request(broker.root(), selection, &position, settings.page_size());
        let page = read_page(&mut downloader, request, &headers)?;
        let end = page_end(&position, settings.page_size(), page.entities());
        for entity in page.into_entities() {
            if remembered.holds(entity.key()) {
                continue;
            }
            undated.written(&entity);
            unreported_paths.written(&entity);
            snapshot.entity(&EntityLine::new(entity.into_served())).map_err(unwritable(path))?;
        }
        let (next, page_undated) = end.into_parts();
        remembered.add_undated(page_undated);
        position = match next {
            NextPage::ReadEnds => break,
            NextPage::SeekFrom { position, noted } => {
                remembered.note(noted);
                position
            }
            NextPage::SkipFurther(position) => position,
        };
    }
    snapshot.finish().map_err(unwritable(path))?;
    Ok(NgsiV2Findings::new(
        undated.into_finding(broker.root()),
        unreported_paths.into_finding(broker.root()),
    ))
}

/// Requests the page at `request` with `headers` beside the downloader's own, and reads its body.
///
/// # Errors
///
/// Returns [`CollectorError::SkipForwardingUnknown`] when the broker refuses `options=skipForwarding`
/// as an option it does not know, every other error [`Downloader::fetch`] returns, and
/// [`CollectorError::NgsiV2Page`] for a body that is no page of entities.
fn read_page(downloader: &mut Downloader, request: Url, headers: &RequestHeaders) -> Result<EntityPage, CollectorError> {
    // The downloader names the request in a failure, while the read keeps it to name a page it
    // cannot read. A request holds no secret: the API root reads none from the environment.
    let fetched = match downloader.fetch(&MaskedUrl::plain(request.clone()), headers) {
        Ok(fetched) => fetched,
        Err(error) if refuses_skip_forwarding(&error) => return Err(CollectorError::SkipForwardingUnknown { url: Box::new(request) }),
        Err(error) => return Err(error),
    };
    EntityPage::from_body(fetched.bytes()).map_err(|defect| CollectorError::NgsiV2Page {
        url: Box::new(request),
        defect,
    })
}

/// Whether `error` is a broker's `400` that refuses an `options` value it does not know: a broker
/// older than Orion 3.1.0 answers `options=skipForwarding` so.
fn refuses_skip_forwarding(error: &CollectorError) -> bool {
    matches!(
        error,
        CollectorError::HttpStatus { status, body, .. }
            if *status == StatusCode::BAD_REQUEST && ErrorAnswer::read(body.bytes()).is_some_and(|answer| answer.refuses_an_option())
    )
}
