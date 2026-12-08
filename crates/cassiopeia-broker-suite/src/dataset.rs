//! The datasets the scenarios share: lists of entities, or templates entities are generated from.

use crate::{
    format_error::{Document, FormatError},
    generator::Generator,
    ngsi_entity::PlacedEntity,
    suite_folders::SuiteFolders,
};
use derive_more::{AsRef, Display};
use serde::Deserialize;
use std::{fs::read_to_string, path::PathBuf};
use thiserror::Error;

/// The name of a dataset: the stem of its file in `scenarios/datasets/`, lowercase letters, digits
/// and `-`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct DatasetName(String);

impl DatasetName {
    /// The dataset's file.
    pub(crate) fn file(&self, folders: &SuiteFolders) -> PathBuf {
        folders.datasets().join(format!("{}.json5", self.0))
    }

    /// The script that writes the dataset straight into the broker's database, beside its file.
    pub(crate) fn mongo_form(&self, folders: &SuiteFolders) -> PathBuf {
        folders.datasets().join(format!("{}.mongo.js", self.0))
    }
}

impl TryFrom<String> for DatasetName {
    type Error = DatasetNameError;

    fn try_from(text: String) -> Result<DatasetName, DatasetNameError> {
        let legal = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if legal { Ok(DatasetName(text)) } else { Err(DatasetNameError { text }) }
    }
}

/// A text that is no dataset name.
#[derive(Debug, Error)]
#[error("`{text}` is no dataset name, which holds lowercase letters, digits and `-`")]
pub(crate) struct DatasetNameError {
    /// The text read.
    text: String,
}

/// A dataset, as its file holds it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Dataset {
    /// Entities listed one by one, each with its service path, written one by one with
    /// `POST /v2/entities` unless a step writes them another way.
    Entities(Vec<PlacedEntity>),
    /// Entities generated from a template, as many as the step asks for, written in batches with
    /// `POST /v2/op/update`.
    Generate(Generator),
}

impl Dataset {
    /// Reads the dataset `name`.
    pub(crate) fn read(folders: &SuiteFolders, name: &DatasetName) -> Result<Dataset, FormatError> {
        let path = name.file(folders);
        // The failure owns the path, which the parse below still reads from.
        let text = read_to_string(&path).map_err(|source| FormatError::Unreadable { path: path.clone(), source })?;
        serde_json5::from_str(&text).map_err(|source| FormatError::Unparsable {
            path,
            document: Document::Dataset,
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        dataset::{Dataset, DatasetName},
        suite_folders::SuiteFolders,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn madrid_air_lists_the_five_entities_of_the_snapshot_fixture_in_their_paths() {
        let name = DatasetName::try_from("madrid-air".to_owned()).unwrap();
        let Dataset::Entities(entities) = Dataset::read(&SuiteFolders::of_crate(), &name).unwrap() else {
            panic!("a list of entities")
        };

        let placed: Vec<(String, String)> = entities
            .iter()
            .map(|placed| {
                let path = placed.service_path.as_ref().map_or("/".to_owned(), ToString::to_string);
                (placed.entity.id().to_owned(), path)
            })
            .collect();
        assert_eq!(
            placed,
            [
                ("Madrid-28079004".to_owned(), "/Madrid/Stations".to_owned()),
                ("urn:ngsi-ld:AirQualityObserved:Madrid-28079008".to_owned(), "/Madrid/Stations".to_owned()),
                ("d-17".to_owned(), "/Madrid/Devices".to_owned()),
                ("urn:ngsi-ld:Device:d-18".to_owned(), "/Madrid/Devices".to_owned()),
                ("alert-7".to_owned(), "/".to_owned()),
            ]
        );
    }

    #[test]
    fn a_dataset_name_holds_no_path() {
        assert!(DatasetName::try_from("../madrid".to_owned()).is_err());
    }
}
