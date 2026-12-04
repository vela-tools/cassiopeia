use crate::entity::builtin_attribute::BuiltinAttribute;

/// The builtin attribute a read orders its pages by, seeks from and bounds: when each entity was
/// created, for a read of every selected entity, or when it was last modified, for a read of what
/// changed.
///
/// A broker orders and filters by the builtin even when it serves a user's attribute of that name in
/// its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SeekKey {
    /// When each entity was created: the key of a current read.
    DateCreated,
    /// When each entity was last modified: the key of an incremental read.
    DateModified,
}

impl SeekKey {
    /// The builtin attribute this key is.
    #[must_use]
    pub const fn builtin(self) -> BuiltinAttribute {
        match self {
            SeekKey::DateCreated => BuiltinAttribute::DateCreated,
            SeekKey::DateModified => BuiltinAttribute::DateModified,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::request::seek_key::SeekKey;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_key_is_the_builtin_of_its_name() {
        assert_eq!(SeekKey::DateCreated.builtin().name(), "dateCreated");
        assert_eq!(SeekKey::DateModified.builtin().name(), "dateModified");
    }
}
