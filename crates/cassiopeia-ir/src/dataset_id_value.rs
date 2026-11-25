use cassiopeia_ngsi_ld::value::types::Value;
use serde::{Deserialize, Serialize};

/// What an attribute instance's `datasetId` declaration resolved to (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DatasetIdValue {
    /// The value read, whose text names the dataset, or `@none`, the default instance.
    Value(Value),
    /// A `datasetId` whose template could not give one, already recorded where it was lost. Written
    /// without it, the instance would be the default instance, so the instance is lost with it.
    Lost,
}
