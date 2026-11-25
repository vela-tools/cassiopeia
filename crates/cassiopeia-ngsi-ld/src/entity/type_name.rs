use crate::entity::{
    error::{NgsiLdError, Result},
    name::NameBuf,
};
use derive_more::{Display, From};
use iri_rs::IriBuf;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// One entity type as an entity's `type`, or a Relationship's `objectType`, names it (ETSI GS CIM
/// 009 v1.9.1 clauses 4.5.1 and 4.16): a type name (clause 4.6.2), which a term or a compact IRI is,
/// or an absolute IRI. It is written exactly as declared, never compacted or expanded.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, From, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum TypeName {
    /// A type name: a term, or a compact IRI such as `schema:Thing`.
    Name(NameBuf),
    /// An absolute IRI, such as `https://smartdatamodels.org/dataModel.Building/Building`.
    Iri(IriBuf),
}

impl TypeName {
    /// Reads `text` as a type name, or else as an absolute IRI.
    ///
    /// # Errors
    /// Returns [`NgsiLdError::InvalidTypeName`] when `text` is neither.
    pub fn new(text: &str) -> Result<TypeName> {
        NameBuf::new(text)
            .map(TypeName::Name)
            .or_else(|_| IriBuf::new(text.to_owned()).map(TypeName::Iri))
            .map_err(|_| NgsiLdError::InvalidTypeName { rejected: text.into() })
    }

    /// The type as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            TypeName::Name(name) => name.as_str(),
            TypeName::Iri(iri) => iri.as_str(),
        }
    }
}

// Manual because the text decides which variant it is, which no derive expresses.
impl FromStr for TypeName {
    type Err = NgsiLdError;

    fn from_str(text: &str) -> Result<TypeName> {
        TypeName::new(text)
    }
}

// Manual for the reason `FromStr` is.
impl TryFrom<String> for TypeName {
    type Error = NgsiLdError;

    fn try_from(text: String) -> Result<TypeName> {
        TypeName::new(&text)
    }
}

// Manual because each variant gives its text its own way, which no derive reaches.
impl From<TypeName> for String {
    fn from(type_name: TypeName) -> String {
        match type_name {
            TypeName::Name(name) => name.to_string(),
            TypeName::Iri(iri) => iri.into_inner(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{error::NgsiLdError, type_name::TypeName};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_term_or_a_compact_iri_is_a_type_name() {
        assert!(matches!(TypeName::new("WeatherObserved").unwrap(), TypeName::Name(_)));
        assert!(matches!(TypeName::new("schema:Thing").unwrap(), TypeName::Name(_)));
    }

    #[test]
    fn an_absolute_iri_is_kept_as_written() {
        let iri = TypeName::new("https://smartdatamodels.org/dataModel.Building/Building").unwrap();

        assert!(matches!(iri, TypeName::Iri(_)));
        assert_eq!(iri.as_str(), "https://smartdatamodels.org/dataModel.Building/Building");
    }

    #[test]
    fn text_that_is_neither_is_refused_naming_it() {
        for text in ["9Thing", "two words", ""] {
            assert!(
                matches!(TypeName::new(text), Err(NgsiLdError::InvalidTypeName { rejected }) if rejected.as_ref() == text),
                "{text}"
            );
        }
    }

    #[test]
    fn a_type_name_round_trips_through_json_as_a_plain_string() {
        let type_name: TypeName = serde_json::from_str(r#""https://example.org/T""#).unwrap();

        assert_eq!(serde_json::to_string(&type_name).unwrap(), r#""https://example.org/T""#);
    }
}
