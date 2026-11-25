/// How the value of an expression is inserted into a composite URI template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Insertion {
    /// Encoded by the encoding rule: normalized to NFC and percent-encoded outside RFC 3986
    /// `pchar`, so the value can never change the structure of the URI.
    Encoded,
    /// Inserted as it is, as RFC 6570's `{+var}` does, for a value that holds URI syntax on purpose;
    /// the expression is written with a trailing `| safe`.
    Raw,
}
