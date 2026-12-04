use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey};
use getset::{CopyGetters, Getters};
use std::num::NonZeroU64;

/// The entities a read of a broker wrote without a creation time it can seek from, as one cycle of
/// one broker served them: how many there were, and the first of them that has a key.
///
/// The broker served such an entity without the builtin `dateCreated`, or with a user's attribute of
/// that name in its place. The read writes it, never seeks from it, and remembers it until it ends,
/// since it cannot tell where in the read the entity sits.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters)]
pub struct EntitiesUndated {
    /// The API root the read was built on.
    #[getset(get = "pub")]
    root: ApiRoot,
    /// The first entity the read wrote without a known creation time that has a key; none when no
    /// such entity has a text `id` and `type`.
    first: Option<EntityKey>,
    /// How many entities the read wrote without a known creation time.
    #[getset(get_copy = "pub")]
    count: NonZeroU64,
}

impl EntitiesUndated {
    /// The `count` entities a read of `root` wrote without a known creation time, the first of them
    /// with a key `first`.
    #[must_use]
    pub const fn new(root: ApiRoot, first: Option<EntityKey>, count: NonZeroU64) -> EntitiesUndated {
        EntitiesUndated { root, first, count }
    }

    // The first entity is written by hand: a derived getter would return `&Option<T>`, while a reader
    // wants `Option<&T>`.

    /// The first entity the read wrote without a known creation time that has a key.
    #[must_use]
    pub const fn first(&self) -> Option<&EntityKey> {
        self.first.as_ref()
    }
}
