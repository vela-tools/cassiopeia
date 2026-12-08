//! Entities written with `NGSIv1`, `POST /v1/updateContext` with `APPEND`, as older producers write.
//!
//! An `NGSIv1` update answers `200` even when it fails, with an error in its body, so the harness reads
//! the body: every context response must carry the status code `200`.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    ngsi_entity::{NgsiEntity, ServicePath},
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{StackRequest, Tenancy},
    step::Ngsiv1Step,
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The body of an `NGSIv1` update.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateContext {
    context_elements: Vec<ContextElement>,
    update_action: &'static str,
}

/// An entity as `NGSIv1` writes it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ContextElement {
    id: String,
    #[serde(rename = "type")]
    entity_type: String,
    is_pattern: &'static str,
    attributes: Vec<ContextAttribute>,
}

/// An attribute, or a metadata, as `NGSIv1` writes it.
#[derive(Debug, Serialize)]
struct ContextAttribute {
    name: String,
    #[serde(rename = "type")]
    attribute_type: Value,
    value: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    metadatas: Vec<ContextAttribute>,
}

/// Writes the step's dataset with `NGSIv1`, one update per service path.
pub(super) fn append_by_path(loader: &Loader<'_>, step: &Ngsiv1Step) -> Result<(), HarnessError> {
    let entities = loader.listed(&step.from, "an `ngsiv1` step")?;
    let mut paths: Vec<Option<&ServicePath>> = Vec::new();
    for placed in &entities {
        if !paths.contains(&placed.service_path.as_ref()) {
            paths.push(placed.service_path.as_ref());
        }
    }
    for service_path in paths {
        let elements = entities
            .iter()
            .filter(|placed| placed.service_path.as_ref() == service_path)
            .map(|placed| context_element(&placed.entity))
            .collect();
        let body = UpdateContext {
            context_elements: elements,
            update_action: "APPEND",
        };
        let tenancy: Tenancy = loader.tenancy(&step.tenant, service_path)?;
        let request = StackRequest {
            service: Service::Orion,
            method: HttpMethod::Post,
            path: "/v1/updateContext",
            tenancy: &tenancy,
            headers: &BTreeMap::new(),
            body: Some(&body),
        };
        let answer = loader.client.send(&request)?.successful("an NGSIv1 update")?;
        let refused = answer.json()?.get("contextResponses").and_then(Value::as_array).is_none_or(|responses| {
            responses
                .iter()
                .any(|response| response.pointer("/statusCode/code").and_then(Value::as_str) != Some("200"))
        });
        if refused {
            return Err(HarnessError::Refused {
                what: "an NGSIv1 update".to_owned(),
                url: answer.url,
                status: answer.status,
                body: answer.body,
            });
        }
    }
    Ok(())
}

/// An entity as `NGSIv1` writes it: each attribute with its type, value and metadata.
fn context_element(entity: &NgsiEntity) -> ContextElement {
    ContextElement {
        id: entity.id().to_owned(),
        entity_type: entity.entity_type().to_owned(),
        is_pattern: "false",
        attributes: entity
            .attributes()
            .into_iter()
            .map(|(name, attribute)| {
                let metadatas = attribute
                    .get("metadata")
                    .and_then(Value::as_object)
                    .map(|metadata| metadata.iter().map(|(name, metadata)| context_attribute(name, metadata, Vec::new())).collect())
                    .unwrap_or_default();
                context_attribute(&name, &attribute, metadatas)
            })
            .collect(),
    }
}

/// One attribute, or one metadata, as `NGSIv1` writes it.
fn context_attribute(name: &str, member: &Value, metadatas: Vec<ContextAttribute>) -> ContextAttribute {
    // The body owns its values, and `NGSIv1` needs them in another shape than the dataset holds them.
    let field = |key: &str| {
        member
            .as_object()
            .and_then(|object: &Map<String, Value>| object.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    ContextAttribute {
        name: name.to_owned(),
        attribute_type: field("type"),
        value: field("value"),
        metadatas,
    }
}
