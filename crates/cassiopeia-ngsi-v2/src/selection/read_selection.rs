use crate::{
    selection::{entity_type_name::EntityTypeName, id_pattern::IdPattern, query_expression::QueryExpression, selected_types::SelectedTypes},
    settings::ngsi_v2_settings::NgsiV2Settings,
    tenancy::service_paths::ServicePaths,
};

/// What a read of a broker asks for: the service paths, the entity types, the id pattern and the
/// query expression, each none when the read asks for everything it could.
///
/// It is resolved once, when the input's lane is built, from the input's settings and the
/// collections its mappings route, so a request is built from what is asked for without knowing
/// where that came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The service paths read, sent as `Fiware-ServicePath`; none reads every path.
    service_paths: Option<ServicePaths>,
    /// The entity types read, sent as `type`; none reads every type.
    types: Option<SelectedTypes>,
    /// The pattern an entity's id matches, sent as `idPattern`.
    id_pattern: Option<IdPattern>,
    /// The expression an entity satisfies, sent at the start of `q`.
    q: Option<QueryExpression>,
}

impl Selection {
    /// The selection of an input read with `settings`, whose mappings route the records of the
    /// collections named `collections`: none when one mapping takes every record.
    ///
    /// The types are those the settings state, when they state any. Otherwise they are the
    /// collections, so nothing is fetched that no mapping takes, when they form [`SelectedTypes`]:
    /// each names a type a selection can name, and none is named twice, as no manifest names one.
    /// A collection that names no such type, as one that holds a comma or a character a broker
    /// refuses in an identifier, would ask the broker for two types or for none, so it leaves the read
    /// without types: every type is fetched, and those no mapping takes are left unmapped.
    ///
    /// The collections are given as their names' text: this crate is the NGSI-v2 vocabulary alone,
    /// and depends on none of the types the stages share, the collection name among them, so that
    /// what it costs to build stays its own.
    #[must_use]
    pub fn of_input<'name>(settings: &NgsiV2Settings, collections: impl IntoIterator<Item = &'name str>) -> Selection {
        // The selection owns what it asks for, while the settings keep their own.
        Selection {
            service_paths: settings.service_paths().cloned(),
            types: settings.types().cloned().or_else(|| collection_types(collections)),
            id_pattern: settings.id_pattern().cloned(),
            q: settings.q().cloned(),
        }
    }

    /// The selection of the entities of `entity_type` alone, in the service paths of `settings`:
    /// what a command asks a broker for to sample one type, whatever else the settings select.
    ///
    /// The type is an [`EntityTypeName`], so it is asked for as one type: a type that holds a comma,
    /// or a character a broker refuses, cannot be sampled.
    #[must_use]
    pub fn of_type(settings: &NgsiV2Settings, entity_type: EntityTypeName) -> Selection {
        // The selection owns its paths, while the settings keep their own.
        Selection {
            service_paths: settings.service_paths().cloned(),
            types: Some(SelectedTypes::from(entity_type)),
            id_pattern: None,
            q: None,
        }
    }

    /// The service paths read, if the selection names any.
    #[must_use]
    pub const fn service_paths(&self) -> Option<&ServicePaths> {
        self.service_paths.as_ref()
    }

    /// The entity types read, if the selection names any.
    #[must_use]
    pub const fn types(&self) -> Option<&SelectedTypes> {
        self.types.as_ref()
    }

    /// The pattern an entity's id matches, if the selection has one.
    #[must_use]
    pub const fn id_pattern(&self) -> Option<&IdPattern> {
        self.id_pattern.as_ref()
    }

    /// The expression an entity satisfies, if the selection has one.
    #[must_use]
    pub const fn q(&self) -> Option<&QueryExpression> {
        self.q.as_ref()
    }

    /// Whether the read takes in more than one service path, so two entities that differ only in
    /// their path can both be read: the selection names no path, which reads every path, more than
    /// one, or one that ends in `#`.
    #[must_use]
    pub fn spans_several_paths(&self) -> bool {
        self.service_paths.as_ref().is_none_or(ServicePaths::span_several)
    }
}

