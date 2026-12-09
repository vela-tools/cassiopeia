use crate::ngsi_v2::service_paths_unreported::{ServicePathsUnreported, ShadowedPaths, UnreportedCause};
use cassiopeia_ngsi_v2::{api_root::ApiRoot, entity::entity_key::PathAbsence, paging::entity_page::PageEntity, selection::read_selection::Selection};

/// The entities a read of a broker writes without the service path they are stored under, each
/// counted once when it is written, in a read that spans several paths, by why it has none.
///
/// An entity without a key cannot be told from another by its path, so only an entity with a key is
/// counted.
#[derive(Debug)]
pub(crate) enum UnreportedPathCount {
    /// A read of one path, where an entity without its path is confused with no other.
    NotCounted,
    /// A read of several paths, with the entities it has written without their path.
    Counting {
        /// How many the broker served without any `servicePath`.
        not_served: u64,
        /// Those in which a user's attribute named `servicePath` stood where the builtin would.
        shadowed: Option<ShadowedPaths>,
    },
}

impl UnreportedPathCount {
    /// The count of a read of `selection`, before it has written anything.
    pub(crate) fn of_read(selection: &Selection) -> UnreportedPathCount {
        if selection.spans_several_paths() {
            UnreportedPathCount::Counting { not_served: 0, shadowed: None }
        } else {
            UnreportedPathCount::NotCounted
        }
    }

    /// Counts `entity`, as it is written, when the read counts and the broker served it with a key
    /// but without its path, under why it has none.
    pub(crate) fn written(&mut self, entity: &PageEntity) {
        if let UnreportedPathCount::Counting { not_served, shadowed } = self {
            match entity.path_absence() {
                None => {}
                Some(PathAbsence::NotServed) => *not_served += 1,
                Some(PathAbsence::Shadowed(key)) => match shadowed {
                    Some(paths) => paths.one_more(),
                    // The finding names the first such entity, while the read writes it as served.
                    None => *shadowed = Some(ShadowedPaths::first_of(key.clone())),
                },
            }
        }
    }

    /// The finding of the read of `root` that wrote the entities counted, if it wrote any.
    pub(crate) fn into_finding(self, root: &ApiRoot) -> Option<ServicePathsUnreported> {
        match self {
            UnreportedPathCount::NotCounted => None,
            UnreportedPathCount::Counting { not_served, shadowed } => {
                // The finding names the root, while the read keeps its own.
                UnreportedCause::of(not_served, shadowed).map(|cause| ServicePathsUnreported::new(root.clone(), cause))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::{service_paths_unreported::UnreportedCause, test_collection::page_entity, unreported_path_count::UnreportedPathCount};
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, paging::entity_page::PageEntity, selection::read_selection::Selection};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use url::Url;

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    fn with_path(id: &str) -> PageEntity {
        page_entity(json!({"id": id, "type": "T", "servicePath": {"type": "Text", "value": "/A", "metadata": {}}}))
    }

    fn pathless(id: &str) -> PageEntity {
        page_entity(json!({"id": id, "type": "T"}))
    }

    fn count_of(settings: &str) -> UnreportedPathCount {
        UnreportedPathCount::of_read(&Selection::of_input(&serde_json::from_str(settings).unwrap(), []))
    }

    #[test]
    fn entities_without_their_path_are_counted_when_the_read_spans_several_paths() {
        let mut count = count_of("{}");
        for served in [pathless("a"), with_path("b"), pathless("c"), page_entity(json!({"id": 5, "type": "T"}))] {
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
    fn entities_whose_path_a_users_attribute_hides_are_counted_apart_naming_the_first() {
        let shadowed = |id: &str| {
            page_entity(json!({"id": id, "type": "Unit",
                "servicePath": {"type": "Text", "value": "/elsewhere", "metadata": {"dateCreated": {"type": "DateTime", "value": "2026-11-02T08:00:00.000Z"}}}}))
        };
        let mut count = count_of("{}");
        for served in [pathless("a"), shadowed("u-4"), shadowed("u-5"), with_path("b")] {
            count.written(&served);
        }

        let finding = count.into_finding(&root()).unwrap();

        assert_eq!(finding.count().get(), 3);
        let UnreportedCause::Both { not_served, shadowed } = finding.cause() else {
            panic!("expected both causes: {finding:?}");
        };
        assert_eq!(not_served.get(), 1);
        assert_eq!(shadowed.count().get(), 2);
        assert_eq!(shadowed.first().to_string(), "`u-4` of type `Unit`");
    }

    #[test]
    fn a_read_whose_entities_carry_their_path_finds_nothing() {
        let mut count = count_of("{}");
        count.written(&with_path("a"));

        assert_eq!(count.into_finding(&root()), None);
    }
}
