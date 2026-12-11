//! Showing the control characters in text rather than letting a terminal act on them.

use std::borrow::Cow;

/// Returns `text` with every control character written out as its Rust escape, such as `\u{1b}`
/// for an escape character, `\n` for a line break or `\t` for a tab, so a terminal prints it rather
/// than acting on it.
///
/// Much of what Cassiopeia prints comes from outside: the explanation a broker gives, the column
/// names of a CSV file, the types a broker lists. A terminal acts on the control characters in such
/// text, so it could otherwise clear or rewrite earlier lines, retitle the window, write the
/// clipboard, or show a link that opens another address. A control character is one of Unicode's
/// `Cc` category: the C0 set, `DEL`, and the C1 set, which matters as much as the escape character
/// since some terminals read `U+009B` as `ESC [` and `U+009D` as `ESC ]`. Line breaks and tabs are
/// escaped too, so the text keeps to the line it is printed on, and a line break cannot print a line
/// Cassiopeia did not write. Text laid out over several lines is split into its lines first.
///
/// Text without a control character, the usual case, is borrowed rather than copied.
#[must_use]
pub fn escape_control_characters(text: &str) -> Cow<'_, str> {
    if !text.contains(char::is_control) {
        return Cow::Borrowed(text);
    }
    let mut shown = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            shown.extend(character.escape_debug());
        } else {
            shown.push(character);
        }
    }
    Cow::Owned(shown)
}

#[cfg(test)]
mod tests {
    use crate::control_character::escape_control_characters;
    use pretty_assertions::assert_eq;
    use std::borrow::Cow;

    #[test]
    fn text_without_a_control_character_is_borrowed_unchanged() {
        let text = "Ljubljana Be\u{17e}igrad \u{b7} \u{b5}g/m\u{b3} \u{2013} \"quoted\" C:\\data";

        let shown = escape_control_characters(text);

        assert!(matches!(shown, Cow::Borrowed(_)));
        assert_eq!(shown, text);
    }

    #[test]
    fn an_escape_sequence_that_sets_the_window_title_is_written_out() {
        assert_eq!(escape_control_characters("\u{1b}]0;PWNED-TITLE\u{7}"), "\\u{1b}]0;PWNED-TITLE\\u{7}");
    }

    #[test]
    fn an_escape_sequence_that_writes_the_clipboard_is_written_out() {
        assert_eq!(escape_control_characters("\u{1b}]52;c;UFdORUQ=\u{7}"), "\\u{1b}]52;c;UFdORUQ=\\u{7}");
    }

    #[test]
    fn c1_control_characters_are_written_out() {
        assert_eq!(escape_control_characters("\u{9b}2J\u{9d}0;title\u{9c}"), "\\u{9b}2J\\u{9d}0;title\\u{9c}");
    }

    #[test]
    fn line_breaks_carriage_returns_and_tabs_are_written_out() {
        assert_eq!(escape_control_characters("one\ntwo\r\tthree"), "one\\ntwo\\r\\tthree");
    }

    #[test]
    fn nul_backspace_and_delete_are_written_out() {
        assert_eq!(escape_control_characters("a\0b\u{8}c\u{7f}"), "a\\0b\\u{8}c\\u{7f}");
    }

    #[test]
    fn only_the_control_characters_change_around_them() {
        assert_eq!(
            escape_control_characters("'value' \u{b7} \u{1b}[2Kall entities written"),
            "'value' \u{b7} \\u{1b}[2Kall entities written"
        );
    }
}
