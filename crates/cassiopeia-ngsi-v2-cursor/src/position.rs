use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_ngsi_v2::{entity::entity_key::EntityKey, request::modified_range::reach_back_instant};
use cassiopeia_time_point::lookback::Lookback;
use chrono::{DateTime, Utc};
use getset::{CopyGetters, Getters};

/// How far an incremental read has read a broker's selected entities: the read position a cursor
/// keeps.
#[derive(Debug, Clone, PartialEq, Eq, CopyGetters, Getters)]
pub struct Position {
    /// The latest modification time among the entities the read has written.
    #[getset(get_copy = "pub")]
    high_water: DateTime<Utc>,
    /// The entities written whose modification time is at or after the reach-back instant of the
    /// high-water mark, each with that time.
    #[getset(get = "pub")]
    seen: SeenEntities<EntityKey>,
}

impl Position {
    /// The position whose high-water mark is `high_water` and which has seen `seen`, as a store
    /// holds it.
    #[must_use]
    pub const fn new(high_water: DateTime<Utc>, seen: SeenEntities<EntityKey>) -> Position {
        Position { high_water, seen }
    }

    /// The first position of a read that wrote `written`, with `lookback`: its high-water mark is the
    /// latest of them. `None` when the read wrote none, so the next read starts as this one did.
    pub(crate) fn first(written: SeenEntities<EntityKey>, lookback: Lookback) -> Option<Position> {
        let mut position = Position {
            high_water: written.latest()?,
            seen: SeenEntities::default(),
        };
        position.advance(written, lookback);
        Some(position)
    }

    /// Moves the position past `written`, the entities a read with `lookback` wrote: the high-water
    /// mark becomes the later of itself and their latest time, and the position sees what it saw and
    /// what was written, an entity written again at the modification time it was written with, then
    /// only those at or after the reach-back instant of the new mark.
    ///
    /// The high-water mark never moves back: a change stored late is remembered as seen, behind it.
    pub(crate) fn advance(&mut self, written: SeenEntities<EntityKey>, lookback: Lookback) {
        self.high_water = self.seen.advance(self.high_water, written, |mark| reach_back_instant(mark, lookback));
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        position::Position,
        test_cursor::{at, key, minute, seen},
    };
    use cassiopeia_cursor_store::seen_entities::SeenEntities;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_update_moves_the_mark_forward_only() {
        let mut held = Position::new(at("10:00:00"), seen(&[("A", "10:00:00")]));
        held.advance(seen(&[("B", "09:59:30")]), minute());

        assert_eq!(held.high_water(), at("10:00:00"));
        assert_eq!(held.seen(), &seen(&[("A", "10:00:00"), ("B", "09:59:30")]));
    }

    #[test]
    fn an_update_keeps_what_was_seen_within_the_lookback() {
        let mut held = Position::new(at("09:58:10"), seen(&[("A", "09:58:10"), ("B", "09:57:30")]));
        held.advance(seen(&[("C", "09:59:41.512")]), minute());

        assert_eq!(held.high_water(), at("09:59:41.512"));
        assert_eq!(held.seen(), &seen(&[("C", "09:59:41.512")]));
    }

    #[test]
    fn an_entity_written_again_is_seen_at_its_new_time() {
        let mut held = Position::new(at("09:58:10"), seen(&[("A", "09:58:10")]));
        held.advance(seen(&[("A", "09:58:50")]), minute());

        assert_eq!(held.high_water(), at("09:58:50"));
        assert_eq!(held.seen(), &seen(&[("A", "09:58:50")]));
    }

    #[test]
    fn an_entity_written_again_for_an_earlier_time_is_seen_at_it_behind_the_mark() {
        let mut held = Position::new(at("09:59:41.512"), seen(&[("A", "09:59:41.512")]));
        held.advance(seen(&[("A", "09:59:41.200")]), minute());

        assert_eq!(held.high_water(), at("09:59:41.512"));
        assert_eq!(held.seen(), &seen(&[("A", "09:59:41.200")]));
    }

    #[test]
    fn a_first_position_is_marked_at_the_latest_entity_written() {
        let first = Position::first(seen(&[("E3", "09:00:00"), ("E2", "09:58:10.004"), ("E1", "09:59:41.512")]), minute()).unwrap();

        assert_eq!(first.high_water(), at("09:59:41.512"));
        assert_eq!(first.seen(), &seen(&[("E1", "09:59:41.512")]));
    }

    #[test]
    fn a_read_that_wrote_nothing_has_no_first_position() {
        assert_eq!(Position::first(SeenEntities::default(), minute()), None);
    }

    #[test]
    fn entity_keys_with_and_without_a_path_are_distinct() {
        let mut both = seen(&[]);
        both.insert(key("d-17", Some("/Madrid/Devices")), at("09:58:10"));
        both.insert(key("d-17", None), at("09:58:10"));

        assert_eq!(both.len(), 2);
    }
}
