//! A span of time a scenario writes as text, such as `200ms` or `2s`.

use serde::Deserialize;
use std::time::Duration;

/// A span of time, written as `humantime` reads it, such as `200ms`, `2s` or `1m`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct Span(Duration);

impl Span {
    /// The span as a duration.
    pub(crate) const fn duration(self) -> Duration {
        self.0
    }
}

impl TryFrom<String> for Span {
    type Error = humantime::DurationError;

    fn try_from(text: String) -> Result<Span, humantime::DurationError> {
        humantime::parse_duration(&text).map(Span)
    }
}

#[cfg(test)]
mod tests {
    use crate::span::Span;
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    #[test]
    fn a_span_is_read_as_humantime_reads_it() {
        assert_eq!(Span::try_from("200ms".to_owned()).unwrap().duration(), Duration::from_millis(200));
        assert!(Span::try_from("soon".to_owned()).is_err());
    }
}
