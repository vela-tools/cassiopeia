use crate::{known_from::KnownFrom, value_facts::ValueFacts};
use cassiopeia_ngsi_v2::attribute_type::AttributeType;
use indexmap::IndexSet;
use serde_json::Value;

/// What was seen of one attribute, or of one metadata, across the entities of a type: the types it
/// was served with and what its values were.
///
/// A value that is `null` is no value, as a record holds none, so it adds a type and no fact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservedValues {
    /// The types it was served with, then those the broker's listing adds, in the order first seen.
    types: IndexSet<AttributeType>,
    /// What its values were.
    facts: ValueFacts,
    /// Whether an entity carried it, or the listing alone names it.
    known_from: KnownFrom,
}

impl ObservedValues {
    /// What the broker's listing tells of an attribute no entity carried: the types `types`, and no
    /// value.
    pub(crate) fn listed(types: Vec<AttributeType>) -> ObservedValues {
        ObservedValues {
            types: types.into_iter().collect(),
            facts: ValueFacts::default(),
            known_from: KnownFrom::ListingAlone,
        }
    }

    /// Adds what one entity served: the type `kind`, when it served one, and the value `value`, when
    /// it served one.
    pub(crate) fn observe(&mut self, kind: Option<&str>, value: Option<&Value>) {
        if let Some(kind) = kind
            && !self.types.iter().any(|seen| seen.as_str() == kind)
        {
            self.types.insert(AttributeType::from(kind.to_owned()));
        }
        if let Some(value) = value {
            self.facts.observe(value);
        }
    }

    /// Adds each of `types` the broker's listing found under the attribute that was not yet seen,
    /// after those seen: the listing knows of entities beyond those folded in.
    pub(crate) fn add_listed(&mut self, types: Vec<AttributeType>) {
        self.types.extend(types);
    }

    /// The types it was served with, then those the broker's listing adds, in the order first seen.
    #[must_use]
    pub const fn types(&self) -> &IndexSet<AttributeType> {
        &self.types
    }

    /// What its values were.
    #[must_use]
    pub const fn facts(&self) -> &ValueFacts {
        &self.facts
    }

    /// Whether an entity carried it, or the listing alone names it.
    #[must_use]
    pub const fn known_from(&self) -> KnownFrom {
        self.known_from
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        known_from::KnownFrom,
        observed_values::ObservedValues,
        value_facts::{ValueFact, ValueFacts},
    };
    use cassiopeia_ngsi_v2::attribute_type::AttributeType;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn types(served: &[&str]) -> Vec<AttributeType> {
        served.iter().map(|kind| AttributeType::from((*kind).to_owned())).collect()
    }

    #[test]
    fn types_are_kept_once_each_in_the_order_first_seen() {
        let mut values = ObservedValues::default();
        for kind in ["Text", "Relationship", "Text"] {
            values.observe(Some(kind), Some(&json!("a")));
        }

        assert_eq!(values.types().iter().map(AttributeType::as_str).collect::<Vec<_>>(), ["Text", "Relationship"]);
        assert_eq!(values.known_from(), KnownFrom::Sample);
    }

    #[test]
    fn a_missing_value_adds_no_fact() {
        let mut values = ObservedValues::default();
        values.observe(Some("None"), None);

        assert!(!values.facts().seen(ValueFact::Text) && !values.facts().seen(ValueFact::NotText));
        assert_eq!(values.types().len(), 1);
    }

    #[test]
    fn the_listing_adds_the_types_not_yet_seen_after_those_seen() {
        let mut values = ObservedValues::default();
        values.observe(Some("Text"), Some(&json!("a")));

        values.add_listed(types(&["Relationship", "Text"]));

        assert_eq!(values.types().iter().map(AttributeType::as_str).collect::<Vec<_>>(), ["Text", "Relationship"]);
        assert_eq!(values.known_from(), KnownFrom::Sample);
    }

    #[test]
    fn values_the_listing_alone_names_hold_types_and_no_fact() {
        let values = ObservedValues::listed(types(&["Number"]));

        assert_eq!(values.types().iter().map(AttributeType::as_str).collect::<Vec<_>>(), ["Number"]);
        assert_eq!(values.facts(), &ValueFacts::default());
        assert_eq!(values.known_from(), KnownFrom::ListingAlone);
    }
}
