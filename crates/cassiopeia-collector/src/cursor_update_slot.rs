use derive_where::derive_where;
use std::sync::{Arc, Mutex, PoisonError};

/// Where an incremental read leaves the update `U` of its cursor once it has read its cycle, for the
/// pipeline to commit once the whole cycle has succeeded.
///
/// The read runs on the collector's thread and the commit on the pipeline's, so both hold the slot.
/// A read that fails leaves it empty. A slot holds the update of one kind of cursor, so a collector
/// can fill only a slot of the kind it reads.
#[derive(Debug)]
#[derive_where(Clone, Default)]
pub struct CursorUpdateSlot<U>(Arc<Mutex<Option<U>>>);

impl<U> CursorUpdateSlot<U> {
    /// Leaves `update` in the slot, in place of any update left before.
    pub fn fill(&self, update: U) {
        // A thread that panicked while holding the slot left either no update or a whole one.
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(update);
    }

    /// Takes the update the read left, or `None` when it left none.
    #[must_use]
    pub fn take(&self) -> Option<U> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

#[cfg(test)]
mod tests {
    use crate::cursor_update_slot::CursorUpdateSlot;
    use pretty_assertions::assert_eq;
    use std::thread;

    /// An update that is neither `Clone` nor `Default`, so a slot that holds it demands neither.
    #[derive(Debug, PartialEq)]
    struct Update(u32);

    #[test]
    fn an_update_left_on_another_thread_is_taken_once() {
        let slot = CursorUpdateSlot::default();
        let reader = slot.clone();

        thread::spawn(move || reader.fill(Update(7))).join().unwrap();

        assert_eq!(slot.take(), Some(Update(7)));
        assert_eq!(slot.take(), None);
    }

    #[test]
    fn a_slot_nothing_was_left_in_is_empty() {
        assert_eq!(CursorUpdateSlot::<Update>::default().take(), None);
    }
}
