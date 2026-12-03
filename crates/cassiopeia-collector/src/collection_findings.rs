use crate::sensorthings::collection_findings::SensorThingsFindings;

/// What a collection found that the run carries on past, as the collector that ran found it, for
/// the run to report once collection has ended.
#[derive(Debug, PartialEq, Eq)]
pub enum CollectionFindings {
    /// A collection of files, each read as it is found, which finds nothing to report.
    Files,
    /// A read of a SensorThings API server.
    SensorThings(SensorThingsFindings),
}
