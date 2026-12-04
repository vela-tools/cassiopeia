use serde::Deserialize;

/// The description a broker answers a request with when the request names an `options` value it
/// does not know. A broker older than Orion 3.1.0 answers `options=skipForwarding` with it.
const UNKNOWN_OPTION: &str = "Invalid value for URI param /options/";

/// The body a broker answers a refused request with: `{"error": "BadRequest", "description": "..."}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ErrorAnswer {
    /// Why the broker refused the request.
    description: String,
}

impl ErrorAnswer {
    /// The answer `body` holds, or `None` for a body that is no broker's error answer.
    #[must_use]
    pub fn read(body: &[u8]) -> Option<ErrorAnswer> {
        serde_json::from_slice(body).ok()
    }

    /// Whether the broker refused the request because it does not know an `options` value the
    /// request named.
    #[must_use]
    pub fn refuses_an_option(&self) -> bool {
        self.description == UNKNOWN_OPTION
    }
}

#[cfg(test)]
mod tests {
    use crate::request::error_answer::ErrorAnswer;

    #[test]
    fn an_unknown_option_is_told_from_any_other_refusal() {
        let unknown = ErrorAnswer::read(br#"{"error":"BadRequest","description":"Invalid value for URI param /options/"}"#).unwrap();
        let other = ErrorAnswer::read(br#"{"error":"BadRequest","description":"bad request"}"#).unwrap();

        assert!(unknown.refuses_an_option());
        assert!(!other.refuses_an_option());
    }

    #[test]
    fn a_body_that_is_no_error_answer_is_none() {
        for body in [&b"<html>Bad Request</html>"[..], b"[]", br#"{"error":"BadRequest"}"#] {
            assert_eq!(ErrorAnswer::read(body), None);
        }
    }
}
