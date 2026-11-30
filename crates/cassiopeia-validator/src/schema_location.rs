use cassiopeia_ngsi_ld::{
    entity::{NgsiLdEntity, entity_types::EntityTypes},
    qualified_data_model::QualifiedDataModel,
    typing::Typing,
};
use derive_more::Display;
use serde_with::SerializeDisplay;
use smallvec::{SmallVec, smallvec};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Where one schema an entity is checked against is found, and how a failure to load it is treated.
///
/// It displays as what a reader knows the schema by: the model's identifier for the schema of a
/// Smart Data Model, and the file's path otherwise.
#[derive(Clone, Debug, Display, Eq, Hash, PartialEq, SerializeDisplay)]
pub enum SchemaLocation {
    /// A schema the run explicitly requested for the entity's type; a failure to load it is fatal.
    #[display("{}", _0.display())]
    Custom(PathBuf),
    /// The schema of a Smart Data Model the entity follows, at `<folder>/<repository>/<name>.json`,
    /// the layout `sdm download` writes; its absence is a tolerated opt-out.
    #[display("{model}")]
    Model {
        /// The model the schema describes.
        model: QualifiedDataModel,
        /// The schema file.
        path: PathBuf,
    },
    /// The schema at the folder root named after the entity's first type, for an entity that follows
    /// no model; its absence is a tolerated opt-out.
    #[display("{}", _0.display())]
    Folder(PathBuf),
}

impl SchemaLocation {
    /// The schema file.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            SchemaLocation::Custom(path) | SchemaLocation::Model { path, .. } | SchemaLocation::Folder(path) => path,
        }
    }

    /// The schema as a sentence names it.
    #[must_use]
    pub fn phrase(&self) -> SchemaPhrase<'_> {
        match self {
            SchemaLocation::Model { model, .. } => SchemaPhrase::Of(model),
            SchemaLocation::Custom(path) | SchemaLocation::Folder(path) => SchemaPhrase::At(path),
        }
    }
}

