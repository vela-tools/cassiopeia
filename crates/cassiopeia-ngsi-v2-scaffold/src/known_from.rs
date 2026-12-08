/// Where what is known of an attribute comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KnownFrom {
    /// An entity folded in carried it, so its values and its metadata were seen.
    #[default]
    Sample,
    /// The broker's listing of its entity types names it and no entity folded in carried it, so only
    /// its types are known.
    ListingAlone,
}
