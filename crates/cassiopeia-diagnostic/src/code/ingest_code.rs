use strum::{Display, EnumCount, EnumIter, EnumMessage};

/// Why a source could not be brought into the pipeline as records, or was brought in with a shape
/// other than the one it states.
#[derive(Clone, Copy, Debug, Display, EnumCount, EnumIter, EnumMessage, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[strum(serialize_all = "kebab-case")]
pub enum IngestCode {
    /// Columns of a tabular source asked for a record key another column holds, so each was read
    /// by a generated key instead.
    ColumnsRenamed,
    /// Rows of a tabular source had another number of fields than the table, so each was skipped.
    RowsMisshapen,
    /// A table of a source holding several failed before its first row was read, so it was skipped
    /// and the other tables were read.
    TableUnreadable,
    /// A time variable in a model calendar held dates the Gregorian calendar does not have, such as
    /// `360_day` February 30, which name no instant, so the records keep them as they are labelled.
    DatesNonexistent,
    /// Variables of a `NetCDF` file, data variables or coordinates, could not be placed on its grid or
    /// at its stations' observations, or hold values no record carries, so the records do not carry
    /// them.
    VariablesSkipped,
    /// A `NetCDF-4` file holds subgroups, which are not read, so only its root group gave records.
    SubgroupsUnread,
    /// Elements of a `NetCDF` contiguous ragged array follow the last station's run, so they belong to
    /// no station and gave no records.
    ElementsUnassigned,
    /// Coordinates of a source name no coordinate reference system, a shapefile layer having no `.prj`
    /// or a `GeoPackage` table an `undefined` one, so they were taken as EPSG:4326 and emitted
    /// unchanged.
    CrsAssumed,
    /// Readings of one SensorThings Thing observe the same property, so each but the first, Datastreams
    /// before `MultiDatastream` elements and each by ascending id, is read by a generated reading key
    /// instead of the property's name.
    ReadingsRenamed,
    /// SensorThings Things have Locations and none in `GeoJSON`, so their records have no `location`,
    /// or attributes of an NGSI-v2 location type hold values that give no `GeoJSON` geometry, so their
    /// members have no `geometry`.
    LocationsUnreadable,
    /// SensorThings Observations hold a `FeatureOfInterest` that is no `GeoJSON`, so their readings'
    /// `featureOfInterest` has no `feature`.
    FeaturesOfInterestUnreadable,
    /// SensorThings Observations hold a `phenomenonTime` that names no instant, so their readings
    /// were dropped.
    PhenomenonTimesUnreadable,
    /// Observations of SensorThings `MultiDatastreams` hold a `result` that is no array with one value
    /// per `ObservedProperty`, so they gave no readings.
    MultiResultsUnreadable,
    /// SensorThings `HistoricalLocations` hold a `time` that names no instant, or no Location in
    /// `GeoJSON`, so they gave no records.
    HistoricalLocationsUnreadable,
    /// Entity lines of an NGSI-v2 snapshot lack a text `id` or `type`, so they gave no records, or
    /// members of entities are no attribute object with a text `type`, so they were left out of
    /// `attributes`.
    EntitiesMisshapen,
    /// The source could not be fetched or opened.
    SourceUnavailable,
    /// The payload's format could not be determined from its content.
    FormatUndetected,
    /// The detected format has no ingestor registered for it.
    Unroutable,
    /// A stage handoff closed before the payload or its records could be passed on.
    StreamClosed,
    /// The payload's records could not be read or parsed.
    RecordsUnreadable,
}

#[cfg(test)]
mod tests {
    use crate::code::ingest_code::IngestCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_ingest_code_renders_a_kebab_case_token() {
        assert_eq!(IngestCode::RecordsUnreadable.to_string(), "records-unreadable");
        assert_eq!(IngestCode::ColumnsRenamed.to_string(), "columns-renamed");
        assert_eq!(IngestCode::RowsMisshapen.to_string(), "rows-misshapen");
        assert_eq!(IngestCode::TableUnreadable.to_string(), "table-unreadable");
        assert_eq!(IngestCode::DatesNonexistent.to_string(), "dates-nonexistent");
        assert_eq!(IngestCode::VariablesSkipped.to_string(), "variables-skipped");
        assert_eq!(IngestCode::SubgroupsUnread.to_string(), "subgroups-unread");
        assert_eq!(IngestCode::ElementsUnassigned.to_string(), "elements-unassigned");
        assert_eq!(IngestCode::CrsAssumed.to_string(), "crs-assumed");
        assert_eq!(IngestCode::ReadingsRenamed.to_string(), "readings-renamed");
        assert_eq!(IngestCode::LocationsUnreadable.to_string(), "locations-unreadable");
        assert_eq!(IngestCode::FeaturesOfInterestUnreadable.to_string(), "features-of-interest-unreadable");
        assert_eq!(IngestCode::PhenomenonTimesUnreadable.to_string(), "phenomenon-times-unreadable");
        assert_eq!(IngestCode::MultiResultsUnreadable.to_string(), "multi-results-unreadable");
        assert_eq!(IngestCode::HistoricalLocationsUnreadable.to_string(), "historical-locations-unreadable");
        assert_eq!(IngestCode::EntitiesMisshapen.to_string(), "entities-misshapen");
    }
}
