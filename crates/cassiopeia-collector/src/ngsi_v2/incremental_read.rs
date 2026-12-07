use crate::{
    cursor_cycle::CursorCycle,
    error::CollectorError,
    ngsi_v2::{
        collection_findings::NgsiV2Findings,
        cursor_selection_changed::CursorSelectionChanged,
        entity_sink::EntitySink,
        position_record::ResumedPosition,
        seek_traversal::read_entities,
    },
    paced_requests::PacedRequests,
};
use cassiopeia_common::cycle_start::CycleStart;
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    request::read_span::ReadSpan,
    selection::{canonical_selection::CanonicalSelection, read_selection::Selection},
    settings::incremental_read::IncrementalRead,
};
use cassiopeia_ngsi_v2_cursor::{
    committed_cursor::CommittedCursor,
    cursor_update::{CursorUpdate, PositionChange},
    position::Position,
};
use std::io::Write;

/// Reads into `sink` the entities `selection` asks for of `broker`'s tenant modified since the
/// position `cursor` committed, as `incremental` says, in the cycle that started at `cycle_start`,
/// and leaves the update of the position in the cursor's slot once the whole read has succeeded.
///
/// When the selection the cursor recorded differs from `selection`, the read ignores the position:
/// it starts at the initial point, or from nothing without one, the update replaces the position, and the findings record the
/// change. A cursor that recorded no selection, as a new one, has none to differ from. Otherwise the
/// read starts a lookback behind the position's mark, drops what the position has seen unchanged, and
/// the update moves the position on. Either way the update carries `selection`, and every read that
/// succeeds leaves its update, even one that wrote nothing, so a changed selection is recorded.
///
/// # Errors
///
/// Returns every error [`read_entities`] returns. The slot is then left empty.
pub(crate) fn read_incremental<W: Write>(
    broker: &NgsiV2Broker,
    selection: &Selection,
    incremental: &IncrementalRead,
    cursor: CursorCycle<CommittedCursor, CursorUpdate>,
    cycle_start: CycleStart,
    requests: PacedRequests,
    sink: EntitySink<'_, W>,
) -> Result<NgsiV2Findings, CollectorError> {
    let (committed, slot) = cursor.into_parts();
    let canonical = CanonicalSelection::from(selection);
    let (position, change) = resumed(committed, &canonical);
    let span = ReadSpan::Modified(incremental.range(position.as_ref().map(Position::high_water), cycle_start.instant()));
    let mut record = ResumedPosition::new(position.as_ref().map(Position::seen));
    let findings = read_entities(broker, selection, &span, &mut record, requests, sink)?;
    slot.fill(CursorUpdate::new(canonical, incremental.lookback(), record.into_written(), change));
    Ok(match change {
        PositionChange::Advance => findings,
        PositionChange::Replace => findings.with_cursor_selection_changed(CursorSelectionChanged::new(
            // The finding names the root and the cursor, while the broker keeps its own.
            broker.root().clone(),
            incremental.cursor().clone(),
        )),
    })
}

/// The position a read of `selection` resumes of `committed`, and what its update does to it: the
/// committed position, moved on, while the cursor recorded `selection` or none; no position,
/// replaced, once it recorded another.
fn resumed(committed: CommittedCursor, selection: &CanonicalSelection) -> (Option<Position>, PositionChange) {
    match committed.into_parts() {
        (Some(_) | None, Some(recorded)) if recorded != *selection => (None, PositionChange::Replace),
        (position, Some(_) | None) => (position, PositionChange::Advance),
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::incremental_read::resumed;
    use cassiopeia_cursor_store::seen_entities::SeenEntities;
    use cassiopeia_ngsi_v2::selection::canonical_selection::CanonicalSelection;
    use cassiopeia_ngsi_v2_cursor::{committed_cursor::CommittedCursor, cursor_update::PositionChange, position::Position};
    use chrono::DateTime;
    use pretty_assertions::assert_eq;

    fn selection(text: &str) -> CanonicalSelection {
        CanonicalSelection::from(Box::<str>::from(text))
    }

    fn position() -> Position {
        Position::new(
            DateTime::parse_from_rfc3339("2026-12-02T09:58:10.004Z").unwrap().to_utc(),
            SeenEntities::default(),
        )
    }

    #[test]
    fn a_position_of_the_same_selection_is_moved_on() {
        let committed = CommittedCursor::new(Some(position()), Some(selection(r#"{"types":["Device"]}"#)));

        assert_eq!(
            resumed(committed, &selection(r#"{"types":["Device"]}"#)),
            (Some(position()), PositionChange::Advance)
        );
    }

    #[test]
    fn a_position_of_another_selection_is_ignored_and_replaced() {
        let committed = CommittedCursor::new(Some(position()), Some(selection(r#"{"types":["Device"]}"#)));

        assert_eq!(
            resumed(committed, &selection(r#"{"types":["Alert","Device"]}"#)),
            (None, PositionChange::Replace)
        );
    }

    #[test]
    fn a_position_a_reset_gave_a_cursor_without_a_selection_is_moved_on() {
        let committed = CommittedCursor::new(Some(position()), None);

        assert_eq!(
            resumed(committed, &selection(r#"{"types":["Device"]}"#)),
            (Some(position()), PositionChange::Advance)
        );
    }

    #[test]
    fn a_new_cursor_has_no_selection_to_differ_from() {
        assert_eq!(
            resumed(CommittedCursor::default(), &selection(r#"{"types":["Device"]}"#)),
            (None, PositionChange::Advance)
        );
    }
}
