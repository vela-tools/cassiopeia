use deunicode::deunicode;
use std::borrow::Cow;
use unicode_normalization::UnicodeNormalization;

/// The ASCII text `text` transliterates to, so `Čas` gives `Cas` and `München` gives `Munchen`.
///
/// All-ASCII text is returned as it is. Any other text is transliterated with `deunicode` and
/// NFC-normalized, which is what the `ascii_id` filter and the labels of entity templates derived
/// from a name both clean from, so one name is read as the same ASCII text in both.
#[must_use]
pub fn transliterated(text: &str) -> Cow<'_, str> {
    if text.is_ascii() {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(deunicode(text).nfc().collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::transliteration::transliterated;
    use pretty_assertions::assert_eq;
    use std::borrow::Cow;

    #[test]
    fn ascii_text_is_returned_as_it_is() {
        assert!(matches!(transliterated("owner_2"), Cow::Borrowed("owner_2")));
        assert_eq!(transliterated(""), "");
    }

    #[test]
    fn letters_outside_ascii_give_their_ascii_spelling() {
        assert_eq!(transliterated("Čas"), "Cas");
        assert_eq!(transliterated("München Hbf"), "Munchen Hbf");
        assert_eq!(transliterated("Straße"), "Strasse");
    }

    #[test]
    fn composed_and_decomposed_spellings_give_the_same_text() {
        assert_eq!(transliterated("C\u{30C}as"), transliterated("\u{10C}as"));
    }
}
