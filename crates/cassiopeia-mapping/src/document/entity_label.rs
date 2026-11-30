use crate::{document::invalid_entity_label::InvalidEntityLabel, transliteration::transliterated};
use cassiopeia_diagnostic::entity_template_name::EntityTemplateName;
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use derive_more::Display;
use lazy_regex::regex_is_match;
use std::borrow::Borrow;

/// The label of one entity template of a mapping document: an ASCII letter followed by ASCII
/// letters, digits and underscores, such as `station` or `aircraft_models`.
///
/// A label names an entity template inside its document and is never written to an entity. Its
/// grammar is a Tera identifier, so `{{ ids.<label> }}` reads it without bracket notation; a hyphen
/// is refused, since `{{ ids.aircraft-models }}` would be a subtraction.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Display)]
#[display("{_0}")]
pub struct EntityLabel(String);

impl EntityLabel {
    /// Builds a label, refusing text outside the label grammar.
    ///
    /// # Errors
    /// Returns [`InvalidEntityLabel`] naming the text when it is no label.
    pub fn new(label: impl Into<String>) -> Result<EntityLabel, InvalidEntityLabel> {
        let label = label.into();
        if regex_is_match!(r"^[A-Za-z][A-Za-z0-9_]*$", &label) {
            Ok(EntityLabel(label))
        } else {
            Err(InvalidEntityLabel { rejected: label.into() })
        }
    }

    /// The label `text` is spelled as: transliterated to ASCII (see [`transliterated`]), every
    /// character outside the label grammar written as `_`, and an `e` put first when the result
    /// starts with no ASCII letter, so a name, such as an attribute's, becomes the label of the
    /// entity template named after it, and `čas` gives `cas`.
    #[must_use]
    pub fn spelled_from(text: &str) -> EntityLabel {
        let spelled: String = transliterated(text)
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '_' {
                    character
                } else {
                    '_'
                }
            })
            .collect();
        if spelled.starts_with(|character: char| character.is_ascii_alphabetic()) {
            EntityLabel(spelled)
        } else {
            EntityLabel(format!("e{spelled}"))
        }
    }

    /// The label of the entity template producing the entities of `entity_type`: the type with its
    /// first letter lowercased, spelled as a label (see [`EntityLabel::spelled_from`]), such as
    /// `weatherObserved` for `WeatherObserved`.
    #[must_use]
    pub fn of_type(entity_type: &NameBuf) -> EntityLabel {
        let mut characters = entity_type.as_str().chars();
        let lowercased: String = characters
            .next()
            .map(|first| first.to_lowercase().chain(characters).collect())
            .unwrap_or_default();
        EntityLabel::spelled_from(&lowercased)
    }

    /// This label followed by `_` and `ordinal`, which tells apart two templates that would take one
    /// label.
    #[must_use]
    pub fn numbered(&self, ordinal: usize) -> EntityLabel {
        EntityLabel(format!("{}_{ordinal}", self.0))
    }

    /// The label as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// Manual because the name is a type of the diagnostic crate, which knows no label, so no derive on
// either side can relate the two.
impl From<&EntityLabel> for EntityTemplateName {
    fn from(label: &EntityLabel) -> EntityTemplateName {
        EntityTemplateName::new(label.as_str())
    }
}

// Lets a label-keyed map be looked up by a plain `&str`. The borrow is the inner string, whose
// `Hash`/`Eq` agree with the derived `Hash`/`Eq` on `EntityLabel`, so the map invariant is preserved.
impl Borrow<str> for EntityLabel {
    fn borrow(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::document::entity_label::EntityLabel;
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_label_of_letters_digits_and_underscores_is_accepted() {
        assert_eq!(EntityLabel::new("aircraft_models2").unwrap().as_str(), "aircraft_models2");
    }

    #[test]
    fn a_name_is_spelled_as_a_label_in_the_label_grammar() {
        assert_eq!(EntityLabel::spelled_from("owner").as_str(), "owner");
        assert_eq!(EntityLabel::spelled_from("ex:hasŽival").as_str(), "ex_hasZival");
        assert_eq!(EntityLabel::spelled_from("2nd").as_str(), "e2nd");
        assert_eq!(EntityLabel::spelled_from("Živa").as_str(), "Ziva");
        assert_eq!(EntityLabel::spelled_from("čas").as_str(), "cas");
        for text in ["ex:hasŽival", "2nd", "Živa", ""] {
            assert!(EntityLabel::new(EntityLabel::spelled_from(text).as_str()).is_ok(), "{text}");
        }
    }

    #[test]
    fn the_label_of_a_type_is_the_type_with_its_first_letter_lowercased() {
        for (entity_type, label) in [
            ("WeatherObserved", "weatherObserved"),
            ("ExoPlanet", "exoPlanet"),
            ("ex:Device", "ex_Device"),
            ("Čas", "cas"),
            ("Štacija", "stacija"),
        ] {
            assert_eq!(EntityLabel::of_type(&NameBuf::new(entity_type).unwrap()).as_str(), label, "{entity_type}");
        }
    }

    #[test]
    fn a_numbered_label_follows_the_label_with_its_ordinal() {
        assert_eq!(EntityLabel::spelled_from("owner").numbered(2).as_str(), "owner_2");
    }

    #[test]
    fn a_label_starting_with_a_digit_or_holding_a_hyphen_or_a_letter_outside_ascii_is_refused() {
        for refused in ["2owner", "aircraft-models", "številka", "", "_owner"] {
            assert!(EntityLabel::new(refused).is_err(), "{refused}");
        }
    }
}
