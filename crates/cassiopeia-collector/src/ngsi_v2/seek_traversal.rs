use crate::{
    error::CollectorError,
    ngsi_v2::{
        collection_findings::NgsiV2Findings,
        forwarding_negotiation::{ensure_kept_to_own_entities, first_page},
        page_read::read_page,
        remembered_entities::RememberedEntities,
        tenancy_headers::tenancy_headers,
        undated_count::UndatedCount,
        unreported_path_count::UnreportedPathCount,
    },
    paced_requests::PacedRequests,
    snapshot_failure::unwritable,
};
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    paging::{
        page_end::{NextPage, page_end},
        page_position::PagePosition,
    },
    request::{entities_request::entities_request, forwarding_guard::ForwardingGuard},
    selection::read_selection::Selection,
    snapshot::{entity_line::EntityLine, writer::SnapshotWriter},
};
use std::{io::Write, path::Path};

/// Reads every entity `selection` asks for of `broker`'s tenant into `snapshot`, after its header,
/// page by page, and returns what the read found that the cycle carries on past.
///
/// The read seeks by creation time rather than skipping by offset, as
/// [`page_end`] decides after each page, and writes each entity of a page except one it remembers
/// having written. One page is held in memory at a time. The requests carry the input's headers, and
/// beside them the tenancy headers: the tenant of the broker's settings, and the service paths of
/// `selection`.
///
/// The read keeps to the broker's own entities as its first request decides ([`first_page`]). A read
/// made without `options=skipForwarding` asks the broker again for its registrations once it has left
/// its pages other than by a stop or a failure, so a registration made during the read fails it
/// before the snapshot is finished.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] when a tenancy header cannot be written, every error
/// [`first_page`], [`read_page`] and [`ensure_kept_to_own_entities`] return, and
/// [`CollectorError::Io`] when the snapshot at `path` cannot be written.
pub(crate) fn read_current<W: Write>(
    broker: &NgsiV2Broker,
    selection: &Selection,
    mut requests: PacedRequests,
    mut snapshot: SnapshotWriter<W>,
    path: &Path,
) -> Result<NgsiV2Findings, CollectorError> {
    let settings = broker.settings();
    let headers = tenancy_headers(settings.tenant(), selection.service_paths())?;
    let request = |position: &PagePosition, guard: ForwardingGuard| entities_request(broker.root(), selection, position, settings.page_size(), guard);
    let mut undated = UndatedCount::default();
    let mut unreported_paths = UnreportedPathCount::of_read(selection);
    let mut remembered = RememberedEntities::default();
    let mut position = PagePosition::default();
    let (guard, mut page) = first_page(broker, &mut requests, &headers, |guard| request(&position, guard))?;
    loop {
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
        page = read_page(&mut requests, request(&position, guard), &headers)?;
    }
    ensure_kept_to_own_entities(guard, broker, &mut requests)?;
    snapshot.finish().map_err(unwritable(path))?;
    Ok(NgsiV2Findings::new(
        undated.into_finding(broker.root()),
        unreported_paths.into_finding(broker.root()),
    ))
}
