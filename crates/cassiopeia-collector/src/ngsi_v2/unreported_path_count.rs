use crate::ngsi_v2::service_paths_unreported::ServicePathsUnreported;
use cassiopeia_ngsi_v2::{api_root::ApiRoot, paging::entity_page::PageEntity, selection::read_selection::Selection};
use std::num::NonZeroU64;

/// The entities a read of a broker writes without the service path they are stored under, each
/// counted once when it is written, in a read that spans several paths.
///
/// An entity without a key cannot be told from another by its path, so only an entity with a key is
/// counted.
#[derive(Debug)]
pub(crate) enum UnreportedPathCount {
    /// A read of one path, where an entity without its path is confused with no other.
    NotCounted,
    /// A read of several paths, with how many entities it has written without their path.
    Counting(u64),
}

impl UnreportedPathCount {
    /// The count of a read of `selection`, before it has written anything.
    pub(crate) fn of_read(selection: &Selection) -> UnreportedPathCount {
        if selection.spans_several_paths() {
            UnreportedPathCount::Counting(0)
        } else {
            UnreportedPathCount::NotCounted
        }
    }

    /// Counts `entity`, as it is written, when the read counts and the broker served it with a key
    /// but without its path.
    pub(crate) fn written(&mut self, entity: &PageEntity) {
        if let UnreportedPathCount::Counting(count) = self
            && entity.key().is_some_and(|key| key.service_path().is_none())
        {
            *count += 1;
        }
    }

    /// The finding of the read of `root` that wrote the entities counted, if it wrote any.
    pub(crate) fn into_finding(self, root: &ApiRoot) -> Option<ServicePathsUnreported> {
        match self {
            UnreportedPathCount::NotCounted => None,
            // The finding names the root, while the read keeps its own.
            UnreportedPathCount::Counting(count) => NonZeroU64::new(count).map(|count| ServicePathsUnreported::new(root.clone(), count)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::unreported_path_count::UnreportedPathCount;
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, paging::entity_page::PageEntity, selection::read_selection::Selection};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use url::Url;

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    fn entity(value: Value) -> PageEntity {
        let Value::Object(served) = value else {
            panic!("expected an object");
        };
        PageEntity::new(served)
    }

    fn with_path(id: &str) -> PageEntity {
        entity(json!({"id": id, "type": "T", "servicePath": {"type": "Text", "value": "/A", "metadata": {}}}))
    }

    fn pathless(id: &str) -> PageEntity {
        entity(json!({"id": id, "type": "T"}))
    }

    fn count_of(settings: &str) -> UnreportedPathCount {
        UnreportedPathCount::of_read(&Selection::of_input(&serde_json::from_str(settings).unwrap(), []))
    }

    #[test]
    fn entities_without_their_path_are_counted_when_the_read_spans_several_paths() {
        let mut count = count_of("{}");
        for served in [pathless("a"), with_path("b"), pathless("c"), entity(json!({"id": 5, "type": "T"}))] {
            count.written(&served);
        }

        assert_eq!(count.into_finding(&root()).map(|unreported| unreported.count().get()), Some(2));
    }

    #[test]
    fn entities_without_their_path_are_not_counted_in_a_read_of_one_path() {
        let mut count = count_of(r#"{"servicePaths": ["/Madrid/Stations"]}"#);
        count.written(&pathless("a"));

        assert_eq!(count.into_finding(&root()), None);
    }

    #[test]
    fn a_read_whose_entities_carry_their_path_finds_nothing() {
        let mut count = count_of("{}");
        count.written(&with_path("a"));

        assert_eq!(count.into_finding(&root()), None);
    }
}
