use crate::conversion::{reading_name::ReadingName, value_reading::ValueReading};
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_ngsi_ld::value::types::TemporalValueType;

/// How a `Property` builds its value: one value read one way, or every value gathered into a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyConversion {
    /// One value, read as the reading names.
    One(ValueReading),
    /// Every source part gathered into one JSON array, the `array` transformation.
    Array,
}

impl PropertyConversion {
    /// How a `Property` reads its value: as `reading` names, a geometry built as `target` names, as
    /// the time a time `valueType` names, or as it is.
    #[must_use]
    pub const fn named(reading: Option<ReadingName>, time: Option<TemporalValueType>, target: GeometryTarget) -> PropertyConversion {
        match (reading, time) {
            (Some(ReadingName::Array), _) => PropertyConversion::Array,
            (Some(reading), _) => PropertyConversion::One(ValueReading::named(reading, target)),
            (None, Some(time)) => PropertyConversion::One(ValueReading::Temporal(time)),
            (None, None) => PropertyConversion::One(ValueReading::AsRead),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::conversion::{property_conversion::PropertyConversion, reading_name::ReadingName, value_reading::ValueReading};
    use cassiopeia_geometry::{geometry::GeometryKind, target::GeometryTarget};
    use cassiopeia_ngsi_ld::value::types::TemporalValueType;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_array_reading_gathers_every_part_into_one_list() {
        assert_eq!(
            PropertyConversion::named(Some(ReadingName::Array), None, GeometryTarget::Preserve),
            PropertyConversion::Array
        );
    }

    #[test]
    fn a_named_reading_reads_one_value() {
        assert_eq!(
            PropertyConversion::named(Some(ReadingName::Number), None, GeometryTarget::Preserve),
            PropertyConversion::One(ValueReading::Float)
        );
    }

    #[test]
    fn a_time_value_type_without_a_reading_reads_that_time() {
        assert_eq!(
            PropertyConversion::named(None, Some(TemporalValueType::DateTime), GeometryTarget::Preserve),
            PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime))
        );
    }

    #[test]
    fn no_reading_and_no_time_reads_the_value_as_it_is() {
        assert_eq!(
            PropertyConversion::named(None, None, GeometryTarget::Preserve),
            PropertyConversion::One(ValueReading::AsRead)
        );
    }

    #[test]
    fn the_geometry_reading_builds_the_geometry_the_target_names() {
        assert_eq!(
            PropertyConversion::named(Some(ReadingName::Geometry), None, GeometryTarget::Coerce(GeometryKind::Point)),
            PropertyConversion::One(ValueReading::Geometry(GeometryTarget::Coerce(GeometryKind::Point)))
        );
    }
}
