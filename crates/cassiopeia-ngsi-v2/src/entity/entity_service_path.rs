use derive_more::{Display, From, Into};
use serde::{Deserialize, Serialize};

/// The service path an entity is stored under, as the broker serves it in the entity's builtin
/// attribute `servicePath`.
///
/// It is kept as served, so an entity is identified without a parse that could fail. It is no
/// [`ServicePath`](crate::tenancy::service_path::ServicePath) a read names: an entity is stored under
/// one path, which never ends in `#`, while a read may name a path that takes in every path below it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, From, Into, Serialize, Deserialize)]
pub struct EntityServicePath(String);

impl EntityServicePath {
    /// The service path as served.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::entity_service_path::EntityServicePath;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_service_path_displays_as_served() {
        for text in ["/", "/Madrid/Stations", "Madrid"] {
            assert_eq!(EntityServicePath::from(text.to_owned()).to_string(), text);
            assert_eq!(EntityServicePath::from(text.to_owned()).as_str(), text);
        }
    }
}
