use crate::entity::error::{NgsiLdError, Result};
use compact_str::CompactString;
use derive_more::Display;
use iri_rs::IriBuf;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// One value of a `VocabProperty`'s `vocab` (ETSI GS CIM 009 v1.9.1 clause 4.5.20.2): a term, a
/// compact IRI or an absolute IRI, which the `@context` expands to the IRI it stands for. It is
/// written exactly as resolved.
///
/// A value is text that holds no whitespace and does not start with `@`, which would make it a
/// JSON-LD keyword rather than a vocabulary term.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[display("{_0}")]
#[serde(try_from = "String", into = "String")]
pub struct VocabTerm(CompactString);

impl VocabTerm {
    /// Builds a vocabulary value, refusing text that cannot be one.
    ///
    /// # Errors
    /// Returns [`NgsiLdError::InvalidVocabTerm`] when `text` is empty, holds whitespace, or starts
    /// with `@`.
    pub fn new(text: &str) -> Result<VocabTerm> {
        if text.is_empty() || text.starts_with('@') || text.chars().any(char::is_whitespace) {
            Err(NgsiLdError::InvalidVocabTerm { rejected: text.into() })
        } else {
            Ok(VocabTerm(CompactString::from(text)))
        }
    }

    /// The value as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// Manual because the text is validated, which no derive does.
impl FromStr for VocabTerm {
    type Err = NgsiLdError;

    fn from_str(text: &str) -> Result<VocabTerm> {
        VocabTerm::new(text)
    }
}

// Manual for the reason `FromStr` is.
impl TryFrom<String> for VocabTerm {
    type Error = NgsiLdError;

    fn try_from(text: String) -> Result<VocabTerm> {
        VocabTerm::new(&text)
    }
}

// Manual because an absolute IRI starts with its scheme, a letter (RFC 3987 clause 2.2), and holds
// no whitespace, so every IRI is a vocabulary value, which no derive knows.
impl From<IriBuf> for VocabTerm {
    fn from(iri: IriBuf) -> VocabTerm {
        VocabTerm(CompactString::from(iri.into_inner()))
    }
}

// Manual because `CompactString` converts into a `String` only through its own method.
impl From<VocabTerm> for String {
    fn from(term: VocabTerm) -> String {
        term.0.into_string()
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{attribute::vocab_term::VocabTerm, error::NgsiLdError};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_term_a_compact_iri_and_an_absolute_iri_are_vocabulary_values() {
        for text in ["scheduled", "schema:Flight", "https://wiki.openstreetmap.org/wiki/Tag:amenity=ice%20cream"] {
            assert_eq!(VocabTerm::new(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn text_with_whitespace_a_keyword_or_nothing_is_refused_naming_it() {
        for text in ["two words", "@id", "", "tab\there"] {
            assert!(
                matches!(VocabTerm::new(text), Err(NgsiLdError::InvalidVocabTerm { rejected }) if rejected.as_ref() == text),
                "{text}"
            );
        }
    }
}
