use crate::entity::{
    attribute::{NestedAttributes, vocab_term::VocabTerm},
    dataset_id::DatasetId,
    one_or_more,
    representation::{SerializeRepr, concise, normalized, simplified},
    value_type::ValueType,
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize, Serializer};
use typed_builder::TypedBuilder;
use vec1::Vec1;

/// An NGSI-LD `VocabProperty` attribute (ETSI GS CIM 009 v1.9.1, clause 4.5.20).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TypedBuilder)]
pub struct NgsiLdVocabProperty {
    /// The vocabulary values, in order (ETSI GS CIM 009 v1.9.1 clause 4.5.20.2): one is written as a
    /// string, several as an array.
    #[serde(with = "one_or_more")]
    pub vocab: Vec1<VocabTerm>,
    /// The datatype the mapping declared for the value (ETSI GS CIM 009 v1.9.1 table 5.2.35-1).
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

impl NgsiLdVocabProperty {
    /// Builds a vocab property holding the vocabulary values `vocab`.
    #[must_use]
    pub fn new(vocab: Vec1<VocabTerm>) -> NgsiLdVocabProperty {
        NgsiLdVocabProperty::builder().vocab(vocab).build()
    }
}

impl SerializeRepr for NgsiLdVocabProperty {
    fn serialize_repr<S: Serializer>(&self, serializer: S, representation: NgsiLdRepresentation) -> Result<S::Ok, S::Error> {
        match representation {
            NgsiLdRepresentation::Normalized => normalized::serialize_vocab_property(self, serializer),
            NgsiLdRepresentation::Concise => concise::serialize_vocab_property(self, serializer),
            NgsiLdRepresentation::Simplified => simplified::serialize_vocab_property(self, serializer),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::attribute::{vocab_property::NgsiLdVocabProperty, vocab_term::VocabTerm};
    use pretty_assertions::assert_eq;
    use vec1::vec1;

    #[test]
    fn a_new_vocab_property_holds_its_values() {
        let property = NgsiLdVocabProperty::new(vec1![VocabTerm::new("urn:ngsi-ld:vocab:x").unwrap()]);
        assert_eq!(property.vocab.first().as_str(), "urn:ngsi-ld:vocab:x");
    }
}
