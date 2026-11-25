use thiserror::Error;
use urn_rs::Error as UrnError;

/// Why text is not the URI an NGSI-LD identifier has to be.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum InvalidUri {
    /// The text does not parse as an absolute URI (RFC 3986 clause 4.3).
    #[error("`{text}` is not an absolute URI")]
    NotAbsolute {
        /// The text, kept as-is because it is unvalidated input.
        text: Box<str>,
    },

    /// The text names the `urn` scheme but does not parse as a URN (RFC 8141 clause 2).
    #[error("`{text}` is not a URN")]
    NotUrn {
        /// The text, kept as-is because it is unvalidated input.
        text: Box<str>,
        /// Why `urn-rs` refused it.
        #[source]
        source: UrnError,
    },
}

impl InvalidUri {
    /// The text that was refused.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            InvalidUri::NotAbsolute { text } | InvalidUri::NotUrn { text, .. } => text,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{invalid_uri::InvalidUri, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_refusal_names_the_text_it_refused_whichever_rule_it_broke() {
        let not_absolute = NgsiLdUri::parse("B 12".to_owned()).unwrap_err();
        let not_urn = NgsiLdUri::parse("urn:x".to_owned()).unwrap_err();

        assert_eq!(
            (not_absolute.text(), not_absolute.to_string().as_str()),
            ("B 12", "`B 12` is not an absolute URI")
        );
        assert!(matches!(not_urn, InvalidUri::NotUrn { .. }));
        assert_eq!((not_urn.text(), not_urn.to_string().as_str()), ("urn:x", "`urn:x` is not a URN"));
    }
}
