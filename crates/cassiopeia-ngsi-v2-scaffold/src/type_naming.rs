use crate::{
    error::ScaffoldError,
    name_allocation::{Candidate, allocate},
    name_repair::{RepairedName, repaired_name},
};
use cassiopeia_ngsi_ld::entity::{name::NameBuf, type_name::TypeName};
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use indexmap::IndexMap;

/// The NGSI-LD type name one NGSI-v2 entity type is written as, and why it is not the served type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedType {
    /// The type name: the served type when it is a type name or an absolute IRI (ETSI GS CIM 009
    /// v1.9.1 clauses 4.6.2 and 4.5.1), else its repair.
    pub name: TypeName,
    /// Whether the served type is neither and was repaired.
    pub repaired: bool,
    /// The served type that took the name first, when this one had to be numbered.
    pub collided_with: Option<EntityType>,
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
    /// Returns [`ScaffoldError::Name`] for a type the rules make no type name, which they never do.
    pub fn new<'t>(types: impl IntoIterator<Item = &'t EntityType>) -> Result<TypeNaming, ScaffoldError> {
        let types: Vec<&EntityType> = types.into_iter().collect();
        let mut candidates = Vec::with_capacity(types.len());
        let mut repaired = Vec::with_capacity(types.len());
        for served in &types {
            let served = served.as_str();
            let (text, kept) = match TypeName::new(served) {
                Ok(_) => (served.to_owned(), true),
                Err(_) => match repaired_name(served)? {
                    RepairedName::Kept(name) | RepairedName::Repaired(name) => (name.to_string(), false),
                },
            };
            repaired.push(!kept);
            candidates.push(Candidate { served, text, kept });
        }
        let named = allocate(candidates)
            .into_iter()
            .zip(&types)
            .zip(repaired)
            .map(|((allocated, served), repaired)| {
                let name = if repaired || allocated.collided_with.is_some() {
                    NameBuf::new(allocated.text).map(TypeName::Name)
                } else {
                    TypeName::new(&allocated.text)
                }
                .map_err(|source| ScaffoldError::Name {
                    served: served.as_str().into(),
                    source,
                })?;
                let named = NamedType {
                    name,
                    repaired,
                    collided_with: allocated.collided_with.map(|first| EntityType::from(first.to_owned())),
                };
                // The naming keys each type by its served form, which the observation keeps too.
                Ok(((*served).clone(), named))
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

#[cfg(test)]
mod tests {
    use crate::{
        test_cases::{illegal_entity_type, iri_entity_type},
        type_naming::TypeNaming,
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
        assert_eq!(named.iter().map(|named| named.repaired).collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn a_type_that_repairs_to_a_kept_type_is_numbered() {
        let served = types(&["Room-1", "Room_1"]);
        let naming = TypeNaming::new(&served).unwrap();

        let repaired = naming.get(&served[0]).unwrap();
        assert_eq!(repaired.name.as_str(), "Room_1_2");
        assert_eq!(repaired.collided_with, Some(served[1].clone()));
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
        assert_eq!(scaffolded.notes(), ["`Room-1` is no NGSI-LD type name; its entities are written as `Room_1`"]);
    }
}
