use crate::{
    error::CollectorError,
    limit_reached::LimitReached,
    ngsi_v2::{
        collection_findings::NgsiV2Findings,
        entity_sink::EntitySink,
        forwarding_negotiation::{ensure_kept_to_own_entities, first_page},
        page_read::read_page,
        position_record::PositionRecord,
        read_bounds::{PageTally, ReadBounds},
        remembered_entities::RememberedEntities,
        tenancy_headers::tenancy_headers,
    },
    paced_requests::PacedRequests,
};
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    paging::{
        entity_page::EntityPage,
        page_end::{NextPage, page_end},
        page_position::PagePosition,
    },
    request::{entities_request::entities_request, forwarding_guard::ForwardingGuard, read_span::ReadSpan},
    selection::read_selection::Selection,
};
use std::{io::Write, ops::ControlFlow};

/// Reads every entity `selection` asks for of `broker`'s tenant within `span` into `sink`, page by
/// page, keeping `record` of the position the read resumes and reaches, and returns what the read
/// found that the cycle carries on past.
///
/// The read seeks by the key of `span` rather than skipping by offset, as [`page_end`] decides after
/// each page, from where `span` starts. It writes each entity of a page except one it remembers having
/// written, and one `record` says the position it resumes has seen unchanged. One page is held in
/// memory at a time. The requests carry the input's headers, and beside them the tenancy headers: the
/// tenant of the broker's settings, and the service paths of `selection`.
///
/// The read keeps to the broker's own entities as its first request decides ([`first_page`]). A read
/// made without `options=skipForwarding` asks the broker again for its registrations once it has left
/// its pages other than by a stop or a failure, so a registration made during the read fails it
/// before the snapshot is finished.
///
/// The read stops at the first collection limit of the broker's settings it meets, and the cycle
/// carries on with what it wrote ([`ReadBounds`]). A page is a request answered with a page of
/// entities: the first request a broker refuses the option in and the registrations requests are no
/// page, and neither is a page whose every entity the read dropped as seen. Every request waits its
/// turn as `requests` paces them.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] when a tenancy header cannot be written, and every error
/// [`first_page`], [`read_page`], [`ensure_kept_to_own_entities`], [`EntitySink::write`] and
/// [`EntitySink::finish`] return.
pub(crate) fn read_entities<W: Write>(
    broker: &NgsiV2Broker,
    selection: &Selection,
    span: &ReadSpan,
    record: &mut impl PositionRecord,
    mut requests: PacedRequests,
    mut sink: EntitySink<'_, W>,
) -> Result<NgsiV2Findings, CollectorError> {
    let settings = broker.settings();
    let key = span.key();
    let headers = tenancy_headers(settings.tenant(), selection.service_paths())?;
    let request = |position: &PagePosition, guard: ForwardingGuard| entities_request(broker.root(), selection, span, position, settings.page_size(), guard);
    // A finding names the read's source, while the stop check keeps its own.
    let mut bounds = ReadBounds::new(requests.stop().source().clone(), settings.limits());
    let mut remembered = RememberedEntities::default();
    let mut position = span.first_position();
    let (guard, mut page) = first_page(broker, &mut requests, &headers, key, |guard| request(&position, guard))?;
    let limit_reached = loop {
        let (next, page_undated) = page_end(&position, settings.page_size(), page.entities()).into_parts();
        let tally = match write_page(page, &remembered, record, &mut bounds, &mut sink)? {
            ControlFlow::Break(reached) => break Some(reached),
            ControlFlow::Continue(tally) => tally,
        };
        bounds.page(tally);
        remembered.add_undated(page_undated);
        let Some(next) = next_position(next, &mut remembered) else {
            break None;
        };
        position = next;
        if let ControlFlow::Break(reached) = bounds.before_request(|| request(&position, guard)) {
            break Some(reached);
        }
        page = read_page(&mut requests, request(&position, guard), &headers, key)?;
    };
    ensure_kept_to_own_entities(guard, broker, &mut requests)?;
    sink.finish(broker.root(), key, limit_reached)
}

/// Writes into `sink` each entity of `page` that `remembered` does not hold and `record` has not
/// seen, in the order served, counting each in `bounds` and recording it in `record`, and returns how
/// the page counts toward the page limit, or breaks with the finding that the entity limit stopped
/// the read once an entity is past it.
///
/// # Errors
///
/// Returns every error [`EntitySink::write`] returns.
fn write_page<W: Write>(
    page: EntityPage,
    remembered: &RememberedEntities,
    record: &mut impl PositionRecord,
    bounds: &mut ReadBounds,
    sink: &mut EntitySink<'_, W>,
) -> Result<ControlFlow<LimitReached, PageTally>, CollectorError> {
    let (mut written, mut dropped) = (0_usize, 0_usize);
    for entity in page.into_entities().into_iter().filter(|entity| !remembered.holds(entity.key())) {
        if record.has_seen(&entity) {
            dropped += 1;
            continue;
        }
        if let ControlFlow::Break(reached) = bounds.entity() {
            return Ok(ControlFlow::Break(reached));
        }
        record.record(&entity);
        sink.write(entity)?;
        written += 1;
    }
    let tally = if written == 0 && dropped > 0 {
        PageTally::AllSeen
    } else {
        PageTally::Counted
    };
    Ok(ControlFlow::Continue(tally))
}

/// Where the read's next request starts, once `next` says what follows a page, or none once the read
/// ends. A request that seeks from a later instant returns the entities of that instant again, so
/// they are noted in `remembered`.
fn next_position(next: NextPage, remembered: &mut RememberedEntities) -> Option<PagePosition> {
    match next {
        NextPage::ReadEnds => None,
        NextPage::SeekFrom { position, noted } => {
            remembered.note(noted);
            Some(position)
        }
        NextPage::SkipFurther(position) => Some(position),
    }
}
