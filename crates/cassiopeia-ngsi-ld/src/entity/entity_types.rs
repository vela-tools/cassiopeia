use crate::entity::{name::NameBuf, one_or_more, type_name::TypeName};
use derive_more::From;
use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter, Result as FmtResult};
use vec1::Vec1;

/// The type or types of an entity, as its `type` member names them (ETSI GS CIM 009 v1.9.1 clauses
/// 4.5.1 and 4.16), or of the entities a Relationship's objects name, as its `objectType` does
/// (Tables 5.2.6-1 and 5.2.37-1), in declaration order: one type is written as a string, several as
/// an array.
#[derive(Debug, Clone, PartialEq, Eq, Hash, From, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntityTypes(#[serde(with = "one_or_more")] Vec1<TypeName>);

impl EntityTypes {
    /// The types, in declaration order.
    #[must_use]
    pub const fn types(&self) -> &Vec1<TypeName> {
        &self.0
    }

    /// The first type declared, which names the entities of these types wherever one name is needed,
    /// such as in a diagnostic.
    #[must_use]
    pub fn first(&self) -> &TypeName {
        self.0.first()
    }

    /// Adds each type of `other` not held yet, after the types held, in `other`'s order: the types of
    /// one entity that several declarations give (ETSI GS CIM 009 v1.9.1 clause 4.16).
    pub fn join(&mut self, other: &EntityTypes) {
        for type_name in &other.0 {
            if !self.0.contains(type_name) {
                // The list owns each type it gains, which `other` keeps for its own entities.
                self.0.push(type_name.clone());
            }
        }
    }
}

// Manual because one name is one type, which no derive builds into a non-empty list.
impl From<NameBuf> for EntityTypes {
    fn from(name: NameBuf) -> EntityTypes {
        EntityTypes(Vec1::new(TypeName::Name(name)))
    }
}

// Manual because the types are joined, which no derive writes for a list.
impl Display for EntityTypes {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        let mut types = self.0.iter();
        write!(formatter, "{}", types.next().map_or("", TypeName::as_str))?;
        types.try_for_each(|type_name| write!(formatter, ", {type_name}"))
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{entity_types::EntityTypes, name::NameBuf, type_name::TypeName};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use vec1::{Vec1, vec1};

    fn types(texts: &[&str]) -> EntityTypes {
        EntityTypes::from(Vec1::try_from_vec(texts.iter().map(|text| TypeName::new(text).unwrap()).collect()).unwrap())
    }

    #[test]
    fn one_type_is_written_as_a_string_and_several_as_an_array_in_order() {
        assert_eq!(serde_json::to_value(types(&["Building"])).unwrap(), json!("Building"));
        assert_eq!(
            serde_json::to_value(types(&["Building", "https://example.org/PointOfInterest"])).unwrap(),
            json!(["Building", "https://example.org/PointOfInterest"])
        );
    }

    #[test]
    fn a_name_is_one_type() {
        assert_eq!(EntityTypes::from(NameBuf::new("Sensor").unwrap()), types(&["Sensor"]));
        assert_eq!(EntityTypes::from(vec1![TypeName::new("Sensor").unwrap()]).first().as_str(), "Sensor");
    }

    #[test]
    fn the_types_display_joined_in_order() {
        assert_eq!(types(&["Building", "Venue"]).to_string(), "Building, Venue");
        assert_eq!(types(&["Building"]).to_string(), "Building");
    }

    #[test]
    fn joining_adds_the_types_not_held_yet_in_order() {
        let mut joined = types(&["Building", "Shop"]);
        joined.join(&types(&["Shop", "PointOfInterest"]));

        assert_eq!(joined, types(&["Building", "Shop", "PointOfInterest"]));
    }

    #[test]
    fn a_string_or_an_array_reads_back() {
        assert_eq!(serde_json::from_value::<EntityTypes>(json!(["A", "B"])).unwrap(), types(&["A", "B"]));
        assert_eq!(serde_json::from_value::<EntityTypes>(json!("A")).unwrap(), types(&["A"]));
        assert!(serde_json::from_value::<EntityTypes>(json!([])).is_err());
    }
}
