use crate::reader::Reader;
use cassiopeia_mapping::{
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::{data_models::DataModels, entity::error::NgsiLdError, qualified_data_model::QualifiedDataModel};
use serde_json::Value as JsonValue;
use std::str::FromStr;
use vec1::Vec1;

/// The start of the name of every repository Smart Data Models publishes a model from, such as
/// `dataModel.Weather`.
const REPOSITORY_PREFIX: &str = "dataModel.";

/// Reads the `dataModel` at `path`: one qualified Smart Data Model identifier, or an array of them,
/// in the order the entity template follows them. An attribute declaration in its place is refused,
/// since no attribute takes the name of a directive.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for an
/// object, a value that is no text, an identifier without a repository, one whose repository is not
/// named `dataModel.<Subject>`, a malformed one, a model named twice, and an empty array.
pub(crate) fn read_data_models(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<DataModels> {
    let models = match value {
        JsonValue::Array(items) => {
            let mut models: Vec<QualifiedDataModel> = Vec::with_capacity(items.len());
            for (index, item) in items.into_iter().enumerate() {
                let item_path = path.element(index);
                let model = read_data_model(reader, &item_path, item)?;
                if models.contains(&model) {
                    return Err(reader.refuse(&item_path, RefusalReason::RepeatedDataModel { model }));
                }
                models.push(model);
            }
            models
        }
        JsonValue::Object(_) => return Err(reader.refuse(path, RefusalReason::EntityDirectiveName)),
        single @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_)) => {
            vec![read_data_model(reader, path, single)?]
        }
    };
    Vec1::try_from_vec(models)
        .map(DataModels::from)
        .map_err(|_| reader.refuse(path, RefusalReason::EmptyDataModels))
}

/// The one qualified data model at `path`, published from a repository named the way Smart Data
/// Models names every repository, `dataModel.<Subject>`, so a near miss such as
/// `datamodel.Weather` is refused rather than loaded as a model no catalog holds.
fn read_data_model(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<QualifiedDataModel> {
    let text = reader.text(path, value)?;
    let model = QualifiedDataModel::from_str(&text).map_err(|source| {
        let reason = if let NgsiLdError::UnqualifiedDataModel { .. } = source {
            RefusalReason::UnqualifiedDataModel
        } else {
            RefusalReason::InvalidDataModel(source)
        };
        reader.refuse(path, reason)
    })?;
    if model.repository().as_str().starts_with(REPOSITORY_PREFIX) {
        Ok(model)
    } else {
        Err(reader.refuse(
            path,
            RefusalReason::UnpublishedRepository {
                // The refusal owns the repository, which the model it is read from is dropped with.
                repository: model.repository().clone(),
            },
        ))
    }
}
