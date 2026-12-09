use crate::{json_array::json_array, json_kind::JsonKind};
use thiserror::Error;

/// What a broker answered the registrations request with: whether it holds a registration of a
/// context provider.
///
/// The registrations themselves are never read: one is enough to tell that a query can be forwarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrationsAnswer {
    /// The broker holds no registration, so it forwards no query.
    NoneHeld,
    /// The broker holds a registration, so it forwards a query that does not send
    /// `options=skipForwarding`.
    Held,
}

/// Why a body is no list of registrations.
#[derive(Debug, Error)]
pub enum RegistrationsDefect {
    /// The body is no JSON, with the parser's reason in the message, as `json_array` says.
    #[error("the list of registrations is no JSON: {reason}")]
    NotJson {
        /// Why the body is no JSON.
        reason: serde_json::Error,
    },

    /// The body is JSON, but no array.
    #[error("the list of registrations is a JSON {found}, not an array")]
    NotAnArray {
        /// What the body is.
        found: JsonKind,
    },
}

impl RegistrationsAnswer {
    /// Reads the body of a broker's `200` to the registrations request: a JSON array, empty when the
    /// broker holds no registration.
    ///
    /// # Errors
    ///
    /// Returns [`RegistrationsDefect::NotJson`] for a body that is no JSON, and
    /// [`RegistrationsDefect::NotAnArray`] for one that is no array.
    pub fn from_body(body: &[u8]) -> Result<RegistrationsAnswer, RegistrationsDefect> {
        let registrations = json_array(
            body,
            |reason| RegistrationsDefect::NotJson { reason },
            |found| RegistrationsDefect::NotAnArray { found },
        )?;
        Ok(if registrations.is_empty() {
            RegistrationsAnswer::NoneHeld
        } else {
            RegistrationsAnswer::Held
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        json_kind::JsonKind,
        request::registrations_answer::{RegistrationsAnswer, RegistrationsDefect},
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn an_empty_array_holds_no_registration() {
        assert_eq!(RegistrationsAnswer::from_body(b"[]").unwrap(), RegistrationsAnswer::NoneHeld);
        assert_eq!(RegistrationsAnswer::from_body(b" [ ]\n").unwrap(), RegistrationsAnswer::NoneHeld);
    }

    #[test]
    fn an_array_with_any_item_holds_a_registration() {
        let registration =
            br#"[{"id":"5a8f","dataProvided":{"entities":[{"idPattern":".*"}]},"provider":{"http":{"url":"http://p.example/v2"}},"status":"active"}]"#;

        assert_eq!(RegistrationsAnswer::from_body(registration).unwrap(), RegistrationsAnswer::Held);
        assert_eq!(RegistrationsAnswer::from_body(b"[1]").unwrap(), RegistrationsAnswer::Held);
    }

    #[test]
    fn a_body_that_is_no_array_is_refused_for_what_it_is() {
        assert!(matches!(
            RegistrationsAnswer::from_body(br#"{"error":"NotFound"}"#),
            Err(RegistrationsDefect::NotAnArray { found: JsonKind::Object })
        ));
        assert!(matches!(
            RegistrationsAnswer::from_body(br#""x""#),
            Err(RegistrationsDefect::NotAnArray { found: JsonKind::String })
        ));
        assert!(matches!(
            RegistrationsAnswer::from_body(b"<html>Sign in</html>"),
            Err(RegistrationsDefect::NotJson { .. })
        ));
    }

    #[test]
    fn a_defect_says_what_was_found() {
        assert_eq!(
            RegistrationsAnswer::from_body(b"<html>Sign in</html>").unwrap_err().to_string(),
            "the list of registrations is no JSON: expected value at line 1 column 1"
        );
        assert_eq!(
            RegistrationsAnswer::from_body(br#"{"error":"NotFound"}"#).unwrap_err().to_string(),
            "the list of registrations is a JSON object, not an array"
        );
    }
}
