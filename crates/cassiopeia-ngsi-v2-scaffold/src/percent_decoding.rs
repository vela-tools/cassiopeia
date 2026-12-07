/// Whether a scaffolded mapping decodes the text values a broker's producers percent-encoded.
///
/// Orion refuses the characters `<`, `>`, `"`, `'`, `=`, `;`, `(` and `)` in a value, so some
/// producers percent-encode them. A mapping that decodes passes every reference whose values were
/// text through `percent_decode`: the value of a Property, a sub-attribute's value and a `unitCode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PercentDecoding {
    /// Every value is read as served.
    #[default]
    AsServed,
    /// Every reference whose values were text is decoded.
    Decoded,
}
