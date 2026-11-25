use crate::{
    conversion::list_conversion::ListConversion,
    document::{attribute_declaration::SubAttributes, qualifiers::Qualifiers, template_form::TemplateForm, value_declaration::ValueDeclaration},
};
use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_ngsi_ld::entity::value_type::ValueType;
use derive_where::derive_where;
use getset::{CopyGetters, Getters};
use typed_builder::TypedBuilder;

/// A `ListProperty`'s `valueList` member and how its items are read.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct ListPropertyValue<F: TemplateForm> {
    /// What the list is read from.
    #[getset(get = "pub")]
    value: ValueDeclaration<F>,
    /// How its items are read: kept as read, or each read one way.
    #[getset(get_copy = "pub")]
    reading: ListConversion,
    /// What may be lost bringing a geometry an item reading reads to the type it names.
    #[getset(get_copy = "pub")]
    geometry: GeometryPolicy,
}

impl<F: TemplateForm> ListPropertyValue<F> {
    /// The list read from `value`, its items read as `reading` reads them, under `geometry`.
    #[must_use]
    pub const fn new(value: ValueDeclaration<F>, reading: ListConversion, geometry: GeometryPolicy) -> ListPropertyValue<F> {
        ListPropertyValue { value, reading, geometry }
    }
}

/// A `ListProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.36-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct ListPropertyDeclaration<F: TemplateForm> {
    /// The `valueList` and how its items are read.
    value: ListPropertyValue<F>,
    /// The datatype of each item, written as its `valueType` member exactly as declared.
    #[builder(default)]
    value_type: Option<ValueType>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the value.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
