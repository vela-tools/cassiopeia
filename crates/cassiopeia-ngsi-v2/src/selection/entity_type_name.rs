use derive_more::Display;
use serde::Serialize;
use thiserror::Error;

/// The most characters an entity type holds.
const MAX_LENGTH: usize = 256;

/// An entity type a selection names: 1 to 256 characters a broker admits in an identifier, none of
/// them a comma.
///
/// A broker admits in an identifier plain ASCII without control characters, whitespace, `& ? / #`,
/// and `< > " ' = ; ( )`, which it refuses in every request (Orion's API specification, Orion 4.7.0,
/// "Identifiers syntax restrictions" and "General syntax restrictions"), so a type that holds any
/// other character names no type the broker could store. A read asks for its types as one
/// comma-separated list, so a type that holds a comma would be asked for as two.
///
/// This is not [`EntityType`](crate::entity::entity_type::EntityType), which is any text a broker
/// served.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize)]
pub struct EntityTypeName(Box<str>);

/// Why a text is no entity type a selection can name.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum EntityTypeNameError {
    /// The text is empty or longer than 256 characters.
    #[error("the entity type '{name}' has {length} characters, but a type a read selects has 1 to 256")]
    Length {
        /// The text.
        name: Box<str>,
        /// How many characters it has.
        length: usize,
    },

    /// The text holds a comma.
    #[error("the entity type '{name}' holds a comma, but a read asks for its types as one comma-separated list, so it would ask for two")]
    Comma {
        /// The text.
        name: Box<str>,
    },

    /// The text holds a character a broker refuses in an identifier.
    #[error(
        "the entity type '{name}' holds {character:?}, but a broker admits in a type only plain ASCII without control characters, whitespace and `& ? / # < > \" ' = ; ( )`"
    )]
    Character {
        /// The text.
        name: Box<str>,
        /// The first character a broker refuses in it.
        character: char,
    },
}

impl EntityTypeName {
    /// The type's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for EntityTypeName {
    type Error = EntityTypeNameError;

    fn try_from(name: String) -> Result<EntityTypeName, EntityTypeNameError> {
        let length = name.chars().count();
        if length == 0 || length > MAX_LENGTH {
            return Err(EntityTypeNameError::Length {
                name: name.into_boxed_str(),
                length,
            });
        }
        // A comma is one of the characters a broker admits, refused only because of how a read asks.
        if name.contains(',') {
            return Err(EntityTypeNameError::Comma { name: name.into_boxed_str() });
        }
        if let Some(character) = name.chars().find(|character| !admitted_in_an_identifier(*character)) {
            return Err(EntityTypeNameError::Character {
                name: name.into_boxed_str(),
                character,
            });
        }
        Ok(EntityTypeName(name.into_boxed_str()))
    }
}

/// Whether a broker admits `character` in an identifier: a visible ASCII character other than
/// `& ? / # < > " ' = ; ( )`.
const fn admitted_in_an_identifier(character: char) -> bool {
    character.is_ascii_graphic() && !matches!(character, '&' | '?' | '/' | '#' | '<' | '>' | '"' | '\'' | '=' | ';' | '(' | ')')
}

#[cfg(test)]
mod tests {
    use crate::selection::entity_type_name::{EntityTypeName, EntityTypeNameError};
    use pretty_assertions::assert_eq;

    fn name(text: &str) -> Result<EntityTypeName, EntityTypeNameError> {
        EntityTypeName::try_from(text.to_owned())
    }

    #[test]
    fn a_type_the_broker_admits_is_selectable() {
        for text in ["AirQualityObserved", "Device", "urn:x-type:1", "a[b]%c+d", &"T".repeat(256)] {
            assert_eq!(name(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn a_type_with_a_comma_or_a_refused_character_is_not_selectable() {
        let long = "T".repeat(257);
        let cases = [
            ("A,B", EntityTypeNameError::Comma { name: "A,B".into() }),
            (
                "A B",
                EntityTypeNameError::Character {
                    name: "A B".into(),
                    character: ' ',
                },
            ),
            (
                "A<B",
                EntityTypeNameError::Character {
                    name: "A<B".into(),
                    character: '<',
                },
            ),
            (
                "A\tB",
                EntityTypeNameError::Character {
                    name: "A\tB".into(),
                    character: '\t',
                },
            ),
            (
                "Área",
                EntityTypeNameError::Character {
                    name: "Área".into(),
                    character: 'Á',
                },
            ),
            (
                "A/B",
                EntityTypeNameError::Character {
                    name: "A/B".into(),
                    character: '/',
                },
            ),
            ("", EntityTypeNameError::Length { name: "".into(), length: 0 }),
            (
                long.as_str(),
                EntityTypeNameError::Length {
                    name: long.as_str().into(),
                    length: 257,
                },
            ),
        ];

        for (text, refusal) in cases {
            assert_eq!(name(text), Err(refusal), "{text}");
        }
    }

    #[test]
    fn a_refused_type_is_named_in_its_error() {
        for text in ["A,B", "A B", "A<B", &"T".repeat(257)] {
            let error = name(text).unwrap_err();

            assert!(error.to_string().contains(&format!("'{text}'")), "{error}");
        }
    }

    #[test]
    fn a_comma_is_refused_for_what_it_does_to_the_list() {
        let error = name("A,B").unwrap_err();

        assert_eq!(
            error.to_string(),
            "the entity type 'A,B' holds a comma, but a read asks for its types as one comma-separated list, so it would ask for two"
        );
    }

    #[test]
    fn a_type_serializes_as_its_text() {
        assert_eq!(serde_json::to_string(&name("Device").unwrap()).unwrap(), r#""Device""#);
    }
}
