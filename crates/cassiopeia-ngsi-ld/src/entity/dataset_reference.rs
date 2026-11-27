use crate::entity::{dataset_id::DatasetId, error::Result};
use serde::{Deserialize, Serialize};

/// The attribute instance the text of a `datasetId` names (ETSI GS CIM 009 v1.9.1 clause 4.5.5.1):
/// the default instance, by the JSON-LD keyword `@none`, or the instance of a dataset, by its URI.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DatasetReference {
    /// The default instance, written without a `datasetId`.
    Default,
    /// The instance of this dataset.
    Named(DatasetId),
}

impl DatasetReference {
    /// The JSON-LD keyword a `datasetId` names the default instance with (clause 4.5.5.1).
    pub const DEFAULT_INSTANCE: &'static str = "@none";

    /// The instance `text` names.
    ///
    /// # Errors
    /// Returns [`NgsiLdError::InvalidDatasetId`](crate::entity::error::NgsiLdError::InvalidDatasetId)
    /// when `text` is neither `@none` nor a URI a [`DatasetId`] holds.
    pub fn read(text: &str) -> Result<DatasetReference> {
        if text == DatasetReference::DEFAULT_INSTANCE {
            return Ok(DatasetReference::Default);
        }
        DatasetId::new(text).map(DatasetReference::Named)
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{dataset_id::DatasetId, dataset_reference::DatasetReference, error::NgsiLdError};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_none_keyword_names_the_default_instance() {
        assert_eq!(DatasetReference::read("@none").unwrap(), DatasetReference::Default);
    }

    #[test]
    fn a_uri_names_the_instance_of_its_dataset_in_its_normal_form() {
        assert_eq!(
            DatasetReference::read("URN:NGSI-LD:Dataset:gfs").unwrap(),
            DatasetReference::Named(DatasetId::new("urn:ngsi-ld:Dataset:gfs").unwrap())
        );
    }

    #[test]
    fn text_that_is_neither_none_nor_a_uri_is_refused_naming_the_text() {
        for text in ["gfs model", " @none ", ""] {
            assert!(
                matches!(DatasetReference::read(text), Err(NgsiLdError::InvalidDatasetId { rejected }) if rejected.as_ref() == text),
                "{text}"
            );
        }
    }

    #[test]
    fn a_reference_round_trips_through_its_wire_form() {
        for reference in [
            DatasetReference::Default,
            DatasetReference::Named(DatasetId::new("urn:ngsi-ld:Dataset:a").unwrap()),
        ] {
            let encoded = serde_json::to_string(&reference).unwrap();

            assert_eq!(serde_json::from_str::<DatasetReference>(&encoded).unwrap(), reference);
        }
    }
}
