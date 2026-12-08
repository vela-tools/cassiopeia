//! The ids a run wrote, compared with the entities the broker holds, for reads too large to keep as a
//! snapshot.

use crate::{
    harness_error::HarnessError,
    mismatch::Mismatch,
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{StackClient, StackRequest, Tenancy},
    tenant::Tenant,
    trial_failure::TrialCause,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The most entities one page of the broker holds.
const PAGE: usize = 1000;

/// The prefix of an NGSI-LD id, which an NGSI-v2 id already in that namespace keeps.
const NAMESPACE: &str = "urn:ngsi-ld:";

/// Which entities the ids a run wrote must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum IdsExpectation {
    /// Every entity of the trial's tenant, in every service path, each written once.
    EveryEntity,
}

/// Checks that the entities of the files a run wrote are those the broker holds in `tenant`, each once.
///
/// An entity's id is written as the suite's mappings write it: kept when it is in the NGSI-LD
/// namespace, `urn:ngsi-ld:<type>:<id>` otherwise.
pub(crate) fn check_ids(client: &StackClient, tenant: &Tenant, files: &Map<String, Value>) -> Result<(), TrialCause> {
    let mut written = BTreeSet::new();
    for id in files
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|entity| entity.get("id")?.as_str())
    {
        if !written.insert(id) {
            return Err(Mismatch::IdWrittenTwice { id: id.to_owned() }.into());
        }
    }
    let held = held_ids(client, tenant)?;
    let missing: Vec<&str> = held.iter().map(String::as_str).filter(|id| !written.contains(id)).collect();
    let more: Vec<&str> = written.iter().copied().filter(|id| !held.contains(*id)).collect();
    if missing.is_empty() && more.is_empty() {
        return Ok(());
    }
    Err(Mismatch::IdsDiffer {
        written: written.len(),
        held: held.len(),
        missing: first_few(&missing),
        more: first_few(&more),
    }
    .into())
}

/// The NGSI-LD ids of every entity the broker holds in `tenant`, read page by page, ordered by id and
/// type so no page repeats or skips one.
fn held_ids(client: &StackClient, tenant: &Tenant) -> Result<BTreeSet<String>, HarnessError> {
    let tenancy = Tenancy {
        // The headers of a request own their values, and a tenant is a few bytes.
        tenant: Some(tenant.clone()),
        service_path: None,
    };
    let mut held = BTreeSet::new();
    for offset in (0_usize..).step_by(PAGE) {
        let path = format!("/v2/entities?attrs=dateCreated&orderBy=id,type&limit={PAGE}&offset={offset}");
        let request = StackRequest::<Value> {
            service: Service::Orion,
            method: HttpMethod::Get,
            path: &path,
            tenancy: &tenancy,
            headers: &BTreeMap::new(),
            body: None,
        };
        let answer = client.send(&request)?.successful("reading the ids the broker holds")?;
        let page = answer.json()?;
        let entities = page.as_array().map(Vec::as_slice).unwrap_or_default();
        for entity in entities {
            let key = entity.get("id").and_then(Value::as_str).zip(entity.get("type").and_then(Value::as_str));
            let (id, entity_type) = key.ok_or_else(|| HarnessError::EntityKey {
                // The failure outlives the answer it names.
                url: answer.url.clone(),
            })?;
            held.insert(ngsi_ld_id(id, entity_type));
        }
        if entities.len() < PAGE {
            break;
        }
    }
    Ok(held)
}

/// The NGSI-LD id the suite's mappings write for the NGSI-v2 entity `id` of `entity_type`.
fn ngsi_ld_id(id: &str, entity_type: &str) -> String {
    if id.starts_with(NAMESPACE) {
        id.to_owned()
    } else {
        format!("{NAMESPACE}{entity_type}:{id}")
    }
}

/// The first few of `ids`, joined, for a mismatch.
fn first_few(ids: &[&str]) -> String {
    let shown: Vec<&str> = ids.iter().copied().take(5).collect();
    match ids.len() {
        0 => "none".to_owned(),
        count if count > shown.len() => format!("{} and {} more", shown.join(", "), count - shown.len()),
        _ => shown.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use crate::broker_ids::{IdsExpectation, first_few, ngsi_ld_id};
    use pretty_assertions::assert_eq;

    #[test]
    fn an_id_outside_the_namespace_is_prefixed_with_its_type() {
        assert_eq!(ngsi_ld_id("v-0001", "Vehicle"), "urn:ngsi-ld:Vehicle:v-0001");
        assert_eq!(ngsi_ld_id("urn:ngsi-ld:Device:d-18", "Device"), "urn:ngsi-ld:Device:d-18");
    }

    #[test]
    fn a_mismatch_names_the_first_five_ids() {
        assert_eq!(first_few(&[]), "none");
        assert_eq!(first_few(&["a", "b", "c", "d", "e", "f", "g"]), "a, b, c, d, e and 2 more");
    }

    #[test]
    fn the_ids_of_every_entity_are_written_in_kebab_case() {
        assert_eq!(
            serde_json5::from_str::<IdsExpectation>(r#""every-entity""#).unwrap(),
            IdsExpectation::EveryEntity
        );
    }
}
