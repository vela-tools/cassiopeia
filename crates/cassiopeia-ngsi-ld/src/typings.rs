use crate::{data_models::DataModels, entity::entity_types::EntityTypes, typing::Typing};
use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};
use std::sync::Arc;

/// What each entity template that gave an entity's id declares of the entity, in the order the
/// templates gave it, each typing once.
///
/// Entities of one id are one entity, so an entity several templates give is of every type they
/// declare (ETSI GS CIM 009 v1.9.1 clause 4.16) and follows every model they name: it is checked
/// against the schemas of each typing and written with the `@context` of each. One typing in the
/// common case, which the inline capacity keeps off the heap, and the entities of one template share
/// it. It is written as the array of its typings, and read back with each typing once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Vec<Arc<Typing>>")]
pub struct Typings(SmallVec<[Arc<Typing>; 1]>);

impl Typings {
    /// The typing of the entities of one entity template.
    #[must_use]
    pub fn of(typing: Arc<Typing>) -> Typings {
        Typings(smallvec![typing])
    }

    /// The typing of an entity of `types` that no entity template declares, which follows no model.
    #[must_use]
    pub fn undeclared(types: &EntityTypes) -> Typings {
        // The typing owns the types it records, apart from the entity that writes them.
        Typings::of(Arc::new(Typing::new(types.clone(), DataModels::default())))
    }

    /// Adds each typing of `other` not held yet, after the ones held, in `other`'s order.
    pub fn join(&mut self, other: Typings) {
        for typing in other.0 {
            if !self.0.contains(&typing) {
                self.0.push(typing);
            }
        }
    }

    /// The typings, in the order the templates gave them.
    pub fn iter(&self) -> impl Iterator<Item = &Typing> {
        self.0.iter().map(AsRef::as_ref)
    }

    /// Whether templates of more than one typing gave the entity, which is then of the types and
    /// models of each.
    #[must_use]
    pub fn are_joined(&self) -> bool {
        self.0.len() > 1
    }

    /// Whether no typing is recorded, as for an entity read back from its JSON.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

// Manual for the reason `FromIterator` is.
impl From<Vec<Arc<Typing>>> for Typings {
    fn from(typings: Vec<Arc<Typing>>) -> Typings {
        typings.into_iter().collect()
    }
}

// Manual because a typing given twice is held once, which no derive collects into.
impl FromIterator<Arc<Typing>> for Typings {
    fn from_iter<I: IntoIterator<Item = Arc<Typing>>>(typings: I) -> Typings {
        let mut joined = Typings::default();
        joined.join(Typings(typings.into_iter().collect()));
        joined
    }
}

#[cfg(test)]
mod tests {
    use crate::{data_models::DataModels, entity::name::NameBuf, qualified_data_model::QualifiedDataModel, typing::Typing, typings::Typings};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{str::FromStr, sync::Arc};
    use vec1::vec1;

    fn typing(entity_type: &str) -> Arc<Typing> {
        Arc::new(Typing::new(NameBuf::new(entity_type).unwrap().into(), DataModels::default()))
    }

    fn types_of(typings: &Typings) -> Vec<String> {
        typings.iter().map(|typing| typing.types().to_string()).collect()
    }

    #[test]
    fn the_typings_of_several_templates_are_held_in_order_each_once() {
        let typings: Typings = [typing("T"), typing("U"), typing("T")].into_iter().collect();

        assert_eq!(types_of(&typings), ["T", "U"]);
        assert!(typings.are_joined());
    }

    #[test]
    fn joining_adds_only_the_typings_not_held_yet() {
        let mut typings = Typings::of(typing("T"));
        typings.join([typing("U"), typing("T")].into_iter().collect());

        assert_eq!(types_of(&typings), ["T", "U"]);
    }

    #[test]
    fn templates_of_one_typing_are_no_join() {
        let typings: Typings = [typing("T"), typing("T")].into_iter().collect();

        assert_eq!(types_of(&typings), ["T"]);
        assert!(!typings.are_joined());
    }

    #[test]
    fn typings_read_back_as_written_with_each_typing_once() {
        let building = Arc::new(Typing::new(
            NameBuf::new("Building").unwrap().into(),
            DataModels::from(vec1![QualifiedDataModel::from_str("dataModel.Building/Building").unwrap()]),
        ));
        let typings: Typings = [building, typing("Venue")].into_iter().collect();

        let written = serde_json::to_value(&typings).unwrap();
        assert_eq!(
            written,
            json!([
                { "types": "Building", "models": ["dataModel.Building/Building"] },
                { "types": "Venue", "models": [] },
            ])
        );
        assert_eq!(serde_json::from_value::<Typings>(written).unwrap(), typings);
        let repeated = json!([{ "types": "Venue", "models": [] }, { "types": "Venue", "models": [] }]);
        assert_eq!(serde_json::from_value::<Typings>(repeated).unwrap(), Typings::of(typing("Venue")));
    }

    #[test]
    fn an_undeclared_entity_is_of_its_own_types_and_follows_no_model() {
        let typings = Typings::undeclared(&NameBuf::new("Sensor").unwrap().into());

        assert_eq!(typings, Typings::of(typing("Sensor")));
        assert!(typings.iter().all(|typing| typing.models().is_empty()));
        assert!(Typings::default().is_empty());
    }
}
