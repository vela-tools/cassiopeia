use crate::invalid_uri::InvalidUri;
use iri_rs::{Uri, UriBuf};
use urn_rs::Urn;

/// The scheme of a URN (RFC 8141 clause 2), which is matched without regard to case.
const URN_SCHEME: &str = "urn";

/// A URI a URI template rendered and validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedUri {
    /// A URN, in the normal form `urn-rs` writes: the `urn:` prefix and the namespace identifier
    /// lowercased and percent-encodings in uppercase hex, the rest keeping its case.
    Urn(Urn),
    /// An absolute URI of any other scheme, kept as rendered.
    Other(UriBuf),
}

impl RenderedUri {
    /// Validates rendered text as the URI it names.
    ///
    /// The text must parse as an absolute URI (RFC 3986 clause 4.3); one whose scheme is `urn` must
    /// also parse as a URN (RFC 8141 clause 2), and is written in its normal form, so
    /// `URN:NGSI-LD:Building:%2f` and `urn:ngsi-ld:Building:%2F` name one entity.
    ///
    /// # Errors
    /// Returns [`InvalidUri::NotAbsolute`] for text that is no absolute URI and
    /// [`InvalidUri::NotUrn`] for a `urn:` URI that is no URN.
    pub fn parse(text: String) -> Result<RenderedUri, InvalidUri> {
        let uri = Uri::parse(text).map_err(|refused| InvalidUri::NotAbsolute {
            text: refused.0.into_boxed_str(),
        })?;
        if !uri.scheme().eq_ignore_ascii_case(URN_SCHEME) {
            return Ok(RenderedUri::Other(uri));
        }
        let text = uri.into_inner();
        match text.parse::<Urn>() {
            Ok(urn) => Ok(RenderedUri::Urn(urn)),
            Err(source) => Err(InvalidUri::NotUrn {
                text: text.into_boxed_str(),
                source,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{invalid_uri::InvalidUri, rendered_uri::RenderedUri};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_urn_is_written_in_its_normal_form() {
        let Ok(RenderedUri::Urn(urn)) = RenderedUri::parse("URN:NGSI-LD:Building:%2f".to_owned()) else {
            panic!("a URN renders as one");
        };

        assert_eq!(urn.as_str(), "urn:ngsi-ld:Building:%2F");
    }

    #[test]
    fn text_that_is_no_absolute_uri_is_refused() {
        assert_eq!(RenderedUri::parse("B 12".to_owned()), Err(InvalidUri::NotAbsolute { text: Box::from("B 12") }));
        assert_eq!(RenderedUri::parse("B 12".to_owned()).unwrap_err().to_string(), "`B 12` is not an absolute URI");
    }

    #[test]
    fn a_uri_of_another_scheme_is_kept_as_rendered() {
        let Ok(RenderedUri::Other(uri)) = RenderedUri::parse("https://data.example.org/b/12?v=1".to_owned()) else {
            panic!("an https URI renders as one");
        };

        assert_eq!(uri.as_str(), "https://data.example.org/b/12?v=1");
    }

    #[test]
    fn a_urn_scheme_without_a_urn_is_refused() {
        assert!(matches!(RenderedUri::parse("urn:x".to_owned()), Err(InvalidUri::NotUrn { .. })));
    }
}
