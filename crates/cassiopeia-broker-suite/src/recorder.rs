//! The requests the recorder journalled for a trial.

use crate::{
    harness_error::HarnessError,
    normalisation::Normalisation,
    service::Service,
    stack_client::StackClient,
    tenant::Tenant,
    wiremock::{ServeEvent, serve_events},
};
use serde::Serialize;
use std::{collections::BTreeMap, fmt};

/// The headers a journalled request is compared by, beside its method, path and query: the tenancy
/// headers, and the token a scenario sends to a broker behind a proxy.
const RECORDED_HEADERS: [&str; 3] = ["Fiware-Service", "Fiware-ServicePath", "X-Auth-Token"];

/// A journalled request, normalised, as a scenario compares it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RecordedRequest {
    /// The method.
    pub(crate) method: String,
    /// The path and query.
    pub(crate) url: String,
    /// The status it was answered with, absent when it was not answered.
    pub(crate) status: Option<u16>,
    /// The tenancy headers it carried.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) headers: BTreeMap<String, String>,
}

impl fmt::Display for RecordedRequest {
    // One line of a mismatch, which no derive words.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = self.status.map_or_else(|| "unanswered".to_owned(), |status| status.to_string());
        write!(formatter, "{} {} {status}", self.method, self.url)?;
        self.headers.iter().try_for_each(|(name, value)| write!(formatter, " {name}: {value}"))
    }
}

/// The requests the recorder journalled for `tenant`, oldest first: those whose `Fiware-Service`
/// starts with the tenant's name, so a tenant built from it, such as `{tenant}x`, is the trial's too,
/// or, for the broker's default tenant, those without one.
pub(crate) fn journalled(client: &StackClient, tenant: Option<&Tenant>) -> Result<Vec<ServeEvent>, HarnessError> {
    let events = serve_events(client, Service::Recorder)?;
    Ok(events
        .into_iter()
        .filter(|event| {
            let service = event.request.header("Fiware-Service");
            match tenant {
                Some(tenant) => service.is_some_and(|service| service.starts_with(tenant.as_ref())),
                None => service.is_none(),
            }
        })
        .collect())
}

/// The requests the recorder journalled for `tenant`, normalised, as a snapshot compares them.
pub(crate) fn recorded_requests(client: &StackClient, tenant: Option<&Tenant>, normalisation: &Normalisation) -> Result<Vec<RecordedRequest>, HarnessError> {
    Ok(journalled(client, tenant)?
        .into_iter()
        .map(|event| recorded(event, |url| normalisation.url(url), |text| normalisation.text(text)))
        .collect())
}

/// The requests the recorder journalled for `tenant`, as received, as a pattern matches them: a
/// scenario that stores its times itself can name the instants a read seeks from.
pub(crate) fn journalled_requests(client: &StackClient, tenant: Option<&Tenant>) -> Result<Vec<RecordedRequest>, HarnessError> {
    Ok(journalled(client, tenant)?
        .into_iter()
        .map(|event| recorded(event, str::to_owned, str::to_owned))
        .collect())
}

/// One journalled request, its path and query passed through `url` and its headers through `text`.
fn recorded(ServeEvent { request, response }: ServeEvent, url: impl Fn(&str) -> String, text: impl Fn(&str) -> String) -> RecordedRequest {
    let headers = RECORDED_HEADERS
        .iter()
        .filter_map(|&name| request.header(name).map(|value| (name.to_owned(), text(&value))))
        .collect();
    RecordedRequest {
        url: url(&request.url),
        method: request.method,
        status: response.map(|response| response.status),
        headers,
    }
}
