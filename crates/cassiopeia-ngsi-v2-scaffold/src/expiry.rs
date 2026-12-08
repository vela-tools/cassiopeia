/// Whether the entities of a type were seen to expire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Expiry {
    /// No entity had the builtin `dateExpires` with a value.
    #[default]
    NotSeen,
    /// An entity had the builtin `dateExpires` with a value: the time the broker removes it at.
    Seen,
}
