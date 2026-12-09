use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::EntityKey};
use getset::{CopyGetters, Getters};
use std::num::NonZeroU64;

/// The entities a read that spans several service paths wrote without the path they are stored
/// under, as one cycle of one broker served them: how many there were, and why.
///
/// Two entities that differ only in their path cannot then be told apart, so the read identifies each
/// by its id and type alone.
#[derive(Debug, Clone, PartialEq, Eq, Getters)]
pub struct ServicePathsUnreported {
    /// The API root the read was built on.
    #[getset(get = "pub")]
    root: ApiRoot,
    /// Why the entities came without their path, and how many for each reason.
    #[getset(get = "pub")]
    cause: UnreportedCause,
}

impl ServicePathsUnreported {
    /// The entities a read of `root` wrote without their service path, for `cause`.
    #[must_use]
    pub const fn new(root: ApiRoot, cause: UnreportedCause) -> ServicePathsUnreported {
        ServicePathsUnreported { root, cause }
    }

    /// How many entities the read wrote without their service path.
    #[must_use]
    pub const fn count(&self) -> NonZeroU64 {
        self.cause.count()
    }
}

/// Why the entities a read wrote came without their service path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnreportedCause {
    /// Each came without any `servicePath`, as a broker older than Orion 3.11.0 serves them: how
    /// many.
    NotServed(NonZeroU64),
    /// In each, a user's attribute named `servicePath` stood where the builtin would.
    Shadowed(ShadowedPaths),
    /// Some came without any `servicePath`, and in the others a user's attribute of that name stood
    /// in its place.
    Both {
        /// How many came without any `servicePath`.
        not_served: NonZeroU64,
        /// Those in which a user's attribute stood in its place.
        shadowed: ShadowedPaths,
    },
}

impl UnreportedCause {
    /// The cause of `not_served` entities without any `servicePath` and of the `shadowed` ones, or
    /// `None` when there are neither.
    #[must_use]
    pub fn of(not_served: u64, shadowed: Option<ShadowedPaths>) -> Option<UnreportedCause> {
        match (NonZeroU64::new(not_served), shadowed) {
            (None, None) => None,
            (Some(count), None) => Some(UnreportedCause::NotServed(count)),
            (None, Some(shadowed)) => Some(UnreportedCause::Shadowed(shadowed)),
            (Some(not_served), Some(shadowed)) => Some(UnreportedCause::Both { not_served, shadowed }),
        }
    }

    /// How many entities came without their service path, for either reason.
    #[must_use]
    pub const fn count(&self) -> NonZeroU64 {
        match self {
            UnreportedCause::NotServed(count) => *count,
            UnreportedCause::Shadowed(shadowed) => shadowed.count,
            UnreportedCause::Both { not_served, shadowed } => not_served.saturating_add(shadowed.count.get()),
        }
    }
}

/// The entities in which a user's attribute named `servicePath` stood where the builtin would: how
/// many, and the first a read wrote.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters)]
pub struct ShadowedPaths {
    /// How many.
    #[getset(get_copy = "pub")]
    count: NonZeroU64,
    /// The key of the first.
    #[getset(get = "pub")]
    first: EntityKey,
}

impl ShadowedPaths {
    /// The first such entity a read wrote, of key `first`.
    #[must_use]
    pub const fn first_of(first: EntityKey) -> ShadowedPaths {
        ShadowedPaths { count: NonZeroU64::MIN, first }
    }

    /// Counts one more such entity.
    pub const fn one_more(&mut self) {
        self.count = self.count.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::service_paths_unreported::{ShadowedPaths, UnreportedCause};
    use cassiopeia_ngsi_v2::entity::entity_key::EntityKey;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::num::NonZeroU64;

    fn shadowed(count: u64) -> ShadowedPaths {
        let Value::Object(served) = json!({"id": "u-4", "type": "Unit"}) else {
            panic!("an object");
        };
        let mut paths = ShadowedPaths::first_of(EntityKey::of(&served).unwrap());
        for _ in 1..count {
            paths.one_more();
        }
        paths
    }

    #[test]
    fn no_entity_without_its_path_is_no_cause() {
        assert_eq!(UnreportedCause::of(0, None), None);
    }

    #[test]
    fn a_cause_names_each_reason_that_occurred() {
        assert_eq!(UnreportedCause::of(3, None), Some(UnreportedCause::NotServed(NonZeroU64::new(3).unwrap())));
        assert_eq!(UnreportedCause::of(0, Some(shadowed(2))), Some(UnreportedCause::Shadowed(shadowed(2))));
        assert_eq!(
            UnreportedCause::of(3, Some(shadowed(1))),
            Some(UnreportedCause::Both {
                not_served: NonZeroU64::new(3).unwrap(),
                shadowed: shadowed(1),
            })
        );
    }

    #[test]
    fn a_cause_counts_the_entities_of_both_reasons() {
        assert_eq!(UnreportedCause::of(3, Some(shadowed(2))).unwrap().count().get(), 5);
        assert_eq!(shadowed(2).count().get(), 2);
        assert_eq!(shadowed(2).first().to_string(), "`u-4` of type `Unit`");
    }
}
