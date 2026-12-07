use crate::position::Position;
use cassiopeia_ngsi_v2::selection::canonical_selection::CanonicalSelection;

/// What a cursor holds when a cycle starts: the position its last committed update left, and the
/// selection that position was read with.
///
/// A new store holds neither. A store whose last update read a changed selection and wrote nothing,
/// or that was reset to the initial point, holds a selection without a position. A store reset to an
/// instant before its first update was committed holds a position without a selection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommittedCursor {
    /// The position the cursor holds; none before any entity was written, and after a reset to the
    /// initial point.
    position: Option<Position>,
    /// The selection the cursor recorded; none before its first update was committed.
    selection: Option<CanonicalSelection>,
}

impl CommittedCursor {
    /// The cursor that holds `position` and recorded `selection`, each when given.
    #[must_use]
    pub const fn new(position: Option<Position>, selection: Option<CanonicalSelection>) -> CommittedCursor {
        CommittedCursor { position, selection }
    }

    /// The position the cursor holds, if any.
    #[must_use]
    pub const fn position(&self) -> Option<&Position> {
        self.position.as_ref()
    }

    /// The selection the cursor recorded, if any.
    #[must_use]
    pub const fn selection(&self) -> Option<&CanonicalSelection> {
        self.selection.as_ref()
    }

    /// Consumes the cursor and returns its position and its recorded selection.
    #[must_use]
    pub fn into_parts(self) -> (Option<Position>, Option<CanonicalSelection>) {
        (self.position, self.selection)
    }
}
