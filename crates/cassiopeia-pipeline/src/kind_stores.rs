use crate::{error::Result, held_store::HeldStore};
use cassiopeia_collector::{cursor_cycle::CursorCycle, cursor_update_slot::CursorUpdateSlot};
use cassiopeia_cursor_store::cursor_name::CursorName;
use derive_where::derive_where;
use std::collections::BTreeMap;

/// The stores of a run's incremental inputs of one kind, by cursor name, held until the run ends.
#[derive(Debug)]
#[derive_where(Default)]
pub(crate) struct KindStores<S>(BTreeMap<CursorName, S>);

/// The cursors of one kind that one cycle reads through: the position each store committed before
/// the cycle, until its lane claims it, and the slot each read leaves its update in.
#[derive_where(Debug; S::Position, S::Update)]
pub(crate) struct KindCursors<S: HeldStore> {
    /// The positions no lane has claimed yet, by cursor.
    unclaimed: BTreeMap<CursorName, S::Position>,
    /// The slot each read leaves its update in, by cursor.
    slots: BTreeMap<CursorName, CursorUpdateSlot<S::Update>>,
}

impl<S: HeldStore> KindStores<S> {
    /// Holds `store`, the store of `cursor`, until the run ends.
    pub(crate) fn hold(&mut self, cursor: CursorName, store: S) {
        self.0.insert(cursor, store);
    }

    /// The cursors of the cycle about to start, each holding the position its store holds now.
    ///
    /// # Errors
    ///
    /// Returns the [`PipelineError`](crate::error::PipelineError) of the first store whose position
    /// cannot be read.
    pub(crate) fn start_cycle(&self) -> Result<KindCursors<S>> {
        let mut unclaimed = BTreeMap::new();
        let mut slots = BTreeMap::new();
        for (cursor, store) in &self.0 {
            // The cycle names each cursor in two maps, while the stores keep their own name.
            unclaimed.insert(cursor.clone(), store.committed()?);
            slots.insert(cursor.clone(), CursorUpdateSlot::default());
        }
        Ok(KindCursors { unclaimed, slots })
    }

    /// Commits the update every read of `cursors` left, each store in one write transaction, in
    /// cursor-name order.
    ///
    /// A cursor whose read left no update stays where it was.
    ///
    /// # Errors
    ///
    /// Returns the [`PipelineError`](crate::error::PipelineError) of the first store whose commit
    /// fails; the stores before it stay committed.
    pub(crate) fn commit(&self, cursors: KindCursors<S>) -> Result<()> {
        for (cursor, slot) in cursors.slots {
            if let (Some(store), Some(update)) = (self.0.get(&cursor), slot.take()) {
                store.commit(update)?;
            }
        }
        Ok(())
    }
}

impl<S: HeldStore> KindCursors<S> {
    /// The cursor named `cursor` for the lane that reads through it this cycle: the position to
    /// resume from and the slot to leave its update in. Each cursor is claimed once.
    pub(crate) fn claim(&mut self, cursor: &CursorName) -> Option<CursorCycle<S::Position, S::Update>> {
        let position = self.unclaimed.remove(cursor)?;
        // The read and the cycle both hold the slot: the read leaves its update there, the commit
        // takes it.
        let slot = self.slots.get(cursor)?.clone();
        Some(CursorCycle::new(position, slot))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::{PipelineError, Result},
        held_store::HeldStore,
        kind_stores::KindStores,
    };
    use cassiopeia_cursor_store::{cursor_name::CursorName, store_error::StoreError};
    use cassiopeia_sensorthings_cursor::cursor_store_error::CursorStoreError;
    use pretty_assertions::assert_eq;
    use std::cell::RefCell;

    /// Whether a store's commits succeed.
    #[derive(Debug)]
    enum Commits {
        Succeed,
        Fail,
    }

