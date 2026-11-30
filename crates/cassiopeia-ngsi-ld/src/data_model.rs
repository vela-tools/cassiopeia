use crate::{
    entity::{
        error::{NgsiLdError, Result},
        name::NameBuf,
    },
    qualified_data_model::QualifiedDataModel,
};
use derive_more::Display;
use lazy_regex::regex_is_match;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};
use std::{result::Result as StdResult, str::FromStr};

/// The start of the name of every repository Smart Data Models publishes a model from, such as
/// `dataModel.Weather`.
const PUBLISHED_PREFIX: &str = "dataModel.";

/// The repository half of a qualified Smart Data Model identifier, such as `dataModel.OCF`.
///
/// Smart Data Models are published per subject repository; the repository qualifier is what
/// disambiguates two models that share a name across subjects.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display)]
#[display("{_0}")]
pub struct DataModelRepository(String);

impl DataModelRepository {
    /// Builds a repository qualifier, rejecting anything that is not a dot-separated
    /// sequence of alphanumeric segments.
    ///
    /// # Errors
    /// Returns [`NgsiLdError::InvalidDataModelRepository`] when `value` is malformed.
    pub fn new(value: impl Into<String>) -> Result<DataModelRepository> {
        let value = value.into();
        if regex_is_match!(r"^[A-Za-z][A-Za-z0-9]*(?:\.[A-Za-z][A-Za-z0-9]*)*$", &value) {
            Ok(DataModelRepository(value))
        } else {
            Err(NgsiLdError::InvalidDataModelRepository { rejected: value.into() })
        }
    }

    /// The qualifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the repository is named the way Smart Data Models names every repository it
    /// publishes, `dataModel.<Subject>`, so a near miss such as `datamodel.Weather` names none.
    #[must_use]
    pub fn has_published_name(&self) -> bool {
        self.0.starts_with(PUBLISHED_PREFIX)
    }
}

/// A Smart Data Model identifier, optionally qualified by the repository that publishes it.
///
/// Written in a mapping as either `Sensor` or `dataModel.OCF/Sensor`. The unqualified form
/// resolves against the whole catalog, so it is only unambiguous when a single repository
/// publishes that model name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display)]
pub enum DataModel {
    /// A model named together with its publishing repository.
    #[display("{_0}")]
    Qualified(QualifiedDataModel),

    /// A model named on its own, to be resolved against the whole catalog.
    #[display("{name}")]
    Unqualified {
        /// The model name, which is also the NGSI-LD entity type.
        name: NameBuf,
    },
}

impl DataModel {
    /// The NGSI-LD entity type this model maps to, which is the model name without its
    /// repository qualifier.
    #[must_use]
    pub const fn entity_type(&self) -> &NameBuf {
        match self {
            DataModel::Qualified(model) => model.name(),
            DataModel::Unqualified { name } => name,
        }
    }

    /// The publishing repository, when the identifier carries one.
    #[must_use]
    pub const fn repository(&self) -> Option<&DataModelRepository> {
        match self {
            DataModel::Qualified(model) => Some(model.repository()),
            DataModel::Unqualified { .. } => None,
        }
    }
}

// Manual because a `/` decides which variant is produced, which no derive expresses.
impl FromStr for DataModel {
    type Err = NgsiLdError;

    fn from_str(value: &str) -> StdResult<DataModel, Self::Err> {
        if value.contains('/') {
            QualifiedDataModel::from_str(value).map(DataModel::Qualified)
        } else {
            Ok(DataModel::Unqualified { name: NameBuf::new(value)? })
        }
    }
}

// Manual because the wire form is the single `Display` string, not the enum's variant structure.
impl Serialize for DataModel {
    fn serialize<S>(&self, serializer: S) -> StdResult<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

// Manual for the same reason as `Serialize`: the wire form is a single string.
impl<'de> Deserialize<'de> for DataModel {
    fn deserialize<D>(deserializer: D) -> StdResult<DataModel, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        DataModel::from_str(&value).map_err(DeError::custom)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        data_model::{DataModel, DataModelRepository},
        qualified_data_model::QualifiedDataModel,
    };
    use pretty_assertions::assert_eq;
    use std::str::FromStr;

    #[test]
    fn qualified_identifier_splits_into_repository_and_name() {
        let model = DataModel::from_str("dataModel.OCF/Sensor").unwrap();

        assert_eq!(
            model,
            DataModel::Qualified(QualifiedDataModel::new(
                DataModelRepository::new("dataModel.OCF").unwrap(),
                "Sensor".parse().unwrap()
            ))
        );
        assert_eq!(model.entity_type().as_str(), "Sensor");
    }

    #[test]
    fn unqualified_identifier_keeps_the_whole_string_as_the_entity_type() {
        let model = DataModel::from_str("AirQualityObserved").unwrap();

        assert_eq!(model.entity_type().as_str(), "AirQualityObserved");
        assert_eq!(model.repository(), None);
    }

    #[test]
    fn display_round_trips_through_from_str() {
        for input in ["dataModel.OCF/Sensor", "AirQualityObserved"] {
            assert_eq!(DataModel::from_str(input).unwrap().to_string(), input);
        }
    }

    #[test]
    fn only_a_repository_named_data_model_and_a_subject_has_a_published_name() {
        assert!(DataModelRepository::new("dataModel.Weather").unwrap().has_published_name());
        for unpublished in ["datamodel.Weather", "acme.Sensors", "dataModel", "DataModel.Weather"] {
            assert!(!DataModelRepository::new(unpublished).unwrap().has_published_name(), "{unpublished}");
        }
    }

    #[test]
    fn repository_qualifier_rejects_a_path_separator() {
        assert!(DataModelRepository::new("dataModel.OCF/Sensor").is_err());
    }

    #[test]
    fn model_name_that_is_not_a_valid_ngsi_ld_name_is_rejected() {
        assert!(DataModel::from_str("dataModel.OCF/9Sensor").is_err());
    }

    #[test]
    fn deserializes_from_a_plain_json_string() {
        let model: DataModel = serde_json::from_str(r#""dataModel.Weather/WeatherObserved""#).unwrap();

        assert_eq!(model.entity_type().as_str(), "WeatherObserved");
        assert_eq!(serde_json::to_string(&model).unwrap(), r#""dataModel.Weather/WeatherObserved""#);
    }
}
