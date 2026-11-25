use crate::reader::Reader;
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_mapping::{
    conversion::{
        json_conversion::JsonConversion,
        list_conversion::ListConversion,
        property_conversion::PropertyConversion,
        reading_name::ReadingName,
        value_reading::{IdentifierReading, ValueReading},
    },
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
use serde_json::Value as JsonValue;
use std::str::FromStr;

/// Every reading, which a `Property` admits.
const EVERY_READING: [ReadingName; 10] = [
    ReadingName::String,
    ReadingName::Number,
    ReadingName::Integer,
    ReadingName::Boolean,
    ReadingName::Json,
    ReadingName::Array,
    ReadingName::Object,
    ReadingName::Iri,
    ReadingName::Urn,
    ReadingName::Geometry,
];

/// The readings a `ListProperty` applies to each item: every one but `array`.
const ITEM_READINGS: [ReadingName; 9] = [
    ReadingName::String,
    ReadingName::Number,
    ReadingName::Integer,
    ReadingName::Boolean,
    ReadingName::Json,
    ReadingName::Object,
    ReadingName::Iri,
    ReadingName::Urn,
    ReadingName::Geometry,
];

/// The readings `kind` admits for `as`.
pub(crate) const fn admitted(kind: NgsiLdAttributeKind) -> &'static [ReadingName] {
    match kind {
        NgsiLdAttributeKind::Property => &EVERY_READING,
        NgsiLdAttributeKind::ListProperty => &ITEM_READINGS,
        NgsiLdAttributeKind::JsonProperty => &[ReadingName::Json, ReadingName::Object, ReadingName::Array],
        NgsiLdAttributeKind::VocabProperty => &[ReadingName::Iri, ReadingName::Urn],
        NgsiLdAttributeKind::GeoProperty
        | NgsiLdAttributeKind::LanguageProperty
        | NgsiLdAttributeKind::Relationship
        | NgsiLdAttributeKind::ListRelationship => &[],
    }
}

/// The reading the `as` at `path` names for a declaration of `kind`.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a value
/// that names no reading, and for a reading `kind` does not admit, naming the readings it does.
pub(crate) fn read_reading(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue, kind: NgsiLdAttributeKind) -> Result<ReadingName> {
    let JsonValue::String(text) = value else {
        return Err(reader.refuse(path, RefusalReason::ReadingNotNamed));
    };
    let reading = ReadingName::from_str(&text).map_err(|_| {
        reader.refuse(
            path,
            RefusalReason::UnknownReading {
                written: text.into_boxed_str(),
            },
        )
    })?;
    if admitted(kind).contains(&reading) {
        Ok(reading)
    } else {
        Err(reader.refuse(
            path,
            RefusalReason::ReadingNotAdmitted {
                reading,
                kind,
                admitted: admitted(kind),
            },
        ))
    }
}

/// How a `Property` reads its value: as `reading` names, as the time a time `valueType` names, or
/// as it is.
pub(crate) const fn property_conversion(reading: Option<ReadingName>, time: Option<TemporalValueType>, target: GeometryTarget) -> PropertyConversion {
    match (reading, time) {
        (Some(ReadingName::Array), _) => PropertyConversion::Array,
        (Some(reading), _) => PropertyConversion::One(value_reading(reading, target)),
        (None, Some(time)) => PropertyConversion::One(ValueReading::Temporal(time)),
        (None, None) => PropertyConversion::One(ValueReading::AsRead),
    }
}

/// How a `ListProperty` reads each item: as `reading` names, as the time a time `valueType` names,
/// or as it is.
pub(crate) const fn list_conversion(reading: Option<ReadingName>, time: Option<TemporalValueType>, target: GeometryTarget) -> ListConversion {
    match (reading, time) {
        (Some(reading), _) => ListConversion::Each(value_reading(reading, target)),
        (None, Some(time)) => ListConversion::Each(ValueReading::Temporal(time)),
        (None, None) => ListConversion::AsRead,
    }
}

/// How a `JsonProperty` reads its `json`: as `reading` names, or as JSON, decoding text.
pub(crate) const fn json_conversion(reading: Option<ReadingName>) -> JsonConversion {
    match reading {
        Some(ReadingName::Object) => JsonConversion::Object,
        Some(ReadingName::Array) => JsonConversion::Array,
        Some(
            ReadingName::Json
            | ReadingName::String
            | ReadingName::Number
            | ReadingName::Integer
            | ReadingName::Boolean
            | ReadingName::Iri
            | ReadingName::Urn
            | ReadingName::Geometry,
        )
        | None => JsonConversion::Json,
    }
}

/// The identifier a `VocabProperty` reads each value as, when `reading` names one.
pub(crate) const fn vocab_reading(reading: Option<ReadingName>) -> Option<IdentifierReading> {
    match reading {
        Some(ReadingName::Iri) => Some(IdentifierReading::Iri),
        Some(ReadingName::Urn) => Some(IdentifierReading::Urn),
        Some(
            ReadingName::String
            | ReadingName::Number
            | ReadingName::Integer
            | ReadingName::Boolean
            | ReadingName::Json
            | ReadingName::Array
            | ReadingName::Object
            | ReadingName::Geometry,
        )
        | None => None,
    }
}

/// The reading of one value `reading` names, a geometry built as `target` names.
const fn value_reading(reading: ReadingName, target: GeometryTarget) -> ValueReading {
    match reading {
        ReadingName::String => ValueReading::Text,
        ReadingName::Number => ValueReading::Float,
        ReadingName::Integer => ValueReading::Integer,
        ReadingName::Boolean => ValueReading::Boolean,
        ReadingName::Json | ReadingName::Array => ValueReading::Json,
        ReadingName::Object => ValueReading::Object,
        ReadingName::Iri => ValueReading::Identifier(IdentifierReading::Iri),
        ReadingName::Urn => ValueReading::Identifier(IdentifierReading::Urn),
        ReadingName::Geometry => ValueReading::Geometry(target),
    }
}
