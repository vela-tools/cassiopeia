use crate::{data_models::DataModels, entity::entity_types::EntityTypes};
use serde::{Deserialize, Serialize};

/// What one entity template declares of the entities it writes: the types its `type` names (ETSI GS
/// CIM 009 v1.9.1 clauses 4.5.1 and 4.16) and the Smart Data Models it follows, which select the
/// schemas its entities are checked against and the `@context` they are written with.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Typing {
    /// The types, as declared.
    types: EntityTypes,
    /// The models, in declaration order; a custom type follows none.
    models: DataModels,
}

impl Typing {
    /// The typing of a template declaring `types` and following `models`.
    #[must_use]
    pub const fn new(types: EntityTypes, models: DataModels) -> Typing {
        Typing { types, models }
    }

    /// The types, as declared.
    #[must_use]
    pub const fn types(&self) -> &EntityTypes {
        &self.types
    }

    /// The models, in declaration order.
    #[must_use]
    pub const fn models(&self) -> &DataModels {
        &self.models
    }
}

#[cfg(test)]
mod tests {
    use crate::{data_models::DataModels, entity::name::NameBuf, qualified_data_model::QualifiedDataModel, typing::Typing};
    use pretty_assertions::{assert_eq, assert_ne};
    use std::str::FromStr;
    use vec1::vec1;

    fn building(model: &str) -> Typing {
        Typing::new(
            NameBuf::new("Building").unwrap().into(),
            DataModels::from(vec1![QualifiedDataModel::from_str(model).unwrap()]),
        )
    }

    #[test]
    fn a_typing_holds_the_types_and_the_models_it_declares() {
        let typing = building("dataModel.Building/Building");

        assert_eq!(typing.types().to_string(), "Building");
        assert_eq!(
            typing.models().iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["dataModel.Building/Building"]
        );
    }

    #[test]
    fn two_typings_of_one_type_following_different_models_differ() {
        assert_ne!(building("dataModel.Building/Building"), building("dataModel.S4BLDG/Building"));
        assert_eq!(building("dataModel.Building/Building"), building("dataModel.Building/Building"));
    }
}
