use crate::{
    selection::{entity_type_name::EntityTypeName, read_selection::Selection},
    tenancy::service_path::ServicePath,
};
use derive_more::{Display, From};
use serde_json::Value;
use std::collections::BTreeMap;

/// The text a cursor records of the selection its position was read with: what the read asks the
/// broker for, written in one canonical form, so two manifests that mean the same selection record
/// the same text, and two selections are compared as their texts.
///
/// It is a JSON object whose members are `idPattern`, `q`, `servicePaths` and `types`, in that order,
/// each present only when the selection has it, with the two lists sorted; `{}` for a selection of
/// everything. The API root and the tenant are not part of it: a cursor records them apart. A text
/// read back from a store is taken as it was recorded, without being read again.
#[derive(Debug, Clone, PartialEq, Eq, Display, From)]
pub struct CanonicalSelection(Box<str>);

impl CanonicalSelection {
    /// The canonical text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// Not derivable: the canonical text is written from the members of a selection.
impl From<&Selection> for CanonicalSelection {
    fn from(selection: &Selection) -> CanonicalSelection {
        // Ordered by name whatever order `serde_json` keeps the members of an object in.
        let members: BTreeMap<&'static str, Value> = [
            ("idPattern", selection.id_pattern().map(|pattern| Value::from(pattern.as_str()))),
            ("q", selection.q().map(|expression| Value::from(expression.as_str()))),
            (
                "servicePaths",
                selection.service_paths().map(|paths| sorted(paths.as_slice().iter().map(ServicePath::as_str))),
            ),
            (
                "types",
                selection.types().map(|types| sorted(types.as_slice().iter().map(EntityTypeName::as_str))),
            ),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect();
        let object = members.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        CanonicalSelection(Value::Object(object).to_string().into_boxed_str())
    }
}

/// The JSON array of `texts`, sorted.
fn sorted<'text>(texts: impl Iterator<Item = &'text str>) -> Value {
    let mut texts: Vec<&str> = texts.collect();
    texts.sort_unstable();
    Value::from(texts)
}

#[cfg(test)]
mod tests {
    use crate::{
        selection::{canonical_selection::CanonicalSelection, read_selection::Selection},
        settings::ngsi_v2_settings::NgsiV2Settings,
    };
    use pretty_assertions::assert_eq;

    /// The canonical text of the selection of the settings `settings`, whose mappings route the
    /// collections `collections`.
    fn canonical(settings: &str, collections: &[&str]) -> CanonicalSelection {
        let settings: NgsiV2Settings = serde_json::from_str(settings).unwrap();
        CanonicalSelection::from(&Selection::of_input(&settings, collections.iter().copied()))
    }

    #[test]
    fn a_selection_is_written_canonically() {
        let named = canonical(r#"{"types": ["Device", "Alert"], "servicePaths": ["/B", "/A"]}"#, &[]);
        let reversed = canonical(r#"{"types": ["Alert", "Device"], "servicePaths": ["/A", "/B"]}"#, &[]);

        assert_eq!(named, reversed);
        assert_eq!(named.as_str(), r#"{"servicePaths":["/A","/B"],"types":["Alert","Device"]}"#);
    }

    #[test]
    fn selections_that_differ_are_written_differently() {
        assert!(
            canonical(r#"{"q": "a==1"}"#, &[]) != canonical("{}", &[]),
            "the expression is part of the selection"
        );
    }

    #[test]
    fn types_the_mappings_name_record_the_selection_of_types_the_settings_state() {
        assert_eq!(canonical("{}", &["Device", "Alert"]), canonical(r#"{"types": ["Alert", "Device"]}"#, &[]));
    }

    #[test]
    fn a_collection_that_names_no_type_records_a_selection_without_types() {
        assert_eq!(canonical("{}", &["A,B", "Device"]), canonical("{}", &[]));
    }

    #[test]
    fn every_member_is_written_in_the_order_of_its_name() {
        assert_eq!(
            canonical(
                r#"{"types": ["Device"], "q": "a==1", "servicePaths": ["/A"], "idPattern": "^d-", "tenant": "smartcity"}"#,
                &[]
            )
            .as_str(),
            r#"{"idPattern":"^d-","q":"a==1","servicePaths":["/A"],"types":["Device"]}"#
        );
    }

    #[test]
    fn a_selection_of_everything_is_an_empty_object() {
        assert_eq!(canonical("{}", &[]).as_str(), "{}");
    }

    #[test]
    fn a_recorded_text_is_taken_as_it_was_recorded() {
        let recorded = CanonicalSelection::from(Box::<str>::from(r#"{"types":["Device"]}"#));

        assert_eq!(recorded, canonical(r#"{"types": ["Device"]}"#, &[]));
        assert_eq!(recorded.to_string(), r#"{"types":["Device"]}"#);
    }
}
