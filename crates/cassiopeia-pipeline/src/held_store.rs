use crate::error::Result;

/// A cursor store as a run holds it: it gives the position its cursor committed, and commits the
/// update a cycle left.
///
/// Every kind of incremental input keeps its positions in a store of its own type, with a position
/// and an update of its own. The run reads, claims and commits the cursors of every kind through
/// this one capability.
pub(crate) trait HeldStore {
    /// The position a cycle resumes from.
    type Position;

    /// What a cycle leaves for the store to commit.
    type Update;

    /// The position the store holds now, as its last commit left it.
    ///
    /// # Errors
    ///
    /// Returns the [`PipelineError`](crate::error::PipelineError) the store fails with when its
    /// position cannot be read.
    fn committed(&self) -> Result<Self::Position>;

    /// Commits `update` in one write transaction.
    ///
    /// # Errors
    ///
    /// Returns the [`PipelineError`](crate::error::PipelineError) the store fails with when the
    /// commit fails.
    fn commit(&self, update: Self::Update) -> Result<()>;
}