    /// The store of the cursor `cursor`, which holds its position in memory and keeps every update
    /// it commits; a store whose commits fail fails as one another job holds.
    #[derive(Debug)]
    struct MemoryStore {
        cursor: CursorName,
        position: u32,
        commits: Commits,
        committed: RefCell<Vec<u32>>,
    }

    impl MemoryStore {
        fn new(cursor: &str, position: u32, commits: Commits) -> MemoryStore {
            MemoryStore {
                cursor: name(cursor),
                position,
                commits,
                committed: RefCell::new(Vec::new()),
            }
        }
    }

    impl HeldStore for MemoryStore {
        type Position = u32;
        type Update = u32;

        fn committed(&self) -> Result<u32> {
            Ok(self.position)
        }

        fn commit(&self, update: u32) -> Result<()> {
            match self.commits {
                Commits::Succeed => {
                    self.committed.borrow_mut().push(update);
                    Ok(())
                }
                Commits::Fail => Err(PipelineError::Cursor(CursorStoreError::Store(StoreError::InUse {
                    // The error owns the name, while the store keeps its own.
                    cursor: self.cursor.clone(),
                }))),
            }
        }
    }

    fn name(cursor: &str) -> CursorName {
        CursorName::try_from(cursor.to_owned()).unwrap()
    }

    /// The stores of the cursors `cursors`, each holding the position 0 and committing as it says.
    fn stores<const N: usize>(cursors: [(&str, Commits); N]) -> KindStores<MemoryStore> {
        let mut stores = KindStores::default();
        for (cursor, commits) in cursors {
            stores.hold(name(cursor), MemoryStore::new(cursor, 0, commits));
        }
        stores
    }

    /// The updates the store of `cursor` committed.
    fn committed(stores: &KindStores<MemoryStore>, cursor: &str) -> Vec<u32> {
        stores.0[&name(cursor)].committed.borrow().clone()
    }

    #[test]
    fn a_cursor_is_claimed_once_with_the_position_its_store_committed() {
        let mut stores = KindStores::default();
        stores.hold(name("air"), MemoryStore::new("air", 3, Commits::Succeed));

        let mut cursors = stores.start_cycle().unwrap();
        let (position, _) = cursors.claim(&name("air")).unwrap().into_parts();

        assert_eq!(position, 3);
        assert!(cursors.claim(&name("air")).is_none());
        assert!(cursors.claim(&name("noise")).is_none());
    }

    #[test]
    fn only_the_update_a_read_left_is_committed() {
        let stores = stores([("air", Commits::Succeed), ("noise", Commits::Succeed)]);
        let mut cursors = stores.start_cycle().unwrap();
        let (_, slot) = cursors.claim(&name("air")).unwrap().into_parts();
        assert!(cursors.claim(&name("noise")).is_some());

        slot.fill(7);
        stores.commit(cursors).unwrap();

        assert_eq!(committed(&stores, "air"), [7]);
        assert_eq!(committed(&stores, "noise"), Vec::<u32>::new());
    }

    #[test]
    fn the_commit_goes_in_cursor_name_order_and_stops_at_the_first_store_that_fails() {
        let stores = stores([("c-water", Commits::Succeed), ("a-air", Commits::Succeed), ("b-noise", Commits::Fail)]);
        let mut cursors = stores.start_cycle().unwrap();
        for (cursor, update) in [("a-air", 1), ("b-noise", 2), ("c-water", 3)] {
            let (_, slot) = cursors.claim(&name(cursor)).unwrap().into_parts();
            slot.fill(update);
        }

        let error = stores.commit(cursors).unwrap_err();

        assert!(
            matches!(&error, PipelineError::Cursor(CursorStoreError::Store(StoreError::InUse { cursor })) if cursor.as_str() == "b-noise"),
            "{error:?}"
        );
        assert_eq!(committed(&stores, "a-air"), [1]);
        assert_eq!(committed(&stores, "c-water"), Vec::<u32>::new());
    }
}
