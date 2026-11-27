use crate::entity::{
    error::{NgsiLdError, Result},
    ngsi_ld_uri::NgsiLdUri,
};
use derive_more::{Display, Into};
use serde::{Deserialize, Serialize};

/// The dataset an attribute instance belongs to, as its `datasetId` member names it (ETSI GS CIM 009
/// v1.9.1 clause 4.5.5.1).
///
/// Clause 4.5.5.1 types `datasetId` as a URI, so any absolute URI (RFC 3986) is held, a URN or not,
/// as [`NgsiLdUri`] holds it. Clause 4.5.5.1 also admits the JSON-LD keyword `@none`, which names the
/// default instance; that instance is written without a `datasetId`, so `@none` is no `DatasetId`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Display, Into, Serialize, Deserialize)]
#[display("{_0}")]
#[serde(try_from = "String", into = "NgsiLdUri")]
pub struct DatasetId(NgsiLdUri);

impl DatasetId {
    /// Builds a dataset id from the text a mapping resolved.
    ///
    /// # Errors
    /// Returns [`NgsiLdError::InvalidDatasetId`] when `text` is no absolute URI, or names the `urn`
    /// scheme and is no URN.
    pub fn new(text: &str) -> Result<DatasetId> {
        NgsiLdUri::parse(text.to_owned())
            .map(DatasetId)
            .map_err(|_| NgsiLdError::InvalidDatasetId { rejected: text.into() })
    }

    /// The dataset id as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl TryFrom<String> for DatasetId {
    type Error = NgsiLdError;

    fn try_from(text: String) -> Result<DatasetId> {
        DatasetId::new(&text)
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{dataset_id::DatasetId, error::NgsiLdError};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_urn_is_kept_as_written() {
        assert_eq!(DatasetId::new("urn:ngsi-ld:Dataset:gfs").unwrap().as_str(), "urn:ngsi-ld:Dataset:gfs");
    }

    #[test]
    fn a_urn_in_another_case_is_held_in_its_normal_form() {
        assert_eq!(DatasetId::new("URN:NGSI-LD:Dataset:gfs").unwrap().as_str(), "urn:ngsi-ld:Dataset:gfs");
    }

    #[test]
    fn an_absolute_uri_that_is_no_urn_is_kept_as_written() {
        assert_eq!(
            DatasetId::new("https://example.org/datasets/gfs").unwrap().as_str(),
            "https://example.org/datasets/gfs"
        );
    }

    #[test]
    fn text_that_names_no_dataset_is_refused_naming_the_text() {
        for text in ["gfs model", "datasets/gfs", "@none", "", "urn:x"] {
            let error = DatasetId::new(text).unwrap_err();

            assert!(
                matches!(&error, NgsiLdError::InvalidDatasetId { rejected } if rejected.as_ref() == text),
                "{text}: {error:?}"
            );
            assert!(error.to_string().contains(&format!("'{text}'")), "{text}: {error}");
        }
    }

    #[test]
    fn a_dataset_id_round_trips_through_json_as_a_plain_string() {
        let dataset_id: DatasetId = serde_json::from_str(r#""https://example.org/a""#).unwrap();

        assert_eq!(dataset_id, DatasetId::new("https://example.org/a").unwrap());
        assert_eq!(serde_json::to_string(&dataset_id).unwrap(), r#""https://example.org/a""#);
    }

    #[test]
    fn text_that_names_no_dataset_does_not_deserialize() {
        assert!(serde_json::from_str::<DatasetId>(r#""gfs model""#).is_err());
    }
}
