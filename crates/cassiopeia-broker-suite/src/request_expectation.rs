//! What a run expects of the requests the recorder journalled and the provider received.

use crate::{scenario_id::ScenarioId, snapshot_check::SnapshotName, span::Span};
use lazy_regex::{Regex, regex::Error};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::fmt;

/// A request method a step sends or a journal records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, strum::Display)]
#[serde(rename_all = "UPPERCASE")]
#[strum(serialize_all = "UPPERCASE")]
pub(crate) enum HttpMethod {
    /// `GET`.
    Get,
    /// `POST`.
    Post,
    /// `PUT`.
    Put,
    /// `PATCH`.
    Patch,
    /// `DELETE`.
    Delete,
}

impl HttpMethod {
    /// The method as the HTTP client sends it.
    pub(crate) const fn method(self) -> Method {
        match self {
            HttpMethod::Get => Method::GET,
            HttpMethod::Post => Method::POST,
            HttpMethod::Put => Method::PUT,
            HttpMethod::Patch => Method::PATCH,
            HttpMethod::Delete => Method::DELETE,
        }
    }
}

/// A regular expression a request's path and query must match, as the recorder journalled them: no
/// instant is replaced, so a scenario that stores its times itself can name the instants a read seeks
/// from.
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct UrlPattern(Regex);

impl UrlPattern {
    /// Whether `url` matches.
    pub(crate) fn matches(&self, url: &str) -> bool {
        self.0.is_match(url)
    }
}

impl PartialEq for UrlPattern {
    // A compiled expression has no equality of its own; two patterns are equal when written alike.
    fn eq(&self, other: &UrlPattern) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

impl fmt::Display for UrlPattern {
    // The pattern is shown as written, which `Regex` has no `Display` for.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0.as_str())
    }
}

impl TryFrom<String> for UrlPattern {
    type Error = Error;

    fn try_from(text: String) -> Result<UrlPattern, Error> {
        Regex::new(&text).map(UrlPattern)
    }
}

/// One request a run expects in the journal.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RequestMatch {
    /// The method.
    pub(crate) method: HttpMethod,
    /// What the path and query match.
    pub(crate) url: UrlPattern,
    /// The status the request was answered with.
    pub(crate) status: u16,
}

/// What a run expects of the requests the recorder journalled for the trial's tenant.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum RequestsExpectation {
    /// The journal, normalised, equals the scenario's snapshot of this name.
    Snapshot(SnapshotName),
    /// The journal, normalised, equals the `requests` snapshot of another scenario on the same stack.
    SameAs(ScenarioId),
    /// The journal holds exactly these requests, in order.
    Exactly(Vec<RequestMatch>),
    /// The journal ends with these requests, in order.
    EndsWith(Vec<RequestMatch>),
    /// No journalled request matches this pattern.
    Excludes(UrlPattern),
    /// At least one journalled request matches this pattern.
    Includes(UrlPattern),
    /// Every journalled request after the first was received at least this long after the one
    /// before it.
    Apart(Span),
    /// The second journalled request was received at least this long after the first, as a request
    /// asked again after an answer that names when to come back.
    SecondAfter(Span),
}

/// How many requests the provider must have received for the trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CountExpectation {
    /// Exactly this many.
    Exactly(u64),
    /// This many or more.
    AtLeast(u64),
}

impl CountExpectation {
    /// Whether `count` meets the expectation.
    pub(crate) const fn admits(self, count: u64) -> bool {
        match self {
            CountExpectation::Exactly(expected) => count == expected,
            CountExpectation::AtLeast(least) => count >= least,
        }
    }
}

impl fmt::Display for CountExpectation {
    // Written as a sentence fragment for a mismatch, which a derive cannot word.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CountExpectation::Exactly(count) => write!(formatter, "exactly {count}"),
            CountExpectation::AtLeast(count) => write!(formatter, "at least {count}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::request_expectation::{CountExpectation, RequestsExpectation};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_list_of_requests_is_read_with_patterns_and_statuses() {
        let expectation: RequestsExpectation = serde_json5::from_str(
            r#"{ exactly: [
                { method: "GET", url: "^/v2/entities\\?.*options=skipForwarding$", status: 400 },
                { method: "GET", url: "^/v2/registrations\\?limit=1$", status: 400 },
            ] }"#,
        )
        .unwrap();

        let RequestsExpectation::Exactly(requests) = expectation else {
            panic!("a list")
        };
        assert!(requests[0].url.matches("/v2/entities?type=Device&limit=1000&options=skipForwarding"));
        assert!(!requests[1].url.matches("/v2/registrations?limit=10"));
    }

    #[test]
    fn a_request_the_journal_must_hold_is_named_by_its_instants_as_sent() {
        let expectation: RequestsExpectation = serde_json5::from_str(r#"{ includes: "q=dateModified%3E%3D2026-01-01T09(:|%3A)59(:|%3A)00Z" }"#).unwrap();

        let RequestsExpectation::Includes(pattern) = expectation else {
            panic!("a pattern")
        };
        assert!(pattern.matches("/v2/entities?type=Vehicle&q=dateModified%3E%3D2026-01-01T09:59:00Z%3BdateModified%3C2026-12-09T10:00:00Z"));
    }

    #[test]
    fn a_count_is_met_exactly_or_from_a_least() {
        assert!(CountExpectation::Exactly(0).admits(0));
        assert!(!CountExpectation::Exactly(0).admits(1));
        assert!(CountExpectation::AtLeast(1).admits(3));
        assert_eq!(CountExpectation::AtLeast(1).to_string(), "at least 1");
    }
}
