use crate::{
    print_error::{PrintError, UnprintableConstruct},
    time_value_type::time_value_type,
};
use cassiopeia_geometry::{
    policy::GeometryPolicy,
    strategy::{Altitude, Winding},
    target::GeometryTarget,
};
use cassiopeia_mapping::{
    conversion::{
        json_conversion::JsonConversion,
        list_conversion::ListConversion,
        property_conversion::PropertyConversion,
        reading_name::ReadingName,
        value_reading::{IdentifierReading, ValueReading},
    },
    document::{
        coordinate_reading::CoordinateReading,
        geo_property_declaration::GeoPropertyValue,
        list_property_declaration::ListPropertyValue,
        property_declaration::PropertyValue,
        template_form::Written,
    },
    refusal::declaration_path::DeclarationPath,
};
use cassiopeia_ngsi_ld::{entity::value_type::ValueType, value::types::TemporalValueType};
use serde_json::{Map, Value as JsonValue};

/// The directives a declaration's reading is written as: `as`, and the `geometry` directive.
pub(crate) struct ReadingDirectives {
    /// The reading `as` names, or `None` when the declaration writes none.
    pub(crate) reading: Option<ReadingName>,
    /// The `geometry` directive, or `None` when the declaration writes none.
    pub(crate) geometry: Option<JsonValue>,
}

/// What one value reading is written as.
enum Named {
    /// `as` naming the reading, and the geometry type a geometry reading builds.
    As(ReadingName, Option<GeometryTarget>),
    /// The time a time `valueType` names, which implies the reading.
    Time(TemporalValueType),
    /// No reading: the value as it is.
    AsIs,
}

/// What `reading` is written as.
const fn named(reading: ValueReading) -> Named {
    match reading {
        ValueReading::Boolean => Named::As(ReadingName::Boolean, None),
        ValueReading::Integer => Named::As(ReadingName::Integer, None),
        ValueReading::Float => Named::As(ReadingName::Number, None),
        ValueReading::Text => Named::As(ReadingName::String, None),
        ValueReading::AsRead => Named::AsIs,
        ValueReading::Temporal(time) => Named::Time(time),
        ValueReading::Identifier(IdentifierReading::Iri) => Named::As(ReadingName::Iri, None),
        ValueReading::Identifier(IdentifierReading::Urn) => Named::As(ReadingName::Urn, None),
        ValueReading::Object => Named::As(ReadingName::Object, None),
        ValueReading::Json => Named::As(ReadingName::Json, None),
        ValueReading::Geometry(target) => Named::As(ReadingName::Geometry, Some(target)),
    }
}

/// The directives of a `Property`'s reading, the inverse of how `as`, a time `valueType` and the
/// `geometry` directive read: `as` for a named reading, nothing for a time the declared `valueType`
/// names or for the value as it is.
///
/// # Errors
/// Returns [`PrintError`] for a reading no v5 declaration of a `Property` reads.
pub(crate) fn property_directives(
    path: &DeclarationPath,
    value: &PropertyValue<Written>,
    value_type: Option<&ValueType>,
) -> Result<ReadingDirectives, PrintError> {
    let named = match value.reading() {
        PropertyConversion::Array => Named::As(ReadingName::Array, None),
        PropertyConversion::One(reading) => named(reading),
    };
    directives(path, named, value_type, value.geometry())
}

/// The directives of a `ListProperty`'s reading of each item (see [`property_directives`]).
///
/// # Errors
/// Returns [`PrintError`] for a reading no v5 declaration of a `ListProperty` reads.
pub(crate) fn list_directives(
    path: &DeclarationPath,
    value: &ListPropertyValue<Written>,
    value_type: Option<&ValueType>,
) -> Result<ReadingDirectives, PrintError> {
    let named = match value.reading() {
        ListConversion::AsRead => Named::AsIs,
        ListConversion::Each(ValueReading::AsRead) => return Err(PrintError::new(path.key("as"), UnprintableConstruct::ItemReadAsIs)),
        ListConversion::Each(reading) => named(reading),
    };
    directives(path, named, value_type, value.geometry())
}

/// The directives of a `GeoProperty`: the `geometry` directive alone.
///
/// # Errors
/// Returns [`PrintError`] for coordinates read as the numbers they already are, which no v5
/// declaration reads.
pub(crate) fn geo_directives(path: &DeclarationPath, value: &GeoPropertyValue<Written>) -> Result<ReadingDirectives, PrintError> {
    match value.coordinates() {
        CoordinateReading::FromText => Ok(ReadingDirectives {
            reading: None,
            geometry: geometry_directive(value.target(), value.geometry()),
        }),
        CoordinateReading::V4 => Err(PrintError::new(path.clone(), UnprintableConstruct::V4Coordinates)),
    }
}

/// The reading `as` names for a `JsonProperty`'s `json`, or `None` for the JSON it reads unless it
/// reads another way.
pub(crate) const fn json_reading(reading: JsonConversion) -> Option<ReadingName> {
    match reading {
        JsonConversion::Json => None,
        JsonConversion::Object => Some(ReadingName::Object),
        JsonConversion::Array => Some(ReadingName::Array),
    }
}

/// The reading `as` names for a `VocabProperty`'s values read as `reading`.
pub(crate) const fn identifier_reading(reading: Option<IdentifierReading>) -> Option<ReadingName> {
    match reading {
        Some(IdentifierReading::Iri) => Some(ReadingName::Iri),
        Some(IdentifierReading::Urn) => Some(ReadingName::Urn),
        None => None,
    }
}

/// The directives `named` is written as, beside the declared `value_type` and under `policy`.
fn directives(path: &DeclarationPath, named: Named, value_type: Option<&ValueType>, policy: GeometryPolicy) -> Result<ReadingDirectives, PrintError> {
    let time = value_type.and_then(time_value_type);
    let (reading, target) = match (named, time) {
        (Named::Time(read), Some(declared)) if read == declared => (None, None),
        (Named::Time(_), _) => return Err(PrintError::new(path.key("valueType"), UnprintableConstruct::TemporalWithoutValueType)),
        (Named::As(..) | Named::AsIs, Some(_)) => return Err(PrintError::new(path.key("valueType"), UnprintableConstruct::TimeValueTypeWithoutTimeReading)),
        (Named::As(reading, target), None) => (Some(reading), target),
        (Named::AsIs, None) => (None, None),
    };
    let geometry = match target {
        Some(target) => geometry_directive(target, policy),
        None if policy == GeometryPolicy::default() => None,
        None => return Err(PrintError::new(path.key("geometry"), UnprintableConstruct::GeometryWithoutGeometryReading)),
    };
    Ok(ReadingDirectives { reading, geometry })
}

/// The `geometry` directive building a geometry as `target` under `policy`, its members left out
/// where they are the default, or `None` when every member is.
fn geometry_directive(target: GeometryTarget, policy: GeometryPolicy) -> Option<JsonValue> {
    let mut members = Map::new();
    if let GeometryTarget::Coerce(kind) = target {
        members.insert("type".to_owned(), JsonValue::String(kind.to_string()));
    }
    if let Some(convert) = policy.convert() {
        members.insert("convert".to_owned(), JsonValue::String(convert.to_string()));
    }
    if *policy.winding() != Winding::default() {
        members.insert("winding".to_owned(), JsonValue::String(policy.winding().to_string()));
    }
    if *policy.altitude() != Altitude::default() {
        members.insert("altitude".to_owned(), JsonValue::String(policy.altitude().to_string()));
    }
    (!members.is_empty()).then_some(JsonValue::Object(members))
}
