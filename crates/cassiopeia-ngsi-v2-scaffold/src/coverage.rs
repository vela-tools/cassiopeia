/// How many of the entities of a type its observation was folded from, as far as the broker's
/// listing of its entity types tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// Every entity: no listing counted them, as for a snapshot, which holds a read whole, or the
    /// listing counted no more than were folded.
    Whole,
    /// Some: the listing counted more entities than were folded.
    Partial {
        /// How many were folded.
        sampled: u64,
        /// How many the listing counted.
        counted: u64,
    },
    /// None: the type is known from the listing alone.
    ListingAlone,
}
