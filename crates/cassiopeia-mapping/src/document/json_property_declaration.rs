use crate::{
    conversion::json_conversion::JsonConversion,
    document::{attribute_declaration::SubAttributes, qualifiers::Qualifiers, template_form::TemplateForm, value_declaration::ValueDeclaration},
};
use cassiopeia_ngsi_ld::entity::value_type::ValueType;
use derive_where::derive_where;
use getset::{CopyGetters, Getters};
use typed_builder::TypedBuilder;

/// A `JsonProperty`'s `json` member and what it is read as.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct JsonPropertyValue<F: TemplateForm> {
    /// What the JSON is read from.
    #[getset(get = "pub")]
    value: ValueDeclaration<F>,
    /// What it is read as: any JSON, an object, or an array.
    #[getset(get_copy = "pub")]
    reading: JsonConversion,
}

impl<F: TemplateForm> JsonPropertyValue<F> {
    /// The JSON read from `value` as `reading` reads it.
    #[must_use]
    pub const fn new(value: ValueDeclaration<F>, reading: JsonConversion) -> JsonPropertyValue<F> {
        JsonPropertyValue { value, reading }
    }
}

/// A `JsonProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.38-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct JsonPropertyDeclaration<F: TemplateForm> {
    /// The `json` and what it is read as.
    value: JsonPropertyValue<F>,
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
