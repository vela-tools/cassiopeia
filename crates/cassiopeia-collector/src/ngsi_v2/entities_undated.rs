use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey, request::seek_key::SeekKey};
use getset::{CopyGetters, Getters};
use std::num::NonZeroU64;

/// The entities a read of a broker wrote without a time it can seek from under its key, as one cycle
/// of one broker served them: the key, how many there were, and the first of them that has a key.
///
/// The broker served such an entity without the builtin attribute of the read's key, `dateCreated`
/// for a current read and `dateModified` for an incremental one, or with a user's attribute of that
/// name in its place. The read writes it, never seeks from it, and remembers it until it ends, since
/// it cannot tell where in the read the entity sits. An incremental read cannot compare it with what
/// its position has seen either, so it records nothing of it.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters)]
pub struct EntitiesUndated {
    /// The API root the read was built on.
    #[getset(get = "pub")]
    root: ApiRoot,
    /// The builtin attribute the read sought by.
    #[getset(get_copy = "pub")]
    key: SeekKey,
    /// The first entity the read wrote without a known time under its key that has a key; none when
    /// no such entity has a text `id` and `type`.
    first: Option<EntityKey>,
    /// How many entities the read wrote without a known time under its key.
    #[getset(get_copy = "pub")]
    count: NonZeroU64,
}

impl EntitiesUndated {
    /// The `count` entities a read of `root` that sought by `key` wrote without a known time under
    /// it, the first of them with a key `first`.
    #[must_use]
    pub const fn new(root: ApiRoot, key: SeekKey, first: Option<EntityKey>, count: NonZeroU64) -> EntitiesUndated {
        EntitiesUndated { root, key, first, count }
    }

    // The first entity is written by hand: a derived getter would return `&Option<T>`, while a reader
    // wants `Option<&T>`.

    /// The first entity the read wrote without a known time under its key that has a key.
    #[must_use]
    pub const fn first(&self) -> Option<&EntityKey> {
        self.first.as_ref()
    }
}
