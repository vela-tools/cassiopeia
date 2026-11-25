use crate::literal_error::LiteralError;
use derive_more::{AsRef, Display};

/// The characters RFC 3986 admits in a URI besides letters and digits: the unreserved marks
/// (clause 2.3), the gen-delims and the sub-delims (clause 2.2).
const URI_MARKS: &[u8] = b"-._~:/?#[]@!$&'()*+,;=";

/// The literal text of a URI template, checked to consist of URI characters: unreserved and reserved
/// characters (RFC 3986 clauses 2.2 and 2.3), and percent-encodings of two hexadecimal digits
/// (clause 2.1).
///
/// The literal text is kept verbatim in every URI the template renders, so text that is no URI text
/// would make every one of them invalid; it is refused when the mapping loads instead.
#[derive(Debug, Clone, PartialEq, Eq, Hash, AsRef, Display)]
#[as_ref(str)]
#[display("{_0}")]
pub struct UriText(String);

impl UriText {
    /// Checks `text` as the literal text of a URI template.
    ///
    /// # Errors
    /// Returns [`LiteralError`] naming the first character that is no URI character, or the first
    /// `%` that starts no percent-encoding.
    pub fn new(text: impl Into<String>) -> Result<UriText, LiteralError> {
        let text = text.into();
        check_literal(&text)?;
        Ok(UriText(text))
    }

    /// The text as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Checks that `text` consists of URI characters, refusing the first that is not.
fn check_literal(text: &str) -> Result<(), LiteralError> {
    let mut characters = text.char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        if character == '%' {
            // A copy of the walk, so two characters are looked ahead at without consuming them.
            let mut digits = characters.clone().take(2).filter(|(_, digit)| digit.is_ascii_hexdigit());
            if digits.next().is_none() || digits.next().is_none() {
                return Err(LiteralError::StrayPercent { offset });
            }
            characters.nth(1);
        } else if !(character.is_ascii_alphanumeric() || u8::try_from(character).is_ok_and(|byte| URI_MARKS.contains(&byte))) {
            return Err(LiteralError::NotUriCharacter { character, offset });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        literal_error::LiteralError,
        uri_text::{UriText, check_literal},
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_urn_prefix_is_uri_text() {
        assert_eq!(UriText::new("urn:ngsi-ld:T:").unwrap().as_str(), "urn:ngsi-ld:T:");
    }

    #[test]
    fn every_reserved_and_unreserved_character_is_uri_text() {
        assert_eq!(check_literal("https://data.example.org/b/12?v=1&w=[2]#f;!$'()*+,~@"), Ok(()));
    }

    #[test]
    fn a_space_is_refused_naming_it_and_where_it_stands() {
        let refusal = check_literal("urn:ngsi-ld:T:a b").unwrap_err();

        assert_eq!(refusal, LiteralError::NotUriCharacter { character: ' ', offset: 15 });
        assert_eq!(refusal.to_string(), "' ' at byte 15 is not a URI character; percent-encode it");
    }

    #[test]
    fn a_character_outside_ascii_is_refused() {
        assert_eq!(
            check_literal("urn:ngsi-ld:Mesto:Ž"),
            Err(LiteralError::NotUriCharacter { character: 'Ž', offset: 18 })
        );
    }

    #[test]
    fn a_percent_encoding_is_uri_text_and_a_stray_percent_is_not() {
        assert_eq!(check_literal("urn:ngsi-ld:T:a%20b%2f"), Ok(()));
        assert_eq!(check_literal("urn:ngsi-ld:T:50%"), Err(LiteralError::StrayPercent { offset: 16 }));
        assert_eq!(check_literal("urn:ngsi-ld:T:%2"), Err(LiteralError::StrayPercent { offset: 14 }));
        assert_eq!(check_literal("urn:ngsi-ld:T:%zz"), Err(LiteralError::StrayPercent { offset: 14 }));
    }
}
