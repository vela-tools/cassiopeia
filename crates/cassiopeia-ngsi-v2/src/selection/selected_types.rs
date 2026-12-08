use crate::{
    first_repeat::first_repeat,
    selection::entity_type_name::{EntityTypeName, EntityTypeNameError},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The entity types a read selects: at least one [`EntityTypeName`], none repeated, kept in the
/// order they were named.
///
/// It is read from the texts that name the types, so a refusal of one of them names the member
/// `types` as well as the type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>")]
pub struct SelectedTypes(Vec<EntityTypeName>);

/// Why a list of entity types cannot be selected.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SelectedTypesError {
    /// The list holds no type.
    #[error("`types` names no entity type, but a read that selects types selects at least one")]
    Empty,

    /// The list holds a text that is no entity type a read can select.
    #[error("`types` names a type a read cannot select: {reason}")]
    Unselectable {
        /// Why the text is no such type.
        reason: EntityTypeNameError,
    },

    /// The list holds one type twice.
    #[error("`types` names the entity type '{name}' twice")]
    Repeated {
        /// The type named twice.
        name: EntityTypeName,
    },
}

impl SelectedTypes {
    /// The types, in the order they were named.
    #[must_use]
    pub fn as_slice(&self) -> &[EntityTypeName] {
        &self.0
    }

    /// The types as the value of a request's `type`: in the order they were named, joined by commas.
    #[must_use]
    pub fn parameter_value(&self) -> String {
        self.0.iter().map(EntityTypeName::as_str).collect::<Vec<_>>().join(",")
    }
}

// Not derivable: one type is a list of one, which no list check can refuse.
impl From<EntityTypeName> for SelectedTypes {
    fn from(name: EntityTypeName) -> SelectedTypes {
        SelectedTypes(vec![name])
    }
}

impl TryFrom<Vec<String>> for SelectedTypes {
    type Error = SelectedTypesError;

    fn try_from(texts: Vec<String>) -> Result<SelectedTypes, SelectedTypesError> {
        if texts.is_empty() {
            return Err(SelectedTypesError::Empty);
        }
        let mut names = texts
            .into_iter()
            .map(EntityTypeName::try_from)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|reason| SelectedTypesError::Unselectable { reason })?;
        if let Some(repeated) = first_repeat(&names) {
            return Err(SelectedTypesError::Repeated {
                name: names.swap_remove(repeated),
            });
        }
        Ok(SelectedTypes(names))
    }
}

#[cfg(test)]
mod tests {
    use crate::selection::{
        entity_type_name::{EntityTypeName, EntityTypeNameError},
        selected_types::{SelectedTypes, SelectedTypesError},
    };
    use pretty_assertions::assert_eq;

    fn types(texts: &[&str]) -> Result<SelectedTypes, SelectedTypesError> {
        SelectedTypes::try_from(texts.iter().map(|text| (*text).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn one_type_is_a_selection_of_it_alone() {
        let one = SelectedTypes::from(EntityTypeName::try_from("Device".to_owned()).unwrap());

        assert_eq!(one, types(&["Device"]).unwrap());
    }

    #[test]
    fn selected_types_hold_at_least_one_without_repeats() {
        assert_eq!(types(&[]), Err(SelectedTypesError::Empty));
        assert!(matches!(types(&["A", "B", "A"]), Err(SelectedTypesError::Repeated { name }) if name.as_str() == "A"));
        assert_eq!(types(&["A"]).unwrap().as_slice().len(), 1);
    }

    #[test]
    fn selected_types_are_sent_joined_by_commas_in_the_order_named() {
        assert_eq!(types(&["Device", "AirQualityObserved"]).unwrap().parameter_value(), "Device,AirQualityObserved");
        assert_eq!(types(&["Device"]).unwrap().parameter_value(), "Device");
    }

    #[test]
    fn a_text_that_is_no_selectable_type_is_refused_naming_the_member_and_the_type() {
        let error = types(&["Device", "A,B"]).unwrap_err();

        assert_eq!(
            error,
            SelectedTypesError::Unselectable {
                reason: EntityTypeNameError::Comma { name: "A,B".into() }
            }
        );
        assert!(
            error
                .to_string()
                .starts_with("`types` names a type a read cannot select: the entity type 'A,B' holds a comma"),
            "{error}"
        );
    }

    #[test]
    fn a_repeated_type_is_named_in_the_error() {
        assert_eq!(types(&["A", "A"]).unwrap_err().to_string(), "`types` names the entity type 'A' twice");
    }

    #[test]
    fn selected_types_serialize_as_an_array_and_are_checked_when_read() {
        let named = types(&["Device", "Alert"]).unwrap();

        assert_eq!(serde_json::to_string(&named).unwrap(), r#"["Device","Alert"]"#);
        assert_eq!(serde_json::from_str::<SelectedTypes>(r#"["Device","Alert"]"#).unwrap(), named);
        assert!(serde_json::from_str::<SelectedTypes>("[]").is_err());
        assert!(serde_json::from_str::<SelectedTypes>(r#"["A,B"]"#).is_err());
    }
}
