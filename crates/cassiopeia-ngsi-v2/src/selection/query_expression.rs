use crate::selection::passed_text::{PassedTextError, passed_as_written};
use derive_more::Display;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A Simple Query Language expression an entity must satisfy, the `q` of a read: a text that is not
/// blank, holds no control character or line break and does not end in `;`, passed to the broker as
/// written.
///
/// The expression is the broker's to read: one it cannot read is answered `400`, which names it. The
/// reader joins its own statements after it with `;`, which a broker reads as "all of these hold". A
/// broker drops one `;` at the end of an expression but refuses two in a row, so an expression that
/// ends in `;` would be read alone and refused once a statement is joined to it.
#[derive(Debug, Clone, PartialEq, Eq, Display, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct QueryExpression(Box<str>);

/// Why a text is no query expression.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum QueryExpressionError {
    /// The text is blank or holds a control character or a line break.
    #[error("`q` is sent to a broker as written, so it is a text that is not blank and holds no control character or line break, but {reason}")]
    Unsendable {
        /// What the text holds that a broker cannot be sent.
        reason: PassedTextError,
    },

    /// The text ends in `;`.
    #[error(
        "`q` ends in `;`, which a broker drops from an expression read alone but refuses once a read joins its own statements after it: write it without the last `;`"
    )]
    EndsInSemicolon,
}

impl QueryExpression {
    /// The expression's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for QueryExpression {
    type Error = QueryExpressionError;

    fn try_from(expression: String) -> Result<QueryExpression, QueryExpressionError> {
        passed_as_written(&expression).map_err(|reason| QueryExpressionError::Unsendable { reason })?;
        if expression.ends_with(';') {
            return Err(QueryExpressionError::EndsInSemicolon);
        }
        Ok(QueryExpression(expression.into_boxed_str()))
    }
}

#[cfg(test)]
mod tests {
    use crate::selection::{
        passed_text::PassedTextError,
        query_expression::{QueryExpression, QueryExpressionError},
    };
    use pretty_assertions::assert_eq;

    fn expression(text: &str) -> Result<QueryExpression, QueryExpressionError> {
        QueryExpression::try_from(text.to_owned())
    }

    #[test]
    fn an_expression_is_kept_as_written() {
        for text in ["status==active", "status==active;temperature>20", "name=='a;b'"] {
            assert_eq!(expression(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn a_blank_or_multi_line_expression_is_refused() {
        assert_eq!(
            expression("  "),
            Err(QueryExpressionError::Unsendable {
                reason: PassedTextError::Blank
            })
        );
        assert_eq!(
            expression("a==1\n;b==2"),
            Err(QueryExpressionError::Unsendable {
                reason: PassedTextError::ControlOrLineBreak { character: '\n' }
            })
        );
    }

    #[test]
    fn an_expression_that_ends_in_a_semicolon_is_refused() {
        assert_eq!(expression("status==active;"), Err(QueryExpressionError::EndsInSemicolon));
        assert!(expression("status==active;").unwrap_err().to_string().starts_with("`q` ends in `;`"));
    }

    #[test]
    fn an_expression_serializes_as_its_text_and_is_checked_when_read() {
        assert_eq!(serde_json::to_string(&expression("a==1").unwrap()).unwrap(), r#""a==1""#);
        assert_eq!(serde_json::from_str::<QueryExpression>(r#""a==1""#).unwrap(), expression("a==1").unwrap());
        assert!(serde_json::from_str::<QueryExpression>(r#""a==1;""#).is_err());
    }
}
