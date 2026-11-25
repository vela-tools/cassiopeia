use crate::{
    conversion::value_reading::IdentifierReading,
    document::{attribute_declaration::SubAttributes, qualifiers::Qualifiers, template_form::TemplateForm, value_declaration::ValueDeclaration},
};
use cassiopeia_ngsi_ld::entity::value_type::ValueType;
use derive_where::derive_where;
use getset::{CopyGetters, Getters};
use typed_builder::TypedBuilder;

/// A `VocabProperty`'s `vocab` member and the identifier it is read as.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct VocabPropertyValue<F: TemplateForm> {
    /// What the `vocab` is read from.
    #[getset(get = "pub")]
    value: ValueDeclaration<F>,
    /// The identifier it is read as.
    #[getset(get_copy = "pub")]
    reading: IdentifierReading,
}

impl<F: TemplateForm> VocabPropertyValue<F> {
    /// The `vocab` read from `value` as `reading` reads it.
    #[must_use]
    pub const fn new(value: ValueDeclaration<F>, reading: IdentifierReading) -> VocabPropertyValue<F> {
        VocabPropertyValue { value, reading }
    }
}

/// A `VocabProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.35-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct VocabPropertyDeclaration<F: TemplateForm> {
    /// The `vocab` and the identifier it is read as.
    value: VocabPropertyValue<F>,
    /// The datatype of the value, written as its `valueType` member exactly as declared.
    #[builder(default)]
    value_type: Option<ValueType>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the value.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
