//! `WireMock`'s admin API, which the recorder and the provider both answer.

use crate::{
    harness_error::HarnessError,
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{Answer, StackClient, StackRequest, Tenancy},
    tenant::Tenant,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// One request `WireMock` served, as its journal keeps it.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ServeEvent {
    /// The request.
    pub(crate) request: LoggedRequest,
    /// The answer, absent while `WireMock` has not answered yet.
    #[serde(default)]
    pub(crate) response: Option<LoggedResponse>,
}

/// A request as `WireMock`'s journal keeps it.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct LoggedRequest {
    /// The path and query, as received.
    pub(crate) url: String,
    /// The method, as received.
    pub(crate) method: String,
    /// When it was received, in milliseconds since the epoch.
    #[serde(rename = "loggedDate")]
    pub(crate) logged_date: u64,
    /// The headers, each a text, or a list of texts when it was sent more than once.
    #[serde(default)]
    pub(crate) headers: Map<String, Value>,
}

impl LoggedRequest {
    /// The value of the header `name`, compared without regard to case, its values joined by `, `
    /// when it was sent more than once.
    pub(crate) fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| match value {
                // Owned, since the values of a repeated header are joined into a new text.
                Value::String(text) => text.clone(),
                Value::Array(values) => values.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => value.to_string(),
            })
    }
}

/// An answer as `WireMock`'s journal keeps it.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct LoggedResponse {
    /// The status.
    pub(crate) status: u16,
}

/// The journal of a `WireMock` service.
#[derive(Debug, Deserialize)]
struct Journal {
    requests: Vec<ServeEvent>,
}

/// The answer to a count of journalled requests.
#[derive(Debug, Deserialize)]
struct Count {
    count: u64,
}

/// Every request `service` has journalled, oldest first.
pub(crate) fn serve_events(client: &StackClient, service: Service) -> Result<Vec<ServeEvent>, HarnessError> {
    let answer = admin(client, service, HttpMethod::Get, "/__admin/requests", None)?;
    let journal: Journal = serde_json::from_str(&answer.body).map_err(|source| HarnessError::AnswerJson { url: answer.url, source })?;
    // `WireMock` lists its journal newest first.
    Ok(journal.requests.into_iter().rev().collect())
}

/// How many requests `service` has journalled that match `pattern`, a request pattern of `WireMock`'s.
pub(crate) fn count(client: &StackClient, service: Service, pattern: &Value) -> Result<u64, HarnessError> {
    let answer = admin(client, service, HttpMethod::Post, "/__admin/requests/count", Some(pattern))?;
    let count: Count = serde_json::from_str(&answer.body).map_err(|source| HarnessError::AnswerJson { url: answer.url, source })?;
    Ok(count.count)
}

/// Removes from the journal of `service` every request that matches `pattern`.
pub(crate) fn remove_requests(client: &StackClient, service: Service, pattern: &Value) -> Result<(), HarnessError> {
    admin(client, service, HttpMethod::Post, "/__admin/requests/remove", Some(pattern)).map(drop)
}

/// Sets a stub mapping on `service`, marked as the trial's so a later trial of the same scenario can
/// remove it.
pub(crate) fn add_stub(client: &StackClient, service: Service, trial: &Tenant, mut mapping: Map<String, Value>) -> Result<(), HarnessError> {
    mapping.insert("metadata".to_owned(), json!({ "trial": trial.as_ref() }));
    admin(client, service, HttpMethod::Post, "/__admin/mappings", Some(&Value::Object(mapping))).map(drop)
}

/// Removes every stub mapping of `service` that a trial of the tenant `trial` set.
pub(crate) fn remove_stubs(client: &StackClient, service: Service, trial: &Tenant) -> Result<(), HarnessError> {
    let pattern = json!({ "matchesJsonPath": { "expression": "$.trial", "equalTo": trial.as_ref() } });
    admin(client, service, HttpMethod::Post, "/__admin/mappings/remove-by-metadata", Some(&pattern)).map(drop)
}

/// Sends a request of the admin API and requires a success.
fn admin(client: &StackClient, service: Service, method: HttpMethod, path: &str, body: Option<&Value>) -> Result<Answer, HarnessError> {
    let request = StackRequest {
        service,
        method,
        path,
        tenancy: &Tenancy::default(),
        headers: &BTreeMap::new(),
        body,
    };
    client.send(&request)?.successful(&format!("the admin API of the {service}"))
}
