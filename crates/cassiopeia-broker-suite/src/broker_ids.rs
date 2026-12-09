//! The ids a run wrote, compared with the entities the broker holds, for reads too large to keep as a
//! snapshot.

use crate::{
    harness_error::{HarnessError, IoAction},
    mismatch::Mismatch,
    offset_pages::{PAGE, every_page},
    request_expectation::HttpMethod,
    service::Service,
    stack_client::{StackClient, StackRequest, Tenancy},
    tenant::Tenant,
    trial_failure::TrialCause,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::write,
    path::Path,
};

/// The prefix of an NGSI-LD id, which an NGSI-v2 id already in that namespace keeps.
const NAMESPACE: &str = "urn:ngsi-ld:";

/// The path of the broker's entities the ids are read from, before its offset.
///
/// Ordered as a current read orders, so the `creDate` index a scenario creates for its read serves
/// this one too: without an index, a MongoDB older than 6.0 refuses to sort large entities in memory.
const HELD_PATH: &str = "/v2/entities?attrs=dateCreated&orderBy=dateCreated,id,type";

/// Which entities the ids a run wrote must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum IdsExpectation {
    /// Every entity of the trial's tenant, in every service path, each written once.
    EveryEntity,
    /// Every entity the trial's tenant held both before the run and after it, which existed for the
    /// whole read while writers changed the broker, each written once; an entity created or deleted
    /// during the run may be written or not, but never twice.
    EveryLastingEntity,
}

/// A check of the ids a run wrote, with what it read of the broker before the run.
#[derive(Debug, Clone, Copy)]
pub(crate) enum IdsCheck<'r> {
    /// Every entity the broker holds after the run, each written once.
    EveryEntity,
    /// Every entity the broker held both `before` the run and after it, each written once.
    EveryLastingEntity {
        /// The ids the broker held before the run.
        before: &'r BTreeSet<String>,
    },
}

impl IdsCheck<'_> {
    /// Checks the entities of the files a run wrote against what the broker holds in `tenant`, and
    /// logs into `log` which entities lasted, when the check is of those.
    pub(crate) fn check(self, client: &StackClient, tenant: &Tenant, files: &Map<String, Value>, log: &Path) -> Result<(), TrialCause> {
        match self {
            IdsCheck::EveryEntity => check_ids(client, tenant, files),
            IdsCheck::EveryLastingEntity { before } => check_lasting(client, tenant, files, before, log),
        }
    }
}

/// Checks that the entities of the files a run wrote are those the broker holds in `tenant`, each once.
///
/// An entity's id is written as the suite's mappings write it: kept when it is in the NGSI-LD
/// namespace, `urn:ngsi-ld:<type>:<id>` otherwise.
fn check_ids(client: &StackClient, tenant: &Tenant, files: &Map<String, Value>) -> Result<(), TrialCause> {
    let written = written_once(files)?;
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

/// Checks that the files a run wrote hold every entity the broker held in `tenant` both `before` the
/// run and after it, and none twice, and logs into `log` which entities those were.
fn check_lasting(client: &StackClient, tenant: &Tenant, files: &Map<String, Value>, before: &BTreeSet<String>, log: &Path) -> Result<(), TrialCause> {
    let written = written_once(files)?;
    let after = held_ids(client, tenant)?;
    let lasting: Vec<&str> = before.iter().map(String::as_str).filter(|id| after.contains(*id)).collect();
    let text = format!(
        "held before the run: {}\nheld after it: {}\nheld throughout: {}\nwritten: {}\n\n{}\n",
        before.len(),
        after.len(),
        lasting.len(),
        written.len(),
        lasting.join("\n")
    );
    write(log, text).map_err(|source| HarnessError::Io {
        action: IoAction::Write,
        path: log.to_path_buf(),
        source,
    })?;
    let missing: Vec<&str> = lasting.iter().copied().filter(|id| !written.contains(id)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(Mismatch::LastingIdsMissing {
        lasting: lasting.len(),
        written: written.len(),
        missing: first_few(&missing),
    }
    .into())
}

/// The ids of the entities of `files`, which must each be written once.
fn written_once(files: &Map<String, Value>) -> Result<BTreeSet<&str>, Mismatch> {
    let mut written = BTreeSet::new();
    for id in files
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|entity| entity.get("id")?.as_str())
    {
        if !written.insert(id) {
            return Err(Mismatch::IdWrittenTwice { id: id.to_owned() });
        }
    }
    Ok(written)
}

/// The NGSI-LD ids of every entity the broker holds in `tenant`, read page by page, ordered by
/// creation time, id and type so no page repeats or skips one.
pub(crate) fn held_ids(client: &StackClient, tenant: &Tenant) -> Result<BTreeSet<String>, HarnessError> {
    let tenancy = Tenancy {
        // The headers of a request own their values, and a tenant is a few bytes.
        tenant: Some(tenant.clone()),
        service_path: None,
    };
    let entities = every_page(|offset| {
        let path = format!("{HELD_PATH}&limit={PAGE}&offset={offset}");
        let request = StackRequest::<Value> {
            service: Service::Orion,
            method: HttpMethod::Get,
            path: &path,
            tenancy: &tenancy,
            headers: &BTreeMap::new(),
            body: None,
        };
        client.send(&request)?.successful("reading the ids the broker holds")?.json_items()
    })?;
    entities
        .iter()
        .map(|entity| {
            let key = entity.get("id").and_then(Value::as_str).zip(entity.get("type").and_then(Value::as_str));
            key.map(|(id, entity_type)| ngsi_ld_id(id, entity_type)).ok_or_else(|| HarnessError::EntityKey {
                url: format!("{}{HELD_PATH}", client.origin(Service::Orion)),
            })
        })
        .collect()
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
pub(crate) fn first_few(ids: &[&str]) -> String {
    let shown: Vec<&str> = ids.iter().copied().take(5).collect();
    match ids.len() {
        0 => "none".to_owned(),
        count if count > shown.len() => format!("{} and {} more", shown.join(", "), count - shown.len()),
        _ => shown.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use crate::broker_ids::{IdsExpectation, first_few, ngsi_ld_id, written_once};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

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
    fn the_ids_expected_are_written_in_kebab_case() {
        assert_eq!(
            serde_json5::from_str::<IdsExpectation>(r#""every-entity""#).unwrap(),
            IdsExpectation::EveryEntity
        );
        assert_eq!(
            serde_json5::from_str::<IdsExpectation>(r#""every-lasting-entity""#).unwrap(),
            IdsExpectation::EveryLastingEntity
        );
    }

    #[test]
    fn an_entity_written_into_two_files_is_written_twice() {
        let Value::Object(files) = json!({ "Bus.json": [{ "id": "urn:a" }], "Tram.json": [{ "id": "urn:b" }, { "id": "urn:a" }] }) else {
            panic!("an object")
        };

        assert!(written_once(&files).is_err());
    }
}
