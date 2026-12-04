use cassiopeia_ngsi_v2::snapshot::error::SnapshotError;
use thiserror::Error;

/// Why an NGSI-v2 snapshot cannot be read into records.
#[derive(Debug, Error)]
pub enum NgsiV2IngestError {
    /// The ingestor was handed an in-memory byte payload; it streams a file.
    #[error("the NGSI-v2 ingestor requires a file, not bytes")]
    RequiresFile,

    /// The snapshot file breaks one of its own rules.
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::error::NgsiV2IngestError;
    use cassiopeia_ngsi_v2::snapshot::error::SnapshotError;

    #[test]
    fn a_snapshot_failure_reads_as_the_snapshot_states_it() {
        let error = NgsiV2IngestError::from(SnapshotError::MissingHeader);

        assert_eq!(error.to_string(), SnapshotError::MissingHeader.to_string());
    }
}
