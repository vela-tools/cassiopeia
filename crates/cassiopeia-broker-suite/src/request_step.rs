//! A request a scenario sends to a service of the stack, and the answer it must get.

use crate::{ngsi_entity::ServicePath, request_expectation::HttpMethod, service::Service, span::Span, tenant::TenantChoice};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

/// A request to a service of the stack and the answer it must get.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RequestStep {
    /// The service asked.
    #[serde(default = "orion")]
    pub(crate) target: Service,
    /// The method.
    pub(crate) method: HttpMethod,
    /// The path and query, with placeholders.
    pub(crate) path: String,
    /// Headers sent beside the tenancy headers.
    #[serde(default)]
    pub(crate) headers: BTreeMap<String, String>,
    /// The JSON body.
    #[serde(default)]
    pub(crate) body: Option<Value>,
    /// The service path sent.
    #[serde(default)]
    pub(crate) service_path: Option<ServicePath>,
    /// The tenant sent.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
    /// The status the answer must have.
    pub(crate) status: u16,
    /// The ids of the entities the answer, a JSON array of entities, must hold.
    #[serde(default)]
    pub(crate) holds: Option<AnswerIds>,
    /// How long the broker may take to answer as expected, for a change it makes on its own, such as
    /// an expired entity it deletes: the request is sent again until its answer has the status and
    /// holds the entities named, or the span has passed. Sent once when `None`.
    #[serde(default)]
    pub(crate) within: Option<Span>,
}

/// The service a request goes to when it names none.
const fn orion() -> Service {
    Service::Orion
}

/// The ids of the entities an answer must hold.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AnswerIds {
    /// These, and any others.
    AtLeast(BTreeSet<String>),
    /// These, and no other.
    Exactly(BTreeSet<String>),
}

impl AnswerIds {
    /// Whether an answer holding the entities `found` meets the expectation.
    pub(crate) fn admits(&self, found: &BTreeSet<&str>) -> bool {
        match self {
            AnswerIds::AtLeast(expected) => expected.iter().all(|id| found.contains(id.as_str())),
            AnswerIds::Exactly(expected) => expected.len() == found.len() && expected.iter().all(|id| found.contains(id.as_str())),
        }
    }
}

impl fmt::Display for AnswerIds {
    // Written as a sentence fragment for a mismatch, which a derive cannot word.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (quantity, ids) = match self {
            AnswerIds::AtLeast(ids) => ("at least", ids),
            AnswerIds::Exactly(ids) => ("exactly", ids),
        };
        write!(formatter, "{quantity} [{}]", ids.iter().map(String::as_str).collect::<Vec<_>>().join(", "))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        request_step::{AnswerIds, RequestStep},
        span::Span,
    };
    use pretty_assertions::assert_eq;
    use std::{collections::BTreeSet, time::Duration};

    #[test]
    fn an_answer_holds_at_least_or_exactly_the_ids_named() {
        let step: RequestStep = serde_json5::from_str(r#"{ method: "GET", path: "/v2/entities", status: 200, holds: { exactly: ["p-a", "p-b"] } }"#).unwrap();
        let holds = step.holds.unwrap();

        assert!(holds.admits(&BTreeSet::from(["p-a", "p-b"])));
        assert!(!holds.admits(&BTreeSet::from(["p-a", "p-b", "p-c"])));
        assert!(AnswerIds::AtLeast(BTreeSet::from(["p-a".to_owned()])).admits(&BTreeSet::from(["p-a", "p-c"])));
        assert_eq!(holds.to_string(), "exactly [p-a, p-b]");
    }

    #[test]
    fn a_request_is_sent_once_unless_it_names_a_span_to_answer_within() {
        let once: RequestStep = serde_json5::from_str(r#"{ method: "GET", path: "/v2/entities", status: 200 }"#).unwrap();
        let within: RequestStep = serde_json5::from_str(r#"{ method: "GET", path: "/v2/entities", status: 200, within: "30s" }"#).unwrap();

        assert_eq!(once.within, None);
        assert_eq!(within.within.map(Span::duration), Some(Duration::from_secs(30)));
    }
}
