use crate::position::Position;
use cassiopeia_cursor_store::{reset_target::ResetTarget, seen_entities::SeenEntities};

/// The position a reset to `target` leaves a cursor: none, so the next cycle starts at the input's
/// initial point, or a high-water mark at the target's instant that has seen no entity, so the next
/// cycle reads from a lookback behind it.
///
/// An NGSI-v2 cursor holds one position, so a reset replaces it whole, whatever it held.
pub(crate) fn reset(target: ResetTarget) -> Option<Position> {
    match target {
        ResetTarget::InitialPoint => None,
        ResetTarget::HighWater(instant) => Some(Position::new(instant, SeenEntities::default())),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        position::Position,
        reset::reset,
        test_cursor::{at, seen},
    };
    use cassiopeia_cursor_store::reset_target::ResetTarget;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_reset_to_the_initial_point_leaves_no_position() {
        assert_eq!(reset(ResetTarget::InitialPoint), None);
    }

    #[test]
    fn a_reset_to_an_instant_marks_it_and_has_seen_nothing() {
        assert_eq!(reset(ResetTarget::HighWater(at("09:00:00"))), Some(Position::new(at("09:00:00"), seen(&[]))));
    }
}
