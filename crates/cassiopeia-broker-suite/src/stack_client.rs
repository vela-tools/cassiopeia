//! Requests from the harness to the services of a stack.

use crate::{harness_error::HarnessError, ngsi_entity::ServicePath, request_expectation::HttpMethod, service::Service, tenant::Tenant};
use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// The tenancy headers a request carries.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tenancy {
    /// The tenant, sent as `Fiware-Service`; the broker's default tenant when `None`.
    pub(crate) tenant: Option<Tenant>,
    /// The service path, sent as `Fiware-ServicePath` when there is one.
    pub(crate) service_path: Option<ServicePath>,
}

/// A request to a service of the stack, with a JSON body of type `B`.
#[derive(Debug, Clone)]
pub(crate) struct StackRequest<'r, B: Serialize> {
    /// The service asked.
    pub(crate) service: Service,
    /// The method.
    pub(crate) method: HttpMethod,
    /// The path and query.
    pub(crate) path: &'r str,
    /// The tenancy headers.
    pub(crate) tenancy: &'r Tenancy,
    /// Other headers.
    pub(crate) headers: &'r BTreeMap<String, String>,
    /// The JSON body.
    pub(crate) body: Option<&'r B>,
}

/// The answer to a request.
#[derive(Debug, Clone)]
pub(crate) struct Answer {
    /// The URL asked, for messages.
    pub(crate) url: String,
    /// The status.
    pub(crate) status: u16,
    /// The body, as text.
    pub(crate) body: String,
}

impl Answer {
    /// The answer, when its status is a success; an error naming `what` was asked otherwise.
    pub(crate) fn successful(self, what: &str) -> Result<Answer, HarnessError> {
        if (200..300).contains(&self.status) {
            Ok(self)
        } else {
            Err(HarnessError::Refused {
                what: what.to_owned(),
                url: self.url,
                status: self.status,
                body: self.body,
            })
        }
    }

    /// The body as JSON.
    pub(crate) fn json(&self) -> Result<Value, HarnessError> {
        // The failure outlives the answer it names.
        serde_json::from_str(&self.body).map_err(|source| HarnessError::AnswerJson { url: self.url.clone(), source })
    }

    /// The items of a body that is a JSON array, such as one page of entities; none for any other
    /// JSON.
    pub(crate) fn json_items(&self) -> Result<Vec<Value>, HarnessError> {
        match self.json()? {
            Value::Array(items) => Ok(items),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => Ok(Vec::new()),
        }
    }
}

/// The harness's HTTP client.
#[derive(Debug, Clone)]
pub(crate) struct StackClient {
    client: Client,
}

impl StackClient {
    /// A client for one trial.
    pub(crate) fn new() -> Result<StackClient, HarnessError> {
        Client::builder()
            .build()
            .map(|client| StackClient { client })
            .map_err(|source| HarnessError::Client { source })
    }

    /// Asks `service` the request that answers once it is up, and reads its answer, whatever its
    /// status.
    pub(crate) fn health(&self, service: Service) -> Result<Answer, HarnessError> {
        self.send::<Value>(&StackRequest {
            service,
            method: HttpMethod::Get,
            path: service.health_path(),
            tenancy: &Tenancy::default(),
            headers: &BTreeMap::new(),
            body: None,
        })
    }

    /// Sends `request` and reads its answer, whatever its status.
    pub(crate) fn send<B: Serialize>(&self, request: &StackRequest<'_, B>) -> Result<Answer, HarnessError> {
        let url = format!("{}{}", request.service.origin(), request.path);
        let mut builder = self.client.request(request.method.method(), &url);
        if let Some(tenant) = &request.tenancy.tenant {
            builder = builder.header("Fiware-Service", tenant.as_ref());
        }
        if let Some(service_path) = &request.tenancy.service_path {
            builder = builder.header("Fiware-ServicePath", service_path.as_ref());
        }
        for (name, value) in request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.json(body);
        }
        // A failure owns the URL, which the answer keeps too.
        let response = builder.send().map_err(|source| HarnessError::Http { url: url.clone(), source })?;
        let status = response.status().as_u16();
        let body = response.text().map_err(|source| HarnessError::Http { url: url.clone(), source })?;
        Ok(Answer { url, status, body })
    }
}
