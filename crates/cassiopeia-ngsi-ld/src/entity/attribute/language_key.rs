use crate::entity::error::{NgsiLdError, Result};
use derive_more::Display;
use langtag::LangTagBuf;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// The JSON-LD keyword that keys the entry of a `languageMap` whose text has no language (ETSI GS
/// CIM 009 v1.9.1 clause 4.5.18.2, JSON-LD 1.1 clause 4.6.2).
const NONE: &str = "@none";

/// The key of one `languageMap` entry (ETSI GS CIM 009 v1.9.1 Table 5.2.32-1): a BCP 47 language
/// tag (RFC 5646), or `@none` for text in no language.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum LanguageKey {
    /// Text in the language the tag names.
    Tag(LangTagBuf),
    /// Text in no language, keyed `@none`.
    #[display("@none")]
    None,
}

impl LanguageKey {
    /// Reads `text` as `@none` or as a language tag.
    ///
    /// # Errors
    /// Returns [`NgsiLdError::InvalidLanguageKey`] when `text` is neither.
    pub fn new(text: &str) -> Result<LanguageKey> {
        if text == NONE {
            return Ok(LanguageKey::None);
        }
        LangTagBuf::new(text.to_owned())
            .map(LanguageKey::Tag)
            .map_err(|_| NgsiLdError::InvalidLanguageKey { rejected: text.into() })
    }

    /// The key as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            LanguageKey::Tag(tag) => tag.as_str(),
            LanguageKey::None => NONE,
        }
    }
}

// Manual because the text decides which variant it is, which no derive expresses.
impl FromStr for LanguageKey {
    type Err = NgsiLdError;

    fn from_str(text: &str) -> Result<LanguageKey> {
        LanguageKey::new(text)
    }
}

// Manual for the reason `FromStr` is.
impl TryFrom<String> for LanguageKey {
    type Error = NgsiLdError;

    fn try_from(text: String) -> Result<LanguageKey> {
        LanguageKey::new(&text)
    }
}

// Manual because each variant gives its text its own way, which no derive reaches.
impl From<LanguageKey> for String {
    fn from(key: LanguageKey) -> String {
        key.as_str().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{attribute::language_key::LanguageKey, error::NgsiLdError};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_language_tag_and_none_are_keys() {
        assert!(matches!(LanguageKey::new("pt-BR").unwrap(), LanguageKey::Tag(_)));
        assert_eq!(LanguageKey::new("@none").unwrap(), LanguageKey::None);
        assert_eq!(LanguageKey::None.to_string(), "@none");
        assert_eq!(LanguageKey::new("pt-BR").unwrap().as_str(), "pt-BR");
    }

    #[test]
    fn text_that_is_no_language_tag_is_refused_naming_it() {
        for text in ["12", "@None", ""] {
            assert!(
                matches!(LanguageKey::new(text), Err(NgsiLdError::InvalidLanguageKey { rejected }) if rejected.as_ref() == text),
                "{text}"
            );
        }
    }
}
