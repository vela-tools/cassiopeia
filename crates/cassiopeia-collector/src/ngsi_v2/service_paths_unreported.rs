use cassiopeia_ngsi_v2::api_root::ApiRoot;
use getset::{CopyGetters, Getters};
use std::num::NonZeroU64;

/// The entities a read that spans several service paths wrote without the path they are stored
/// under, as one cycle of one broker served them: how many there were.
///
/// A broker older than Orion 3.11.0 serves no `servicePath`. Two entities that differ only in their
/// path cannot then be told apart, so the read identifies each by its id and type alone.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters)]
pub struct ServicePathsUnreported {
    /// The API root the read was built on.
    #[getset(get = "pub")]
    root: ApiRoot,
    /// How many entities the read wrote without their service path.
    #[getset(get_copy = "pub")]
    count: NonZeroU64,
}

impl ServicePathsUnreported {
    /// The `count` entities a read of `root` wrote without their service path.
    #[must_use]
    pub const fn new(root: ApiRoot, count: NonZeroU64) -> ServicePathsUnreported {
        ServicePathsUnreported { root, count }
    }
}
