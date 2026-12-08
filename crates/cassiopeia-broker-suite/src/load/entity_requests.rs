//! Entities written one at a time with `POST /v2/entities`.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    ngsi_entity::{PlacedEntity, ServicePath},
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{StackRequest, Tenancy},
    step::{EntitiesStep, EntityOptions},
    tenant::Tenant,
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Writes each entity of the step's dataset, in its own service path, with the step's option.
pub(super) fn post_each(loader: &Loader<'_>, step: &EntitiesStep) -> Result<(), HarnessError> {
    let entities = loader.listed(&step.from, "an `entities` step")?;
    let tenant = step.tenant.resolve(loader.tenant, loader.placeholders)?;
    post_placed(loader, &entities, tenant.as_ref(), None, step.options)
}

/// Writes each of `entities` into `tenant`, in `service_path` when one is given and in the entity's
/// own otherwise.
pub(super) fn post_placed(
    loader: &Loader<'_>,
    entities: &[PlacedEntity],
    tenant: Option<&Tenant>,
    service_path: Option<&ServicePath>,
    options: EntityOptions,
) -> Result<(), HarnessError> {
    for placed in entities {
        let tenancy = Tenancy {
            // The headers of a request own their values, and a tenant and a path are a few bytes.
            tenant: tenant.cloned(),
            service_path: service_path.or(placed.service_path.as_ref()).cloned(),
        };
        let key_values;
        let (path, body): (&str, &Map<String, Value>) = match options {
            EntityOptions::Normalized => ("/v2/entities", placed.entity.members()),
            EntityOptions::Upsert => ("/v2/entities?options=upsert", placed.entity.members()),
            EntityOptions::KeyValues => {
                key_values = placed.entity.key_values();
                ("/v2/entities?options=keyValues", &key_values)
            }
        };
        let request = StackRequest {
            service: Service::Orion,
            method: HttpMethod::Post,
            path,
            tenancy: &tenancy,
            headers: &BTreeMap::new(),
            body: Some(body),
        };
        loader
            .client
            .send(&request)?
            .successful(&format!("writing the entity `{}`", placed.entity.id()))?;
    }
    Ok(())
}
