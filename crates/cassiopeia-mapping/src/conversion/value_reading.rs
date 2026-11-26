use crate::conversion::reading_name::ReadingName;
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_ngsi_ld::value::types::TemporalValueType;

/// Which identifier an identifier reading parses and normalizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdentifierReading {
    /// An absolute IRI (RFC 3987 clause 2.2).
    Iri,
    /// A URN (RFC 8141 clause 2).
    Urn,
}

impl IdentifierReading {
    /// The identifier a `VocabProperty` reads each value as, when `reading` names one.
    #[must_use]
    pub const fn named(reading: Option<ReadingName>) -> Option<IdentifierReading> {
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
}

/// How one value read from a source, or assembled from nested `mappings`, becomes a single NGSI-LD
/// value: every transformation but `array`, which gathers several values into one list instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueReading {
    /// A boolean, from a boolean, the text that spells one, or a number read as its truthiness.
    Boolean,
    /// A 64-bit signed integer.
    Integer,
    /// A finite double-precision number.
    Float,
    /// Text: text as it is, and any other value as its compact JSON text.
    Text,
    /// The value as it is, keeping its JSON type: a number stays a number and text stays text.
    AsRead,
    /// A time value of the data type it names (ETSI GS CIM 009 v1.9.1 clause 4.6.3).
    Temporal(TemporalValueType),
    /// An identifier, parsed from text and written in its normal form.
    Identifier(IdentifierReading),
    /// A JSON object, or the object its JSON text spells.
    Object,
    /// The JSON value text spells, and any value that is not text as it is.
    Json,
    /// A `GeoJSON` geometry (RFC 7946 clause 3.1), kept as the source carries it or built as the type
    /// the target names.
    Geometry(GeometryTarget),
}

impl ValueReading {
    /// The reading of one value `reading` names, a geometry built as `target` names. `array`
    /// gathers the parts of a declaration rather than reading one value, so one value it reads is
    /// read as JSON.
    #[must_use]
    pub const fn named(reading: ReadingName, target: GeometryTarget) -> ValueReading {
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

    /// Whether this reading can turn a JSON object into a value.
    ///
    /// An object keeps itself under `object` and `json`, becomes its compact JSON text under
    /// `string`, and is read as the geometry it spells under a geometry reading. No object is a
    /// boolean, a number, a date-time, or an identifier, so those readings never apply to one, and an attribute
    /// assembling its value from nested `mappings`, whose value is always an object, cannot declare
    /// them.
    #[must_use]
    pub const fn applies_to_object(self) -> bool {
        match self {
            ValueReading::Text | ValueReading::AsRead | ValueReading::Object | ValueReading::Json | ValueReading::Geometry(_) => true,
            ValueReading::Boolean | ValueReading::Integer | ValueReading::Float | ValueReading::Temporal(_) | ValueReading::Identifier(_) => false,
        }
    }

    /// The time value data type this reading produces, or `None` when it reads no time.
    #[must_use]
    pub const fn temporal_type(self) -> Option<TemporalValueType> {
        match self {
            ValueReading::Temporal(temporal) => Some(temporal),
            ValueReading::Boolean
            | ValueReading::Integer
            | ValueReading::Float
            | ValueReading::Text
            | ValueReading::AsRead
            | ValueReading::Identifier(_)
            | ValueReading::Object
            | ValueReading::Json
            | ValueReading::Geometry(_) => None,
        }
    }

    /// What this reading asks a geometry to become, or `None` when it reads no geometry.
    #[must_use]
    pub const fn geometry_target(self) -> Option<GeometryTarget> {
        match self {
            ValueReading::Geometry(target) => Some(target),
            ValueReading::Boolean
            | ValueReading::Integer
            | ValueReading::Float
            | ValueReading::Text
            | ValueReading::AsRead
            | ValueReading::Temporal(_)
            | ValueReading::Identifier(_)
            | ValueReading::Object
            | ValueReading::Json => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::conversion::{
        reading_name::ReadingName,
        value_reading::{IdentifierReading, ValueReading},
    };
    use cassiopeia_geometry::{geometry::GeometryKind, target::GeometryTarget};
    use cassiopeia_ngsi_ld::value::types::TemporalValueType;
    use pretty_assertions::assert_eq;

    #[test]
    fn only_the_text_container_and_geometry_readings_apply_to_an_object() {
        for (reading, applies) in [
            (ValueReading::Text, true),
            (ValueReading::AsRead, true),
            (ValueReading::Object, true),
            (ValueReading::Json, true),
            (ValueReading::Geometry(GeometryTarget::Coerce(GeometryKind::Point)), true),
            (ValueReading::Boolean, false),
            (ValueReading::Integer, false),
            (ValueReading::Float, false),
            (ValueReading::Temporal(TemporalValueType::DateTime), false),
            (ValueReading::Temporal(TemporalValueType::Time), false),
            (ValueReading::Identifier(IdentifierReading::Iri), false),
            (ValueReading::Identifier(IdentifierReading::Urn), false),
        ] {
            assert_eq!(reading.applies_to_object(), applies, "{reading:?}");
        }
    }

    #[test]
    fn the_iri_and_urn_readings_name_their_identifier_and_no_other_reading_does() {
        assert_eq!(IdentifierReading::named(Some(ReadingName::Iri)), Some(IdentifierReading::Iri));
        assert_eq!(IdentifierReading::named(Some(ReadingName::Urn)), Some(IdentifierReading::Urn));
        assert_eq!(IdentifierReading::named(Some(ReadingName::String)), None);
        assert_eq!(IdentifierReading::named(None), None);
    }

    #[test]
    fn a_named_reading_reads_one_value_as_it_names() {
        assert_eq!(ValueReading::named(ReadingName::Number, GeometryTarget::Preserve), ValueReading::Float);
        assert_eq!(ValueReading::named(ReadingName::String, GeometryTarget::Preserve), ValueReading::Text);
        assert_eq!(
            ValueReading::named(ReadingName::Geometry, GeometryTarget::Coerce(GeometryKind::Polygon)),
            ValueReading::Geometry(GeometryTarget::Coerce(GeometryKind::Polygon))
        );
    }
}
