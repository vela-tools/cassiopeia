use crate::position::Position;
use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_ngsi_v2::{entity::entity_key::EntityKey, selection::canonical_selection::CanonicalSelection};
use cassiopeia_time_point::lookback::Lookback;
use getset::{CopyGetters, Getters};

/// What one cycle of an incremental read leaves its cursor: the entities it wrote whose modification
/// time is known, the selection it read, and whether it moves the position on or replaces it.
///
/// An update is a value: it changes no store until it is committed, so a cycle that fails or is
/// stopped leaves its cursor where it was. Every update carries the selection, so a position and the
/// selection it is true for are committed together.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters)]
pub struct CursorUpdate {
    /// The selection the cycle read.
    #[getset(get = "pub")]
    selection: CanonicalSelection,
    /// How far behind its high-water mark the position keeps the entities it has seen.
    #[getset(get_copy = "pub")]
    lookback: Lookback,
    /// The entities the cycle wrote whose modification time is known, each with that time.
    #[getset(get = "pub")]
    written: SeenEntities<EntityKey>,
    /// Whether the update moves the position on or replaces it.
    #[getset(get_copy = "pub")]
    change: PositionChange,
}

/// What an update does to the position a cursor holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionChange {
    /// Moves the position on past what was written: the read resumed it, for an unchanged selection.
    Advance,
    /// Replaces the position with what was written: the read started again, for a changed
    /// selection.
    Replace,
}

impl CursorUpdate {
    /// The update of a read of `selection`, with `lookback`, that wrote `written`, and does `change`
    /// to the position.
    #[must_use]
    pub const fn new(selection: CanonicalSelection, lookback: Lookback, written: SeenEntities<EntityKey>, change: PositionChange) -> CursorUpdate {
        CursorUpdate {
            selection,
            lookback,
            written,
            change,
        }
    }

    /// `held`, the position a store holds, after this update, and the selection to record with it,
    /// which is this update's: the position moved on or replaced.
    ///
    /// Moving on past nothing written changes nothing. Replacing with nothing written leaves no
    /// position, so the next read starts at its initial point again. The selection is always given,
    /// so a committed update never leaves a position without the selection it is true for.
    #[must_use]
    pub fn apply(self, held: Option<Position>) -> (Option<Position>, CanonicalSelection) {
        let position = match (self.change, held) {
            (PositionChange::Advance, Some(mut held)) => {
                if !self.written.is_empty() {
                    held.advance(self.written, self.lookback);
                }
                Some(held)
            }
            (PositionChange::Advance, None) | (PositionChange::Replace, Some(_) | None) => Position::first(self.written, self.lookback),
        };
        (position, self.selection)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_update::{CursorUpdate, PositionChange},
        position::Position,
        test_cursor::{at, minute, seen},
    };
    use cassiopeia_cursor_store::seen_entities::SeenEntities;
    use cassiopeia_ngsi_v2::{entity::entity_key::EntityKey, selection::canonical_selection::CanonicalSelection};
    use pretty_assertions::assert_eq;

    fn selection(text: &str) -> CanonicalSelection {
        CanonicalSelection::from(Box::<str>::from(text))
    }

    /// The selection of a read of `types: ["Device"]`.
    fn device() -> CanonicalSelection {
        selection(r#"{"types":["Device"]}"#)
    }

    fn update(written: SeenEntities<EntityKey>, change: PositionChange) -> CursorUpdate {
        CursorUpdate::new(device(), minute(), written, change)
    }

    /// The position whose mark is `high_water` and which has seen `seen`.
    fn holding(high_water: &str, seen: SeenEntities<EntityKey>) -> Position {
        Position::new(at(high_water), seen)
    }

    #[test]
    fn an_empty_update_changes_nothing() {
        let held = Some(holding("09:58:10", seen(&[("A", "09:58:10"), ("B", "09:57:30")])));

        assert_eq!(update(seen(&[]), PositionChange::Advance).apply(held.clone()), (held, device()));
    }

    #[test]
    fn an_update_moves_the_position_on_past_what_was_written() {
        let held = Some(holding("09:58:10", seen(&[("A", "09:58:10"), ("B", "09:57:30")])));

        let after = update(seen(&[("C", "09:59:41")]), PositionChange::Advance).apply(held);

        assert_eq!(after, (Some(holding("09:59:41", seen(&[("C", "09:59:41")]))), device()));
    }

    #[test]
    fn a_first_update_gives_a_first_position_and_records_its_selection() {
        let after = update(seen(&[("E1", "09:59:41.512"), ("E2", "09:58:10.004")]), PositionChange::Advance).apply(None);

        assert_eq!(after, (Some(holding("09:59:41.512", seen(&[("E1", "09:59:41.512")]))), device()));
    }

    #[test]
    fn a_replacing_update_forgets_the_position_it_replaces() {
        let held = Some(holding("10:00:00", seen(&[("A", "10:00:00")])));

        let after = update(seen(&[("B", "09:00:00")]), PositionChange::Replace).apply(held);

        assert_eq!(after, (Some(holding("09:00:00", seen(&[("B", "09:00:00")]))), device()));
    }

    #[test]
    fn a_replacing_update_that_wrote_nothing_leaves_no_position_and_its_selection() {
        let alert = selection(r#"{"q":"severity==high","types":["Alert"]}"#);
        let changed = CursorUpdate::new(alert.clone(), minute(), seen(&[]), PositionChange::Replace);

        assert_eq!(changed.apply(Some(holding("09:58:10", seen(&[("A", "09:58:10")])))), (None, alert));
    }
}
