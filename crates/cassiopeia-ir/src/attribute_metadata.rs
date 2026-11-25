use crate::{qualifier_values::QualifierValues, sub_attribute::SubAttributes};
use getset::Getters;
use serde::{Deserialize, Serialize};

/// What one attribute, or one instance of it, is qualified by: its qualifiers and its
/// sub-attributes (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Getters)]
#[getset(get = "pub")]
pub struct AttributeMetadata {
    /// The qualifiers, each by what it is.
    qualifiers: QualifierValues,
    /// The sub-attributes, keyed by name in declaration order.
    sub_attributes: SubAttributes,
}

impl AttributeMetadata {
    /// The metadata of `qualifiers` and `sub_attributes`.
    #[must_use]
    pub const fn new(qualifiers: QualifierValues, sub_attributes: SubAttributes) -> AttributeMetadata {
        AttributeMetadata { qualifiers, sub_attributes }
    }

    /// Whether the attribute is qualified by nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.qualifiers.is_empty() && self.sub_attributes.is_empty()
    }
}
