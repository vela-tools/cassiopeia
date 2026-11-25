use thiserror::Error;

/// Why the literal text of a URI template is not URI text.
#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum LiteralError {
    /// A character RFC 3986 admits nowhere in a URI, such as a space.
    #[error("{character:?} at byte {offset} is not a URI character; percent-encode it")]
    NotUriCharacter {
        /// The character.
        character: char,
        /// Where it starts in the literal text, counted in bytes from 0.
        offset: usize,
    },

    /// A `%` that does not start a percent-encoding of two hexadecimal digits.
    #[error("the `%` at byte {offset} does not start a percent-encoding; write `%25` for a percent sign")]
    StrayPercent {
        /// Where the `%` stands in the literal text, counted in bytes from 0.
        offset: usize,
    },
}
