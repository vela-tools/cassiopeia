use thiserror::Error;

/// Text that is no entity label: an ASCII letter followed by ASCII letters, digits and
/// underscores.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("'{rejected}' is not an entity label: a label is an ASCII letter followed by ASCII letters, digits and underscores")]
pub struct InvalidEntityLabel {
    /// The text that was refused, kept as-is because it is unvalidated input.
    pub rejected: Box<str>,
}
