use cassiopeia_mapping::{
    conversion::value_reading::{IdentifierReading, ValueReading},
    transformation::Transformation,
};
use cassiopeia_ngsi_ld::value::types::TemporalValueType;

/// The reading the v4 `transformation` token names, or `None` for `array`, which reads no single
/// value.
#[must_use]
pub(crate) const fn reading_of(transformation: Transformation) -> Option<ValueReading> {
    match transformation {
        Transformation::Boolean => Some(ValueReading::Boolean),
        Transformation::Integer => Some(ValueReading::Integer),
        Transformation::Float => Some(ValueReading::Float),
        Transformation::String => Some(ValueReading::Text),
        Transformation::Iri => Some(ValueReading::Identifier(IdentifierReading::Iri)),
        Transformation::Urn => Some(ValueReading::Identifier(IdentifierReading::Urn)),
        Transformation::Object => Some(ValueReading::Object),
        Transformation::Json => Some(ValueReading::Json),
        Transformation::DateTime => Some(ValueReading::Temporal(TemporalValueType::DateTime)),
        Transformation::Date => Some(ValueReading::Temporal(TemporalValueType::Date)),
        Transformation::Time => Some(ValueReading::Temporal(TemporalValueType::Time)),
        Transformation::Array => None,
        Transformation::Geometry
        | Transformation::Point
        | Transformation::MultiPoint
        | Transformation::LineString
        | Transformation::MultiLineString
        | Transformation::Polygon
        | Transformation::MultiPolygon => match transformation.geometry_target() {
            Some(target) => Some(ValueReading::Geometry(target)),
            None => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::transformation_reading::reading_of;
    use cassiopeia_geometry::{geometry::GeometryKind, target::GeometryTarget};
    use cassiopeia_mapping::{
        conversion::value_reading::{IdentifierReading, ValueReading},
        transformation::Transformation,
    };
    use cassiopeia_ngsi_ld::value::types::TemporalValueType;
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    #[test]
    fn each_transformation_but_array_names_its_reading() {
        assert_eq!(reading_of(Transformation::String), Some(ValueReading::Text));
        assert_eq!(reading_of(Transformation::Date), Some(ValueReading::Temporal(TemporalValueType::Date)));
        assert_eq!(reading_of(Transformation::Geometry), Some(ValueReading::Geometry(GeometryTarget::Preserve)));
        assert_eq!(
            reading_of(Transformation::Polygon),
            Some(ValueReading::Geometry(GeometryTarget::Coerce(GeometryKind::Polygon)))
        );
        assert_eq!(reading_of(Transformation::Iri), Some(ValueReading::Identifier(IdentifierReading::Iri)));
        assert_eq!(reading_of(Transformation::Urn), Some(ValueReading::Identifier(IdentifierReading::Urn)));
        assert_eq!(reading_of(Transformation::Array), None);
    }

    #[test]
    fn a_reading_targets_the_geometry_its_transformation_names() {
        for transformation in Transformation::iter().filter(|transformation| *transformation != Transformation::Array) {
            assert_eq!(
                reading_of(transformation).and_then(ValueReading::geometry_target),
                transformation.geometry_target(),
                "{transformation}"
            );
        }
    }

    #[test]
    fn the_transformation_reading_a_time_data_type_reads_that_data_type() {
        for value_type in [TemporalValueType::DateTime, TemporalValueType::Date, TemporalValueType::Time] {
            assert_eq!(reading_of(Transformation::reading(value_type)), Some(ValueReading::Temporal(value_type)));
        }
    }
}
