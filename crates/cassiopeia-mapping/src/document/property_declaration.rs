use crate::{
    conversion::property_conversion::PropertyConversion,
    document::{
        attribute_declaration::SubAttributes,
        qualifiers::{QualifierDeclaration, Qualifiers},
        template_form::TemplateForm,
        value_declaration::ValueDeclaration,
    },
};
use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_ngsi_ld::entity::value_type::ValueType;
use derive_where::derive_where;
use getset::{CopyGetters, Getters};
use typed_builder::TypedBuilder;

/// A `Property`'s value member and how it is read.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct PropertyValue<F: TemplateForm> {
    /// What the value is read from.
    #[getset(get = "pub")]
    value: ValueDeclaration<F>,
    /// How the value is read: one value read one way, or every part gathered into a list.
    #[getset(get_copy = "pub")]
    reading: PropertyConversion,
    /// What may be lost bringing a geometry the reading reads to the type it names; lossless-only
    /// unless declared, and of no use to a reading that reads no geometry.
    #[getset(get_copy = "pub")]
    geometry: GeometryPolicy,
}

impl<F: TemplateForm> PropertyValue<F> {
    /// The value read from `value` as `reading` reads it, under `geometry`.
    #[must_use]
    pub const fn new(value: ValueDeclaration<F>, reading: PropertyConversion, geometry: GeometryPolicy) -> PropertyValue<F> {
        PropertyValue { value, reading, geometry }
    }
}

/// A `Property` (ETSI GS CIM 009 v1.9.1 Table 5.2.5-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct PropertyDeclaration<F: TemplateForm> {
    /// The value and how it is read.
    value: PropertyValue<F>,
    /// The datatype of the value, written as its `valueType` member exactly as declared (clause
    /// 4.5.2).
    #[builder(default)]
    value_type: Option<ValueType>,
    /// The `unitCode` of the value.
    #[builder(default)]
    unit_code: Option<QualifierDeclaration<F>>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the value.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own (clause 4.5.2.2).
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
