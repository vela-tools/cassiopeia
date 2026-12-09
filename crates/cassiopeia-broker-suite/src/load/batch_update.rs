//! Entities written with `POST /v2/op/update`.
//!
//! A batch carries one `Fiware-ServicePath`, so the entities of a dataset that spans several service
//! paths are written in one batch per path, in the order each path first appears.

use crate::{
    broker_traits::{BrokerTraits, TraitName},
    harness_error::HarnessError,
    load::{Destination, Loader},
    ngsi_entity::{NgsiEntity, PlacedEntity, ServicePath},
    request_expectation::HttpMethod,
    stack_client::StackRequest,
    step::{BatchAction, BatchStep},
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, num::NonZeroUsize};

/// The body of a batch update.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchBody<'b> {
    action_type: SpelledAction,
    entities: Vec<&'b Map<String, Value>>,
}

/// A batch's `actionType`, spelled as the broker reads it.
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum SpelledAction {
    /// As NGSI-v2 spells it, such as `appendStrict`.
    Ngsiv2(BatchAction),
    /// As `NGSIv1` spells it, such as `APPEND_STRICT`.
    Ngsiv1(&'static str),
}

impl SpelledAction {
    /// `action` spelled as a broker with `traits` reads it.
    fn of(action: BatchAction, traits: &BrokerTraits) -> SpelledAction {
        if traits.holds(TraitName::CamelCaseActionType) {
            SpelledAction::Ngsiv2(action)
        } else {
            SpelledAction::Ngsiv1(action.into())
        }
    }
}

/// Writes the step's dataset with its action, one batch per service path.
pub(super) fn post_by_path(loader: &Loader<'_>, step: &BatchStep) -> Result<(), HarnessError> {
    let entities = loader.listed(&step.from, "a `batch` step")?;
    let destination = Destination::orion(step.tenant.resolve(loader.tenant, loader.placeholders)?);
    for (service_path, group) in by_path(&entities) {
        post_batch(loader, step.action, &group, &destination, service_path)?;
    }
    Ok(())
}

/// Appends generated entities to `destination` in batches of `batch_size`, in the destination's
/// service path when it names one and in the generator's own otherwise.
pub(super) fn append_generated(
    loader: &Loader<'_>,
    entities: &[PlacedEntity],
    batch_size: NonZeroUsize,
    destination: &Destination,
) -> Result<(), HarnessError> {
    for chunk in entities.chunks(batch_size.get()) {
        let own = chunk.first().and_then(|placed| placed.service_path.as_ref());
        let group: Vec<&NgsiEntity> = chunk.iter().map(|placed| &placed.entity).collect();
        post_batch(loader, BatchAction::Append, &group, destination, own)?;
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

/// Sends one batch to `destination`, in its service path, or in `own` when it names none.
fn post_batch(
    loader: &Loader<'_>,
    action: BatchAction,
    entities: &[&NgsiEntity],
    destination: &Destination,
    own: Option<&ServicePath>,
) -> Result<(), HarnessError> {
    let body = BatchBody {
        action_type: SpelledAction::of(action, loader.stack.traits()),
        entities: entities.iter().map(|entity| entity.members()).collect(),
    };
    let tenancy = destination.tenancy(own);
    let request = StackRequest {
        service: destination.service,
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

#[cfg(test)]
mod tests {
    use crate::{broker_traits::BrokerTraits, load::batch_update::SpelledAction, stack::MongoDbVersion, step::BatchAction};
    use pretty_assertions::assert_eq;
    use semver::Version;
    use serde_json::{json, to_value};
    use std::str::FromStr;

    #[test]
    fn append_strict_is_sent_in_the_ngsiv1_form_before_orion_1_14_0_and_in_camel_case_from_it() {
        let mongodb = MongoDbVersion::from_str("3.4").unwrap();
        let spelled = |release| {
            let traits = BrokerTraits::of(&Version::parse(release).unwrap(), mongodb);
            to_value(SpelledAction::of(BatchAction::AppendStrict, &traits)).unwrap()
        };

        assert_eq!(spelled("1.13.0"), json!("APPEND_STRICT"));
        assert_eq!(spelled("1.14.0"), json!("appendStrict"));
    }
}
