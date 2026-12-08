//! Entities written with `POST /v2/op/update`.
//!
//! A batch carries one `Fiware-ServicePath`, so the entities of a dataset that spans several service
//! paths are written in one batch per path, in the order each path first appears.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    ngsi_entity::{NgsiEntity, PlacedEntity, ServicePath},
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{StackRequest, Tenancy},
    step::{BatchAction, BatchStep},
    tenant::Tenant,
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, num::NonZeroUsize};

/// The body of a batch update.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchBody<'b> {
    action_type: BatchAction,
    entities: Vec<&'b Map<String, Value>>,
}

/// Writes the step's dataset with its action, one batch per service path.
pub(super) fn post_by_path(loader: &Loader<'_>, step: &BatchStep) -> Result<(), HarnessError> {
    let entities = loader.listed(&step.from, "a `batch` step")?;
    let tenant = step.tenant.resolve(loader.tenant, loader.placeholders)?;
    for (service_path, group) in by_path(&entities) {
        post_batch(loader, step.action, &group, tenant.as_ref(), service_path)?;
    }
    Ok(())
}

/// Appends generated entities in batches of `batch_size`, in `service_path` when one is given and in
/// the generator's own otherwise.
pub(super) fn append_generated(
    loader: &Loader<'_>,
    entities: &[PlacedEntity],
    batch_size: NonZeroUsize,
    tenant: Option<&Tenant>,
    service_path: Option<&ServicePath>,
) -> Result<(), HarnessError> {
    for chunk in entities.chunks(batch_size.get()) {
        let path = service_path.or_else(|| chunk.first().and_then(|placed| placed.service_path.as_ref()));
        let group: Vec<&NgsiEntity> = chunk.iter().map(|placed| &placed.entity).collect();
        post_batch(loader, BatchAction::Append, &group, tenant, path)?;
    }
    Ok(())
}

/// The entities grouped by service path, each group in the dataset's order.
fn by_path(entities: &[PlacedEntity]) -> Vec<(Option<&ServicePath>, Vec<&NgsiEntity>)> {
    entities
        .iter()
        .fold(Vec::new(), |mut groups: Vec<(Option<&ServicePath>, Vec<&NgsiEntity>)>, placed| {
            let path = placed.service_path.as_ref();
            match groups.iter_mut().find(|(group_path, _)| *group_path == path) {
                Some((_, group)) => group.push(&placed.entity),
                None => groups.push((path, vec![&placed.entity])),
            }
            groups
        })
}

/// Sends one batch.
fn post_batch(
    loader: &Loader<'_>,
    action: BatchAction,
    entities: &[&NgsiEntity],
    tenant: Option<&Tenant>,
    service_path: Option<&ServicePath>,
) -> Result<(), HarnessError> {
    let body = BatchBody {
        action_type: action,
        entities: entities.iter().map(|entity| entity.members()).collect(),
    };
    let tenancy = Tenancy {
        // The headers of a request own their values, and a tenant and a path are a few bytes.
        tenant: tenant.cloned(),
        service_path: service_path.cloned(),
    };
    let request = StackRequest {
        service: Service::Orion,
        method: HttpMethod::Post,
        path: "/v2/op/update",
        tenancy: &tenancy,
        headers: &BTreeMap::new(),
        body: Some(&body),
    };
    loader
        .client
        .send(&request)?
        .successful(&format!("writing a batch of {} entities", entities.len()))?;
    Ok(())
}
