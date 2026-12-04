use crate::selection::passed_text::{PassedTextError, passed_as_written};
use derive_more::Display;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A regular expression an entity's id must match, the `idPattern` of a read: a text that is not
/// blank and holds no control character or line break, passed to the broker as written.
///
/// The expression is the broker's to read: one it cannot read is answered `400`, which names it.
#[derive(Debug, Clone, PartialEq, Eq, Display, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct IdPattern(Box<str>);

/// Why a text is no id pattern.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IdPatternError {
    /// The text is blank or holds a control character or a line break.
    #[error("`idPattern` is sent to a broker as written, so it is a text that is not blank and holds no control character or line break, but {reason}")]
    Unsendable {
        /// What the text holds that a broker cannot be sent.
        reason: PassedTextError,
    },
}

impl IdPattern {
    /// The pattern's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for IdPattern {
    type Error = IdPatternError;

    fn try_from(pattern: String) -> Result<IdPattern, IdPatternError> {
        passed_as_written(&pattern).map_err(|reason| IdPatternError::Unsendable { reason })?;
        Ok(IdPattern(pattern.into_boxed_str()))
    }
}

#[cfg(test)]
mod tests {
    use crate::selection::{
        id_pattern::{IdPattern, IdPatternError},
        passed_text::PassedTextError,
    };
    use pretty_assertions::assert_eq;

    fn pattern(text: &str) -> Result<IdPattern, IdPatternError> {
        IdPattern::try_from(text.to_owned())
    }

    #[test]
    fn a_pattern_is_kept_as_written() {
        assert_eq!(pattern("^Madrid-.*").unwrap().as_str(), "^Madrid-.*");
    }

    #[test]
    fn a_blank_or_multi_line_pattern_is_refused_naming_the_member() {
        assert_eq!(
            pattern(""),
            Err(IdPatternError::Unsendable {
                reason: PassedTextError::Blank
            })
        );
        assert_eq!(
            pattern("^a\n"),
            Err(IdPatternError::Unsendable {
                reason: PassedTextError::ControlOrLineBreak { character: '\n' }
            })
        );
        assert_eq!(
            pattern(" ").unwrap_err().to_string(),
            "`idPattern` is sent to a broker as written, so it is a text that is not blank and holds no control character or line break, but it is blank"
        );
    }

    #[test]
    fn a_pattern_serializes_as_its_text_and_is_checked_when_read() {
        assert_eq!(serde_json::to_string(&pattern("^d-").unwrap()).unwrap(), r#""^d-""#);
        assert_eq!(serde_json::from_str::<IdPattern>(r#""^d-""#).unwrap(), pattern("^d-").unwrap());
        assert!(serde_json::from_str::<IdPattern>(r#""""#).is_err());
    }
}