/// A schema as a sentence names it: by the model it describes, or by the file it is read from.
#[derive(Clone, Copy, Debug, Display)]
pub enum SchemaPhrase<'a> {
    /// The schema of a Smart Data Model.
    #[display("the schema of '{_0}'")]
    Of(&'a QualifiedDataModel),
    /// A schema known only by its file.
    #[display("the schema at '{}'", _0.display())]
    At(&'a Path),
}

/// The schemas `entity` is checked against: those of each typing its entity templates declare, in
/// order, a schema two of them name checked once.
pub(crate) fn locations(entity: &NgsiLdEntity, folder: &Path, custom: &HashMap<EntityTypes, PathBuf>) -> SmallVec<[SchemaLocation; 1]> {
    let mut found = SmallVec::new();
    for location in entity.typings.iter().flat_map(|typing| typing_locations(typing, folder, custom)) {
        if !found.contains(&location) {
            found.push(location);
        }
    }
    found
}

/// The schemas the entities of a template declaring `typing` are checked against, in order of
/// precedence: the custom schema `custom` holds for its types, which overrides every other; else one
/// per data model it follows, in declaration order, below `folder`; else the one at the root of
/// `folder` named after its first type.
fn typing_locations(typing: &Typing, folder: &Path, custom: &HashMap<EntityTypes, PathBuf>) -> SmallVec<[SchemaLocation; 1]> {
    if let Some(path) = custom.get(typing.types()) {
        // The location owns its path, held apart from the run's configuration.
        return smallvec![SchemaLocation::Custom(path.clone())];
    }
    if typing.models().is_empty() {
        return smallvec![SchemaLocation::Folder(folder.join(format!("{}.json", typing.types().first())))];
    }
    typing
        .models()
        .iter()
        .map(|model| SchemaLocation::Model {
            path: folder.join(model.repository().as_str()).join(format!("{}.json", model.name())),
            // The location owns the model it names, held apart from the entity.
            model: model.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::schema_location::{SchemaLocation, locations};
    use cassiopeia_ngsi_ld::{
        data_models::DataModels,
        entity::{NgsiLdEntity, entity_types::EntityTypes, name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        qualified_data_model::QualifiedDataModel,
        typing::Typing,
        typings::Typings,
    };
    use pretty_assertions::assert_eq;
    use std::{
        collections::HashMap,
        path::{Path, PathBuf},
        str::FromStr,
        sync::Arc,
    };
    use vec1::Vec1;

    /// The typing of a template of `entity_type` following `models`.
    fn typing(entity_type: &str, models: &[&str]) -> Arc<Typing> {
        let models = Vec1::try_from_vec(models.iter().map(|model| QualifiedDataModel::from_str(model).unwrap()).collect())
            .map(DataModels::from)
            .unwrap_or_default();
        Arc::new(Typing::new(NameBuf::new(entity_type).unwrap().into(), models))
    }

    /// One entity that templates declaring `typings` gave.
    fn given_by(typings: &[Arc<Typing>]) -> NgsiLdEntity {
        let mut entity = NgsiLdEntity::new("urn:ngsi-ld:Building:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Building").unwrap().into());
        entity.typings = typings.iter().map(Arc::clone).collect::<Typings>();
        entity
    }

    fn building(models: &[&str]) -> NgsiLdEntity {
        given_by(&[typing("Building", models)])
    }

    fn paths(locations: &[SchemaLocation]) -> Vec<&Path> {
        locations.iter().map(SchemaLocation::path).collect()
    }

    #[test]
    fn an_entity_following_models_is_checked_against_each_model_s_schema_in_order() {
        let found = locations(
            &building(&["dataModel.Building/Building", "dataModel.S4BLDG/Building"]),
            Path::new("/schemas"),
            &HashMap::new(),
        );

        assert_eq!(
            paths(&found),
            [
                Path::new("/schemas/dataModel.Building/Building.json"),
                Path::new("/schemas/dataModel.S4BLDG/Building.json")
            ]
        );
        assert_eq!(found[0].to_string(), "dataModel.Building/Building");
    }

    #[test]
    fn an_entity_following_no_model_is_checked_against_the_schema_named_after_its_type() {
        let found = locations(&building(&[]), Path::new("/schemas"), &HashMap::new());

        assert_eq!(found.as_slice(), [SchemaLocation::Folder(PathBuf::from("/schemas/Building.json"))]);
        assert_eq!(found[0].to_string(), "/schemas/Building.json");
    }

    #[test]
    fn a_custom_schema_for_the_type_overrides_the_models() {
        let custom = HashMap::from([(EntityTypes::from(NameBuf::new("Building").unwrap()), PathBuf::from("/own/building.json"))]);

        let found = locations(&building(&["dataModel.Building/Building"]), Path::new("/schemas"), &custom);

        assert_eq!(found.as_slice(), [SchemaLocation::Custom(PathBuf::from("/own/building.json"))]);
    }

    #[test]
    fn an_entity_several_templates_gave_is_checked_against_the_schemas_of_each_in_order_each_once() {
        let custom = HashMap::from([(EntityTypes::from(NameBuf::new("Shop").unwrap()), PathBuf::from("/own/shop.json"))]);
        let entity = given_by(&[
            typing("Building", &["dataModel.Building/Building"]),
            typing("Shop", &["dataModel.Shop/Shop"]),
            typing("Venue", &[]),
            typing("Building", &["dataModel.Building/Building", "dataModel.S4BLDG/Building"]),
        ]);

        let found = locations(&entity, Path::new("/schemas"), &custom);

        assert_eq!(
            paths(&found),
            [
                Path::new("/schemas/dataModel.Building/Building.json"),
                Path::new("/own/shop.json"),
                Path::new("/schemas/Venue.json"),
                Path::new("/schemas/dataModel.S4BLDG/Building.json"),
            ]
        );
    }

    #[test]
    fn an_entity_of_no_typing_is_checked_against_no_schema() {
        let mut entity = building(&[]);
        entity.typings = Typings::default();

        assert!(locations(&entity, Path::new("/schemas"), &HashMap::new()).is_empty());
    }

    #[test]
    fn a_schema_is_named_by_its_model_or_by_its_file() {
        let model = SchemaLocation::Model {
            model: QualifiedDataModel::from_str("dataModel.Building/Building").unwrap(),
            path: PathBuf::from("/schemas/dataModel.Building/Building.json"),
        };

        assert_eq!(model.phrase().to_string(), "the schema of 'dataModel.Building/Building'");
        assert_eq!(
            SchemaLocation::Custom(PathBuf::from("/own/b.json")).phrase().to_string(),
            "the schema at '/own/b.json'"
        );
        assert_eq!(serde_json::to_value(&model).unwrap(), "dataModel.Building/Building");
    }
}
