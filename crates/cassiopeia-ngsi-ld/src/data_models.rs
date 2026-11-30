use crate::{
    entity::{entity_types::EntityTypes, type_name::TypeName},
    qualified_data_model::QualifiedDataModel,
};
use serde::{Deserialize, Serialize};
use std::{slice::Iter, sync::Arc};
use vec1::Vec1;

/// The Smart Data Models an entity follows, in the order its entity template declares them, each
/// selecting a schema the entity is checked against and, in the `default` context mode, a
/// `@context` it is written with. A custom type follows none.
///
/// Every entity of one template shares one list, so a clone is a reference count bump.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DataModels(Arc<[QualifiedDataModel]>);

impl DataModels {
    /// The models, in declaration order.
    pub fn iter(&self) -> Iter<'_, QualifiedDataModel> {
        self.0.iter()
    }

    /// Whether the entity follows no model, as an entity of a custom type does.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The types the models describe, which are their names, in declaration order and each once, or
    /// `None` for no model.
    ///
    /// Two repositories may publish models of one name, such as `dataModel.Building/Building` and
    /// `dataModel.S4BLDG/Building`, and an entity following both is still of the one type.
    #[must_use]
    pub fn entity_types(&self) -> Option<EntityTypes> {
        let names = self
            .0
            .iter()
            .enumerate()
            .filter(|(index, model)| self.0[..*index].iter().all(|earlier| earlier.name() != model.name()))
            // The types are owned by the entity they are given to, apart from the models naming them.
            .map(|(_, model)| TypeName::Name(model.name().clone()))
            .collect();
        Vec1::try_from_vec(names).ok().map(EntityTypes::from)
    }
}

// Manual because the list moves into the shared slice through its `Vec`, a chain no derive builds.
impl From<Vec1<QualifiedDataModel>> for DataModels {
    fn from(models: Vec1<QualifiedDataModel>) -> DataModels {
        DataModels(Arc::from(models.into_vec()))
    }
}

// Manual because iterating a borrowed list of models is the slice's own iteration, which no derive
// forwards.
impl<'a> IntoIterator for &'a DataModels {
    type IntoIter = Iter<'a, QualifiedDataModel>;
    type Item = &'a QualifiedDataModel;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use crate::{data_models::DataModels, qualified_data_model::QualifiedDataModel};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{str::FromStr, sync::Arc};
    use vec1::Vec1;

    fn models(identifiers: &[&str]) -> DataModels {
        DataModels::from(Vec1::try_from_vec(identifiers.iter().map(|identifier| QualifiedDataModel::from_str(identifier).unwrap()).collect()).unwrap())
    }

    #[test]
    fn the_types_are_the_model_names_in_declaration_order() {
        let types = models(&["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"]).entity_types();

        assert_eq!(serde_json::to_value(types.unwrap()).unwrap(), json!(["Building", "PointOfInterest"]));
    }

    #[test]
    fn two_models_of_one_name_describe_one_type() {
        let types = models(&["dataModel.Building/Building", "dataModel.S4BLDG/Building"]).entity_types();

        assert_eq!(serde_json::to_value(types.unwrap()).unwrap(), json!("Building"));
    }

    #[test]
    fn no_model_describes_no_type() {
        let none = DataModels::default();

        assert!(none.is_empty());
        assert_eq!(none.entity_types(), None);
    }

    #[test]
    fn a_clone_shares_the_models() {
        let original = models(&["dataModel.Weather/WeatherObserved"]);
        let clone = original.clone();

        assert!(Arc::ptr_eq(&original.0, &clone.0));
        assert_eq!(clone.iter().map(ToString::to_string).collect::<Vec<_>>(), ["dataModel.Weather/WeatherObserved"]);
    }
}
