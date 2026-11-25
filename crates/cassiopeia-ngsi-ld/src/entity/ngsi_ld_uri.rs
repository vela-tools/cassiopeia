use crate::entity::invalid_uri::InvalidUri;
use derive_more::{AsRef, Display};
use iri_rs::Uri;
use serde::{Deserialize, Serialize};
use std::{borrow::Borrow, str::FromStr};
use urn_rs::Urn;

/// The prefix that names the `urn` scheme, matched without regard to ASCII case because a URI scheme
/// is case-insensitive (RFC 3986 clause 3.1).
const URN_PREFIX: &str = "urn:";

/// A URI as NGSI-LD identifies a resource by one: an entity's `id`, a Relationship's `object` and an
/// instance's `datasetId` (ETSI GS CIM 009 v1.9.1 clauses 4.5.1, 4.5.3 and 4.5.5.1).
///
/// Any absolute URI (RFC 3986 clause 4.3) is held. One whose scheme is `urn` must also be a URN
/// (RFC 8141 clause 2) and is held in its normal form: the `urn:` prefix and the namespace
/// identifier lowercased and percent-encodings in uppercase hex, the rest keeping its case. Every
/// other URI is kept as written. Two URIs are the same identifier when their texts are equal, so
/// `URN:NGSI-LD:Building:%2f` and `urn:ngsi-ld:Building:%2F` name one entity.
///
/// Only the validated text is kept: an identifier is carried by every fragment of every entity and
/// compared as text, and never taken apart into its components once it is validated.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, AsRef, Display, Serialize, Deserialize)]
#[as_ref(forward)]
#[display("{_0}")]
#[serde(try_from = "String", into = "String")]
pub struct NgsiLdUri(Box<str>);

impl NgsiLdUri {
    /// Validates `text` as the URI it names.
    ///
    /// # Errors
    /// Returns [`InvalidUri::NotAbsolute`] for text that is no absolute URI and
    /// [`InvalidUri::NotUrn`] for a `urn:` URI that is no URN.
    pub fn parse(text: String) -> Result<NgsiLdUri, InvalidUri> {
        let uri = Uri::parse(text).map_err(|refused| InvalidUri::NotAbsolute {
            text: refused.0.into_boxed_str(),
        })?;
        let names_urn = uri.get(..URN_PREFIX.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(URN_PREFIX));
        if !names_urn {
            return Ok(NgsiLdUri(uri.into_inner().into_boxed_str()));
        }
        let text = uri.into_inner();
        let urn = text.parse::<Urn>().map_err(|source| InvalidUri::NotUrn {
            text: text.as_str().into(),
            source,
        })?;
        Uri::parse(urn.into_string())
            .map(|uri| NgsiLdUri(uri.into_inner().into_boxed_str()))
            .map_err(|refused| InvalidUri::NotAbsolute {
                text: refused.0.into_boxed_str(),
            })
    }

    /// The URI as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// Manual because the text is validated, which no derive does.
impl FromStr for NgsiLdUri {
    type Err = InvalidUri;

    fn from_str(text: &str) -> Result<NgsiLdUri, InvalidUri> {
        NgsiLdUri::parse(text.to_owned())
    }
}

// Manual for the reason `FromStr` is.
impl TryFrom<String> for NgsiLdUri {
    type Error = InvalidUri;

    fn try_from(text: String) -> Result<NgsiLdUri, InvalidUri> {
        NgsiLdUri::parse(text)
    }
}

// Manual because the text converts into a `String` only through its own method.
impl From<NgsiLdUri> for String {
    fn from(uri: NgsiLdUri) -> String {
        uri.0.into_string()
    }
}

// Lets a map keyed by URIs be looked up by a plain `&str`. The borrow is the URI's text, whose
// `Hash`/`Eq`/`Ord` agree with the derived ones, which compare that text.
impl Borrow<str> for NgsiLdUri {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{invalid_uri::InvalidUri, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_urn_is_held_in_its_normal_form() {
        assert_eq!(
            NgsiLdUri::parse("URN:NGSI-LD:Building:%2f".to_owned()).unwrap().as_str(),
            "urn:ngsi-ld:Building:%2F"
        );
    }

    #[test]
    fn a_urn_in_two_spellings_is_one_identifier() {
        assert_eq!(
            NgsiLdUri::parse("URN:NGSI-LD:Building:%2f".to_owned()).unwrap(),
            NgsiLdUri::parse("urn:ngsi-ld:Building:%2F".to_owned()).unwrap()
        );
    }

    #[test]
    fn a_uri_of_another_scheme_is_kept_as_written() {
        assert_eq!(
            NgsiLdUri::parse("https://data.example.org/b/12?v=1".to_owned()).unwrap().as_str(),
            "https://data.example.org/b/12?v=1"
        );
    }

    #[test]
    fn text_that_is_no_absolute_uri_is_refused_naming_it() {
        assert_eq!(NgsiLdUri::parse("B 12".to_owned()), Err(InvalidUri::NotAbsolute { text: Box::from("B 12") }));
        assert_eq!(NgsiLdUri::parse("B 12".to_owned()).unwrap_err().to_string(), "`B 12` is not an absolute URI");
        assert!(NgsiLdUri::parse("datasets/gfs".to_owned()).is_err());
        assert!(NgsiLdUri::parse(String::new()).is_err());
    }

    #[test]
    fn a_urn_scheme_without_a_urn_is_refused() {
        assert!(matches!(NgsiLdUri::parse("urn:x".to_owned()), Err(InvalidUri::NotUrn { .. })));
    }

    #[test]
    fn a_uri_round_trips_through_json_as_a_plain_string() {
        let uri: NgsiLdUri = serde_json::from_str(r#""URN:ngsi-ld:A:1""#).unwrap();

        assert_eq!(serde_json::to_string(&uri).unwrap(), r#""urn:ngsi-ld:A:1""#);
        assert!(serde_json::from_str::<NgsiLdUri>(r#""no uri""#).is_err());
    }
}
