use crate::{
    error::ScaffoldError,
    name_allocation::{Candidate, NameComparison, Standing, allocate},
    name_repair::{RepairedName, repaired_name},
};
use cassiopeia_ngsi_ld::entity::{error::NgsiLdError, name::NameBuf, type_name::TypeName};
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use indexmap::IndexMap;

/// Why an entity type is written under a type name other than the type as served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeNameOrigin {
    /// It is not: the served type is a type name or an absolute IRI (ETSI GS CIM 009 v1.9.1 clauses
    /// 4.6.2 and 4.5.1).
    Kept,
    /// The served type is neither and was repaired.
    Repaired,
    /// The served type was repaired to the type name another type took first, and numbered.
    Collided(EntityType),
}

/// The NGSI-LD type name one NGSI-v2 entity type is written as, and why it is not the served type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedType {
    /// The type name: the served type when it is a type name or an absolute IRI, else its repair.
    pub name: TypeName,
    /// Why it is not the served type.
    pub origin: TypeNameOrigin,
}

/// The NGSI-LD type name of every entity type known, whether a mapping is written for it or not:
/// a relationship to a type names the entity the type's own mapping writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypeNaming {
    /// The name of each type, keyed by the type as served.
    types: IndexMap<EntityType, NamedType>,
}

impl TypeNaming {
    /// The names of `types`, in their order: a type that repairs to the name of a type before it, or
    /// to a type kept as served, is numbered, as names of attributes are.
    ///
    /// # Errors
    /// Returns [`ScaffoldError::TypeName`] for a type the rules make no type name, which they never
    /// do.
    pub fn new<'t>(types: impl IntoIterator<Item = &'t EntityType>) -> Result<TypeNaming, ScaffoldError> {
        let candidates = types
            .into_iter()
            .map(|served| {
                Ok(match TypeName::new(served.as_str()) {
                    Ok(_) => Candidate {
                        text: served.as_str().to_owned(),
                        standing: Standing::Kept,
                        owner: served,
                    },
                    Err(_) => Candidate {
                        text: match repaired_name(served.as_str()).map_err(no_type_name(served))? {
                            RepairedName::Kept(name) | RepairedName::Repaired(name) => name.to_string(),
                        },
                        standing: Standing::Numbered,
                        owner: served,
                    },
                })
            })
            .collect::<Result<Vec<Candidate<&EntityType>>, ScaffoldError>>()?;
        let asked: Vec<(Standing, &EntityType)> = candidates.iter().map(|candidate| (candidate.standing, candidate.owner)).collect();
        let named = allocate(candidates, NameComparison::Exact)
            .into_iter()
            .zip(asked)
            .map(|(allocated, (standing, served))| {
                let (name, origin) = match (standing, allocated.collided_with) {
                    (Standing::Kept, None | Some(_)) => (TypeName::new(&allocated.text), TypeNameOrigin::Kept),
                    (Standing::Numbered, None) => (NameBuf::new(allocated.text).map(TypeName::Name), TypeNameOrigin::Repaired),
                    (Standing::Numbered, Some(first)) => (
                        NameBuf::new(allocated.text).map(TypeName::Name),
                        // The note names the type that took the name first apart from the observation.
                        TypeNameOrigin::Collided(first.clone()),
                    ),
                };
                let named = NamedType {
                    name: name.map_err(no_type_name(served))?,
                    origin,
                };
                // The naming keys each type by its served form, which the observation keeps too.
                Ok((served.clone(), named))
            })
            .collect::<Result<IndexMap<EntityType, NamedType>, ScaffoldError>>()?;
        Ok(TypeNaming { types: named })
    }

    /// The name of `served`, if it is a known type.
    #[must_use]
    pub fn get(&self, served: &EntityType) -> Option<&NamedType> {
        self.types.get(served)
    }
}

/// What makes the error of the type `served` the rules give no type name.
fn no_type_name(served: &EntityType) -> impl FnOnce(NgsiLdError) -> ScaffoldError + '_ {
    move |source| ScaffoldError::TypeName {
        // The error names the type apart from the observation it was read from.
        entity_type: served.clone(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        test_cases::{illegal_entity_type, iri_entity_type, types_of_one_repair},
        type_naming::{TypeNameOrigin, TypeNaming},
    };
    use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn types(served: &[&str]) -> Vec<EntityType> {
        served.iter().map(|served| EntityType::from((*served).to_owned())).collect()
    }

    #[test]
    fn a_type_name_or_an_iri_is_kept_and_any_other_type_repaired() {
        let served = types(&["AirQualityObserved", "urn:phenomenon:temperature", "Room-1"]);
        let naming = TypeNaming::new(&served).unwrap();

        let named = served.iter().map(|served| naming.get(served).unwrap()).collect::<Vec<_>>();
        assert_eq!(
            named.iter().map(|named| named.name.as_str()).collect::<Vec<_>>(),
            ["AirQualityObserved", "urn:phenomenon:temperature", "Room_1"]
        );
        assert_eq!(
            named.iter().map(|named| named.origin.clone()).collect::<Vec<_>>(),
            [TypeNameOrigin::Kept, TypeNameOrigin::Kept, TypeNameOrigin::Repaired]
        );
    }

    #[test]
    fn a_type_that_repairs_to_a_kept_type_is_numbered() {
        let served = types(&["Room-1", "Room_1"]);
        let naming = TypeNaming::new(&served).unwrap();

        let repaired = naming.get(&served[0]).unwrap();
        assert_eq!(repaired.name.as_str(), "Room_1_2");
        assert_eq!(repaired.origin, TypeNameOrigin::Collided(served[1].clone()));
        assert_eq!(naming.get(&served[1]).unwrap().name.as_str(), "Room_1");
    }

    #[test]
    fn an_entity_type_that_is_an_iri_is_kept() {
        let scaffolded = iri_entity_type().scaffolded();

        assert_eq!(scaffolded.member("type"), Some(&json!("urn:phenomenon:temperature")));
        assert_eq!(scaffolded.label, "urn_phenomenon_temperature");
        assert!(
            scaffolded
                .member("id")
                .and_then(|id| id.as_str())
                .is_some_and(|id| id.contains("{% else %}urn:ngsi-ld:urn:phenomenon:temperature:{{ entity.id }}")),
            "{:?}",
            scaffolded.member("id")
        );
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn an_illegal_entity_type_is_repaired() {
        let scaffolded = illegal_entity_type().scaffolded();

        assert_eq!(scaffolded.member("type"), Some(&json!("Room_1")));
        assert_eq!(scaffolded.label, "Room_1");
        assert!(
            scaffolded
                .member("id")
                .and_then(|id| id.as_str())
                .is_some_and(|id| id.contains("{% else %}urn:ngsi-ld:Room_1:{{ entity.id }}")),
            "{:?}",
            scaffolded.member("id")
        );
        assert_eq!(
            scaffolded.notes(),
            ["`Room-1`: the type is no NGSI-LD type name; its entities are written as `Room_1`"]
        );
    }

    #[test]
    fn an_entity_type_that_repairs_to_a_kept_type_is_numbered_with_a_note() {
        let scaffolded = types_of_one_repair().scaffolded();

        assert_eq!(scaffolded.member("type"), Some(&json!("Room_1_2")));
        assert_eq!(scaffolded.label, "Room_1_2");
        assert_eq!(
            scaffolded.notes(),
            ["`Room-1`: the type repairs to the type name of `Room_1`; its entities are written as `Room_1_2`"]
        );
    }
}