/// The types the collections `collections` name, when they form [`SelectedTypes`]: at least one,
/// each a type a read can select.
fn collection_types<'name>(collections: impl IntoIterator<Item = &'name str>) -> Option<SelectedTypes> {
    // The types own their text, while the binding keeps its collection names.
    SelectedTypes::try_from(collections.into_iter().map(str::to_owned).collect::<Vec<_>>()).ok()
}

#[cfg(test)]
mod tests {
    use crate::{
        selection::{entity_type_name::EntityTypeName, id_pattern::IdPattern, query_expression::QueryExpression, read_selection::Selection},
        settings::ngsi_v2_settings::NgsiV2Settings,
        tenancy::service_path::ServicePath,
    };
    use pretty_assertions::assert_eq;

    fn selection(settings: &str, collections: &[&str]) -> Selection {
        let settings: NgsiV2Settings = serde_json::from_str(settings).unwrap();
        Selection::of_input(&settings, collections.iter().copied())
    }

    fn types(selection: &Selection) -> Option<Vec<&str>> {
        selection.types().map(|types| types.as_slice().iter().map(EntityTypeName::as_str).collect())
    }

    #[test]
    fn a_selection_carries_what_the_settings_state() {
        let selected = selection(
            r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#"], "types": ["Device"], "idPattern": "^d-", "q": "batteryLevel<0.5"}"#,
            &[],
        );

        assert_eq!(
            selected
                .service_paths()
                .map(|paths| paths.as_slice().iter().map(ServicePath::as_str).collect::<Vec<_>>()),
            Some(vec!["/Madrid/#"])
        );
        assert_eq!(types(&selected), Some(vec!["Device"]));
        assert_eq!(selected.id_pattern().map(IdPattern::as_str), Some("^d-"));
        assert_eq!(selected.q().map(QueryExpression::as_str), Some("batteryLevel<0.5"));
    }

    #[test]
    fn stated_types_win_over_collections() {
        assert_eq!(
            types(&selection(r#"{"types": ["Device"]}"#, &["AirQualityObserved", "Device"])),
            Some(vec!["Device"])
        );
    }

    #[test]
    fn collections_give_the_types_in_their_order() {
        assert_eq!(
            types(&selection("{}", &["Device", "AirQualityObserved"])),
            Some(vec!["Device", "AirQualityObserved"])
        );
    }

    #[test]
    fn one_collection_that_names_no_selectable_type_gives_no_types() {
        let long = "T".repeat(257);
        for bad in ["A,B", "A<B", "Área", long.as_str()] {
            assert_eq!(types(&selection("{}", &[bad, "Device"])), None, "{bad}");
        }
    }

    #[test]
    fn the_selection_of_one_type_keeps_the_paths_of_the_settings_and_nothing_else() {
        let settings: NgsiV2Settings =
            serde_json::from_str(r#"{"servicePaths": ["/Madrid/#"], "types": ["Alert"], "idPattern": "^d-", "q": "batteryLevel<0.5"}"#).unwrap();

        let selected = Selection::of_type(&settings, EntityTypeName::try_from("Device".to_owned()).unwrap());

        assert_eq!(types(&selected), Some(vec!["Device"]));
        assert_eq!(selected.service_paths(), settings.service_paths());
        assert_eq!(selected.id_pattern(), None);
        assert_eq!(selected.q(), None);
    }

    #[test]
    fn no_collections_give_no_types() {
        let selected = selection("{}", &[]);

        assert_eq!(types(&selected), None);
        assert_eq!(selected.service_paths(), None);
        assert_eq!(selected.id_pattern(), None);
        assert_eq!(selected.q(), None);
    }

    #[test]
    fn a_read_of_one_plain_path_spans_one_path_and_any_other_read_spans_several() {
        assert!(!selection(r#"{"servicePaths": ["/Madrid/Stations"]}"#, &[]).spans_several_paths());
        for json in ["{}", r#"{"servicePaths": ["/A", "/B"]}"#, r#"{"servicePaths": ["/A/#"]}"#] {
            assert!(selection(json, &[]).spans_several_paths(), "{json}");
        }
    }
}
