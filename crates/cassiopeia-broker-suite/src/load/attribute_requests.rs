//! Changes of the attributes of entities that exist, and the deletion of an entity.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{StackRequest, Tenancy},
    step::{AttributeChange, AttributesStep, DeleteStep},
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Changes the attributes of each entity of the step's dataset, in the entity's service path.
pub(super) fn change_each(loader: &Loader<'_>, step: &AttributesStep) -> Result<(), HarnessError> {
    let entities = loader.listed(&step.from, "an `attributes` step")?;
    for placed in &entities {
        let tenancy = loader.tenancy(&step.tenant, placed.service_path.as_ref())?;
        let entity = &placed.entity;
        let own = entity.attributes();
        let (method, path, body): (HttpMethod, String, Option<&Map<String, Value>>) = match &step.change {
            AttributeChange::Patch => (HttpMethod::Patch, attrs_path(entity.id(), entity.entity_type()), Some(&own)),
            AttributeChange::Put => (HttpMethod::Put, attrs_path(entity.id(), entity.entity_type()), Some(&own)),
            AttributeChange::Post(attributes) => (HttpMethod::Post, attrs_path(entity.id(), entity.entity_type()), Some(attributes)),
            AttributeChange::Delete(name) => (
                HttpMethod::Delete,
                format!("/v2/entities/{}/attrs/{name}?type={}", entity.id(), entity.entity_type()),
                None,
            ),
        };
        let request = StackRequest {
            service: Service::Orion,
            method,
            path: &path,
            tenancy: &tenancy,
            headers: &BTreeMap::new(),
            body,
        };
        loader
            .client
            .send(&request)?
            .successful(&format!("changing the attributes of `{}`", entity.id()))?;
    }
    Ok(())
}

/// Deletes the step's entity.
pub(super) fn delete_entity(loader: &Loader<'_>, step: &DeleteStep) -> Result<(), HarnessError> {
    let tenancy: Tenancy = loader.tenancy(&step.tenant, step.service_path.as_ref())?;
    let path = format!("/v2/entities/{}?type={}", step.id, step.entity_type);
    let request = StackRequest::<Value> {
        service: Service::Orion,
        method: HttpMethod::Delete,
        path: &path,
        tenancy: &tenancy,
        headers: &BTreeMap::new(),
        body: None,
    };
    loader.client.send(&request)?.successful(&format!("deleting `{}`", step.id))?;
    Ok(())
}

/// The path of the attributes of the entity `id` of `entity_type`.
fn attrs_path(id: &str, entity_type: &str) -> String {
    format!("/v2/entities/{id}/attrs?type={entity_type}")
}
