use crate::cursor_update_slot::CursorUpdateSlot;

/// What one cycle of an incremental read starts from and leaves behind: the position `P` its cursor
/// committed before the cycle, and the slot it leaves its update `U` in.
///
/// The collector never opens a store: the pipeline reads the position before the cycle and commits
/// the update after it, once the cycle has succeeded.
#[derive(Debug)]
pub struct CursorCycle<P, U> {
    /// The position the cursor committed before the cycle.
    position: P,
    /// Where the read leaves its update.
    slot: CursorUpdateSlot<U>,
}

impl<P, U> CursorCycle<P, U> {
    /// The cycle that resumes from `position` and leaves its update in `slot`.
    #[must_use]
    pub const fn new(position: P, slot: CursorUpdateSlot<U>) -> CursorCycle<P, U> {
        CursorCycle { position, slot }
    }

    /// The position the cycle resumes from, and the slot it leaves its update in.
    #[must_use]
    pub fn into_parts(self) -> (P, CursorUpdateSlot<U>) {
        (self.position, self.slot)
    }
}

#[cfg(test)]
mod tests {
    use crate::{cursor_cycle::CursorCycle, cursor_update_slot::CursorUpdateSlot};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_cycle_hands_back_its_positions_and_the_slot_the_pipeline_holds() {
        let slot = CursorUpdateSlot::default();

        let (position, left) = CursorCycle::new(3_u32, slot.clone()).into_parts();
        left.fill("update");

        assert_eq!(position, 3);
        assert_eq!(slot.take(), Some("update"));
    }
}
