//! Entities written one at a time with `POST /v2/entities`.

use crate::{
    harness_error::HarnessError,
    load::{Destination, Loader},
    ngsi_entity::PlacedEntity,
    request_expectation::HttpMethod,
    stack_client::StackRequest,
    step::{EntitiesStep, EntityOptions},
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Writes each entity of the step's dataset, in its own service path, with the step's option.
pub(super) fn post_each(loader: &Loader<'_>, step: &EntitiesStep) -> Result<(), HarnessError> {
    let entities = loader.listed(&step.from, "an `entities` step")?;
    let destination = Destination::orion(step.tenant.resolve(loader.tenant, loader.placeholders)?);
    post_placed(loader, &entities, &destination, step.options)
}

/// Writes each of `entities` to `destination`, in the destination's service path when it names one
/// and in the entity's own otherwise.
pub(super) fn post_placed(loader: &Loader<'_>, entities: &[PlacedEntity], destination: &Destination, options: EntityOptions) -> Result<(), HarnessError> {
    for placed in entities {
        let tenancy = destination.tenancy(placed.service_path.as_ref());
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
            service: destination.service,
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
