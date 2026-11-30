use crate::{
    data_model::DataModelRepository,
    entity::{error::NgsiLdError, name::NameBuf, type_name::TypeName},
};
use derive_more::Display;
use iri_rs::{Iri, iri};
use serde::{Deserialize, Serialize};
use std::{result::Result as StdResult, str::FromStr};

/// Where Smart Data Models publishes its models, each at `<repository>/<name>` below it.
const SMART_DATA_MODELS: Iri<&'static str> = iri!("https://smartdatamodels.org/");

/// A Smart Data Model named together with the repository that publishes it, such as
/// `dataModel.Weather/WeatherObserved`.
///
/// The repository is what tells two models of one name apart, such as `dataModel.Building/Building`
/// and `dataModel.S4BLDG/Building`, so only a qualified identifier names one model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[display("{repository}/{name}")]
#[serde(try_from = "String", into = "String")]
pub struct QualifiedDataModel {
    /// The publishing repository.
    repository: DataModelRepository,
    /// The model name, which is also the NGSI-LD entity type the model describes.
    name: NameBuf,
}

impl QualifiedDataModel {
    /// The model `name` that `repository` publishes.
    #[must_use]
    pub const fn new(repository: DataModelRepository, name: NameBuf) -> QualifiedDataModel {
        QualifiedDataModel { repository, name }
    }

    /// The publishing repository.
    #[must_use]
    pub const fn repository(&self) -> &DataModelRepository {
        &self.repository
    }

    /// The model name, which is also the NGSI-LD entity type the model describes.
    #[must_use]
    pub const fn name(&self) -> &NameBuf {
        &self.name
    }

    /// Whether `type_name` names this model's type: the model name itself, or the absolute IRI
    /// Smart Data Models publishes the model at, `https://smartdatamodels.org/<repository>/<name>`.
    ///
    /// The model's `@context` maps its name to that IRI, so an entity of either type means what the
    /// model describes (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    #[must_use]
    pub fn names(&self, type_name: &TypeName) -> bool {
        match type_name {
            TypeName::Name(name) => *name == self.name,
            TypeName::Iri(iri) => iri
                .as_str()
                .strip_prefix(SMART_DATA_MODELS.as_str())
                .and_then(|path| path.strip_prefix(self.repository.as_str()))
                .and_then(|path| path.strip_prefix('/'))
                .is_some_and(|name| name == self.name.as_str()),
        }
    }
}

// Manual because the split on `/` builds two validated halves, which no derive expresses.
impl FromStr for QualifiedDataModel {
    type Err = NgsiLdError;

    fn from_str(value: &str) -> StdResult<QualifiedDataModel, Self::Err> {
        let (repository, name) = value
            .split_once('/')
            .ok_or_else(|| NgsiLdError::UnqualifiedDataModel { rejected: value.into() })?;
        Ok(QualifiedDataModel::new(DataModelRepository::new(repository)?, NameBuf::new(name)?))
    }
}

// Manual for the reason `FromStr` is.
impl TryFrom<String> for QualifiedDataModel {
    type Error = NgsiLdError;

    fn try_from(text: String) -> StdResult<QualifiedDataModel, Self::Error> {
        QualifiedDataModel::from_str(&text)
    }
}

// Manual because the model is written as its qualified identifier, which no derive builds.
impl From<QualifiedDataModel> for String {
    fn from(model: QualifiedDataModel) -> String {
        model.to_string()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::{error::NgsiLdError, type_name::TypeName},
        qualified_data_model::QualifiedDataModel,
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::str::FromStr;

    fn weather_observed() -> QualifiedDataModel {
        QualifiedDataModel::from_str("dataModel.Weather/WeatherObserved").unwrap()
    }

    #[test]
    fn a_model_serializes_as_its_qualified_identifier_and_reads_back_only_from_one() {
        assert_eq!(serde_json::to_value(weather_observed()).unwrap(), json!("dataModel.Weather/WeatherObserved"));
        assert_eq!(
            serde_json::from_value::<QualifiedDataModel>(json!("dataModel.Weather/WeatherObserved")).unwrap(),
            weather_observed()
        );
        assert!(serde_json::from_value::<QualifiedDataModel>(json!("WeatherObserved")).is_err());
    }

    #[test]
    fn a_qualified_identifier_splits_into_its_repository_and_name_and_displays_as_written() {
        let model = weather_observed();

        assert_eq!(model.repository().as_str(), "dataModel.Weather");
        assert_eq!(model.name().as_str(), "WeatherObserved");
        assert_eq!(model.to_string(), "dataModel.Weather/WeatherObserved");
    }

    #[test]
    fn an_identifier_without_a_repository_is_unqualified() {
        assert!(matches!(
            QualifiedDataModel::from_str("WeatherObserved"),
            Err(NgsiLdError::UnqualifiedDataModel { rejected }) if rejected.as_ref() == "WeatherObserved"
        ));
    }

    #[test]
    fn a_name_that_is_no_ngsi_ld_name_is_refused() {
        assert!(matches!(
            QualifiedDataModel::from_str("dataModel.Weather/9x"),
            Err(NgsiLdError::InvalidAttributeName { .. })
        ));
    }

    #[test]
    fn the_model_name_and_the_published_iri_name_the_model_s_type() {
        let model = weather_observed();

        assert!(model.names(&TypeName::new("WeatherObserved").unwrap()));
        assert!(model.names(&TypeName::new("https://smartdatamodels.org/dataModel.Weather/WeatherObserved").unwrap()));
    }

    #[test]
    fn another_name_or_the_iri_of_another_repository_names_no_type_of_the_model() {
        let model = weather_observed();

        assert!(!model.names(&TypeName::new("Station").unwrap()));
        assert!(!model.names(&TypeName::new("https://smartdatamodels.org/dataModel.Other/WeatherObserved").unwrap()));
        assert!(!model.names(&TypeName::new("https://smartdatamodels.org/dataModel.Weather/WeatherObservedX").unwrap()));
    }
}
