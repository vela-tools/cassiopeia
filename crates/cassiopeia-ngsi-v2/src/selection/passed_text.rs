use thiserror::Error;

/// Why a text cannot be passed to a broker as written, as the value of one query parameter.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PassedTextError {
    /// The text is empty or holds only whitespace.
    #[error("it is blank")]
    Blank,

    /// The text holds a control character, a line break among them, or a line or paragraph
    /// separator.
    #[error("it holds {character:?}, a control character or a line break")]
    ControlOrLineBreak {
        /// The first such character the text holds.
        character: char,
    },
}

/// Checks that `text` can be passed to a broker as written: it is not blank and holds no control
/// character or line break.
///
/// Cassiopeia does not read the language of a text it passes, which is the broker's, so it checks
/// only what no expression in it holds: a blank one asks for nothing, and a control character or a
/// line break, the Unicode line and paragraph separators included, has no place on the one line of a
/// query.
///
/// # Errors
///
/// Returns [`PassedTextError::Blank`] for a blank text and [`PassedTextError::ControlOrLineBreak`] for
/// one that holds a control character or a line break.
pub(crate) fn passed_as_written(text: &str) -> Result<(), PassedTextError> {
    if text.trim().is_empty() {
        return Err(PassedTextError::Blank);
    }
    match text
        .chars()
        .find(|character| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'))
    {
        Some(character) => Err(PassedTextError::ControlOrLineBreak { character }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::selection::passed_text::{PassedTextError, passed_as_written};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_text_on_one_line_is_passed_as_written() {
        for text in ["^Madrid-.*", "status==active;temperature>20", "name=='a b'", "ñ"] {
            assert_eq!(passed_as_written(text), Ok(()), "{text}");
        }
    }

    #[test]
    fn a_blank_text_or_one_with_a_control_character_is_refused() {
        assert_eq!(passed_as_written(""), Err(PassedTextError::Blank));
        assert_eq!(passed_as_written("  \t"), Err(PassedTextError::Blank));
        assert_eq!(passed_as_written("a\nb"), Err(PassedTextError::ControlOrLineBreak { character: '\n' }));
        assert_eq!(passed_as_written("a\u{7f}"), Err(PassedTextError::ControlOrLineBreak { character: '\u{7f}' }));
        assert_eq!(
            passed_as_written("a==1\u{2028}b==2"),
            Err(PassedTextError::ControlOrLineBreak { character: '\u{2028}' })
        );
    }
}
