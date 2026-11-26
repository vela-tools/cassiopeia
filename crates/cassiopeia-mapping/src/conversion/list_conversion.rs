use crate::conversion::{reading_name::ReadingName, value_reading::ValueReading};
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_ngsi_ld::value::types::TemporalValueType;

/// How a `ListProperty` builds its `valueList` (ETSI GS CIM 009 v1.9.1 clause 4.5.21.2): every
/// source part gathered into one list, its items kept as read or each read one way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListConversion {
    /// Every item kept as the source holds it: no transformation, or `array`.
    AsRead,
    /// Every item read as the reading names, so the transformation types the list's content.
    Each(ValueReading),
}

impl ListConversion {
    /// How a `ListProperty` reads each item: as `reading` names, a geometry built as `target`
    /// names, as the time a time `valueType` names, or as it is.
    #[must_use]
    pub const fn named(reading: Option<ReadingName>, time: Option<TemporalValueType>, target: GeometryTarget) -> ListConversion {
        match (reading, time) {
            (Some(reading), _) => ListConversion::Each(ValueReading::named(reading, target)),
            (None, Some(time)) => ListConversion::Each(ValueReading::Temporal(time)),
            (None, None) => ListConversion::AsRead,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::conversion::{list_conversion::ListConversion, reading_name::ReadingName, value_reading::ValueReading};
    use cassiopeia_geometry::target::GeometryTarget;
    use cassiopeia_ngsi_ld::value::types::TemporalValueType;
    use pretty_assertions::assert_eq;

    #[test]
    fn no_reading_and_no_time_keeps_every_item_as_read() {
        assert_eq!(ListConversion::named(None, None, GeometryTarget::Preserve), ListConversion::AsRead);
    }

    #[test]
    fn a_named_reading_reads_each_item() {
        assert_eq!(
            ListConversion::named(Some(ReadingName::Integer), None, GeometryTarget::Preserve),
            ListConversion::Each(ValueReading::Integer)
        );
    }

    #[test]
    fn a_time_value_type_reads_each_item_as_that_time() {
        assert_eq!(
            ListConversion::named(None, Some(TemporalValueType::Date), GeometryTarget::Preserve),
            ListConversion::Each(ValueReading::Temporal(TemporalValueType::Date))
        );
    }
}
