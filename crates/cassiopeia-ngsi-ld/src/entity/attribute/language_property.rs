use crate::entity::{
    attribute::{NestedAttributes, language_key::LanguageKey, localized_text::LocalizedText},
    dataset_id::DatasetId,
    representation::{SerializeRepr, concise, normalized, simplified},
    value_type::ValueType,
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use chrono::{DateTime, Utc};
use foldhash::fast::RandomState;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize, Serializer};
use typed_builder::TypedBuilder;

/// A `languageMap`: localized text keyed by BCP-47 language tag, or by `@none` for text in no
/// language (ETSI GS CIM 009 v1.9.1 clause 4.5.18 and Table 5.2.32-1).
///
/// The tags come from the mapping's own `languageMap` declaration, so the map hashes with `foldhash`
/// rather than the standard library's `SipHash`.
pub type LanguageMap = IndexMap<LanguageKey, LocalizedText, RandomState>;

/// An NGSI-LD `LanguageProperty` attribute (ETSI GS CIM 009 v1.9.1, clause 4.5.18).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TypedBuilder)]
pub struct NgsiLdLanguageProperty {
    /// The localized text, keyed by language.
    #[serde(rename = "languageMap")]
    pub language_map: LanguageMap,
    /// The datatype of the `languageMap`, which can only be `langString` (ETSI GS CIM 009 v1.9.1
    /// table 5.2.32-1), written as the mapping declared it.
    #[serde(rename = "valueType", default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub value_type: Option<ValueType>,
    /// When it was observed.
    #[serde(rename = "observedAt", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub observed_at: Option<DateTime<Utc>>,
    /// When it ceases to hold (ETSI GS CIM 009 v1.9.1 clause 4.22).
    #[serde(rename = "expiresAt", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// The dataset this instance belongs to (ETSI GS CIM 009 v1.9.1 clause 4.5.5.1).
    #[serde(rename = "datasetId", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub dataset_id: Option<DatasetId>,
    /// Nested sub-attributes.
    #[serde(flatten, skip_serializing_if = "IndexMap::is_empty")]
    #[builder(default)]
    pub attributes: NestedAttributes,
}

impl NgsiLdLanguageProperty {
    /// Builds a language property from its map of localized text.
    #[must_use]
    pub fn new(language_map: LanguageMap) -> NgsiLdLanguageProperty {
        NgsiLdLanguageProperty::builder().language_map(language_map).build()
    }
}

impl SerializeRepr for NgsiLdLanguageProperty {
    fn serialize_repr<S: Serializer>(&self, serializer: S, representation: NgsiLdRepresentation) -> Result<S::Ok, S::Error> {
        match representation {
            NgsiLdRepresentation::Normalized => normalized::serialize_language_property(self, serializer),
            NgsiLdRepresentation::Concise => concise::serialize_language_property(self, serializer),
            NgsiLdRepresentation::Simplified => simplified::serialize_language_property(self, serializer),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::attribute::{language_key::LanguageKey, language_property::NgsiLdLanguageProperty, localized_text::LocalizedText};
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_new_language_property_holds_its_map() {
        let mut map = IndexMap::default();
        map.insert(LanguageKey::new("en").unwrap(), LocalizedText::from("Hello".to_owned()));
        let property = NgsiLdLanguageProperty::new(map);
        assert_eq!(property.language_map.len(), 1);
    }
}
