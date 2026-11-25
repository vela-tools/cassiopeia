use crate::document::{
    attribute_declaration::SubAttributes,
    coordinate_reading::CoordinateReading,
    qualifiers::Qualifiers,
    template_form::TemplateForm,
    value_declaration::ValueDeclaration,
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_ngsi_ld::entity::value_type::ValueType;
use derive_where::derive_where;
use getset::{CopyGetters, Getters};
use typed_builder::TypedBuilder;

/// A `GeoProperty`'s value member and the geometry it is read as.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(CopyGetters, Getters)]
pub struct GeoPropertyValue<F: TemplateForm> {
    /// What the geometry is read from.
    #[getset(get = "pub")]
    value: ValueDeclaration<F>,
    /// What the geometry becomes: kept as read, or built as one type.
    #[getset(get_copy = "pub")]
    target: GeometryTarget,
    /// What may be lost bringing the geometry to that type; lossless-only unless declared.
    #[getset(get_copy = "pub")]
    geometry: GeometryPolicy,
    /// How the coordinates of a geometry read from a `GeoJSON` object are read.
    #[getset(get_copy = "pub")]
    coordinates: CoordinateReading,
}

impl<F: TemplateForm> GeoPropertyValue<F> {
    /// The geometry read from `value` as `target`, under `geometry`, its coordinates read as
    /// `coordinates` says.
    #[must_use]
    pub const fn new(value: ValueDeclaration<F>, target: GeometryTarget, geometry: GeometryPolicy, coordinates: CoordinateReading) -> GeoPropertyValue<F> {
        GeoPropertyValue {
            value,
            target,
            geometry,
            coordinates,
        }
    }
}

/// A `GeoProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.7-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct GeoPropertyDeclaration<F: TemplateForm> {
    /// The geometry and what it is read as.
    value: GeoPropertyValue<F>,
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
