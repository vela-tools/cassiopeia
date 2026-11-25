use thiserror::Error;
use urn_rs::Error as UrnError;

/// Why rendered text is not the URI a URI template has to give.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum InvalidUri {
    /// The text does not parse as an absolute URI (RFC 3986 clause 4.3).
    #[error("`{text}` is not an absolute URI")]
    NotAbsolute {
        /// The rendered text, kept as-is because it is unvalidated input.
        text: Box<str>,
    },

    /// The text names the `urn` scheme but does not parse as a URN (RFC 8141 clause 2).
    #[error("`{text}` is not a URN")]
    NotUrn {
        /// The rendered text, kept as-is because it is unvalidated input.
        text: Box<str>,
        /// Why `urn-rs` refused it.
        #[source]
        source: UrnError,
    },
}
