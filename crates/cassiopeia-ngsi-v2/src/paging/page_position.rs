use crate::entity::broker_instant::BrokerInstant;
use getset::CopyGetters;

/// Where one request of a read starts: the creation time it seeks from, if it seeks, and how many
/// entities it skips of those.
///
/// The first request of a read seeks from nothing and skips nothing, which is the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, CopyGetters)]
pub struct PagePosition {
    /// The creation time the request asks for entities created at or after; none for every entity.
    seek: Option<BrokerInstant>,
    /// How many of the entities sought the request skips.
    #[getset(get_copy = "pub")]
    offset: u64,
}

impl PagePosition {
    /// The position that seeks from `seek`, if it is given, and skips `offset` entities.
    #[must_use]
    pub const fn new(seek: Option<BrokerInstant>, offset: u64) -> PagePosition {
        PagePosition { seek, offset }
    }

    // The seek is written by hand: a derived getter would return `&Option<T>`, while a reader wants
    // `Option<&T>`.

    /// The creation time the request seeks from, if it seeks.
    #[must_use]
    pub const fn seek(&self) -> Option<&BrokerInstant> {
        self.seek.as_ref()
    }
}
