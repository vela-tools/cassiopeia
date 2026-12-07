use crate::value_facts::ValueFacts;
use cassiopeia_ngsi_v2::attribute_type::AttributeType;
use indexmap::IndexSet;
use serde_json::Value;

/// What was seen of one attribute, or of one metadata, across the entities of a type: the types it
/// was served with and what its values were.
///
/// A value that is `null` is no value, as a record holds none, so it adds a type and no fact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservedValues {
    /// The types it was served with, in the order first seen.
    types: IndexSet<AttributeType>,
    /// What its values were.
    facts: ValueFacts,
}

impl ObservedValues {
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

    /// The types it was served with, in the order first seen.
    #[must_use]
    pub const fn types(&self) -> &IndexSet<AttributeType> {
        &self.types
    }

    /// What its values were.
    #[must_use]
    pub const fn facts(&self) -> &ValueFacts {
        &self.facts
    }
}

#[cfg(test)]
mod tests {
    use crate::{observed_values::ObservedValues, value_facts::ValueFact};
    use cassiopeia_ngsi_v2::attribute_type::AttributeType;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn types_are_kept_once_each_in_the_order_first_seen() {
        let mut values = ObservedValues::default();
        for kind in ["Text", "Relationship", "Text"] {
            values.observe(Some(kind), Some(&json!("a")));
        }

        assert_eq!(values.types().iter().map(AttributeType::as_str).collect::<Vec<_>>(), ["Text", "Relationship"]);
    }

    #[test]
    fn a_missing_value_adds_no_fact() {
        let mut values = ObservedValues::default();
        values.observe(Some("None"), None);

        assert!(!values.facts().seen(ValueFact::Text) && !values.facts().seen(ValueFact::NotText));
        assert_eq!(values.types().len(), 1);
    }
}
