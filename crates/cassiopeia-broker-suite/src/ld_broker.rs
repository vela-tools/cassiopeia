//! Andromeda, the NGSI-LD broker some scenarios write to: the entities a trial's tenant holds there
//! and their history, read back for a comparison, and the tenant made and emptied of both before a
//! trial starts.
//!
//! Andromeda names a tenant with `NGSILD-Tenant`, and answers `404` with the problem type
//! `NonexistentTenant` for one it does not hold, which holds nothing. It creates a tenant only on the
//! creating operations ETSI GS CIM 009 v1.9.1 clause 5.5.10 lists, such as Create Entity, and Batch
//! Entity Upsert, the operation Cassiopeia writes with by default, is not one of them: a trial makes
//! its tenant before it writes. `type=*` selects every type, and a query that names an `offset` is
//! paged by it. A query of the temporal API needs a time window, and with `options=temporalValues`
//! gives each attribute's history as pairs of value and time, without the instance ids Andromeda
//! draws for every instance.

use crate::{
    harness_error::HarnessError,
    offset_pages::{PAGE, every_page},
    request_expectation::HttpMethod,
    service::Service,
    snapshot_check::SnapshotName,
    stack_client::{Answer, StackClient, StackRequest, Tenancy},
    tenant::Tenant,
    written_files::{id_of, sort_by_id},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The header that names an NGSI-LD tenant.
const TENANT_HEADER: &str = "NGSILD-Tenant";

/// The status Andromeda answers a request of a tenant it does not hold with.
const NOT_FOUND: u16 = 404;

/// The problem type, the end of the URI of ETSI GS CIM 009 v1.9.1 table 6.3.2-1, of a tenant
/// Andromeda does not hold.
const NONEXISTENT_TENANT: &str = "NonexistentTenant";

/// The status Andromeda answers the creation of an entity it holds already with.
const CONFLICT: u16 = 409;

/// The status of an answer that some of what it was asked for failed.
const MULTI_STATUS: u16 = 207;

/// What a run expects of the entities Andromeda holds in the trial's tenant once it has ended.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LdExpectation {
    /// No entity, or no such tenant at all.
    Empty,
    /// The entities of the files the run wrote, one for one: a mirror is compared with a current read
    /// of its source written to files.
    SameAsFiles,
    /// The entities, sorted by id and normalised, equal the scenario's snapshot of this name.
    Snapshot(SnapshotName),
    /// The history of every entity, read from the temporal API as pairs of value and time, sorted by
    /// id and normalised, equals the scenario's snapshot of this name.
    History(SnapshotName),
}

/// Every entity Andromeda holds in `tenant`, sorted by id; none when it holds no such tenant.
pub(crate) fn ld_entities(client: &StackClient, tenant: &Tenant) -> Result<Vec<Value>, HarnessError> {
    read_every(client, tenant, "/ngsi-ld/v1/entities?type=*", "reading Andromeda's entities")
}

/// The query of the history of every entity, every instance observed since the epoch.
const EVERY_HISTORY: &str = "/ngsi-ld/v1/temporal/entities?type=*&timerel=after&timeAt=1970-01-01T00:00:00Z&options=temporalValues";

/// The history of every entity Andromeda holds in `tenant`, every instance observed since the epoch,
/// sorted by id; none when it holds no such tenant.
pub(crate) fn ld_history(client: &StackClient, tenant: &Tenant) -> Result<Vec<Value>, HarnessError> {
    read_every(client, tenant, EVERY_HISTORY, "reading Andromeda's history of the entities")
}

/// Every item a query of Andromeda's `query`, which names its parameters, gives in `tenant`, page by
/// page and sorted by id; none when Andromeda holds no such tenant.
fn read_every(client: &StackClient, tenant: &Tenant, query: &str, what: &str) -> Result<Vec<Value>, HarnessError> {
    let mut entities = every_page(|offset| {
        let path = format!("{query}&limit={PAGE}&offset={offset}");
        let answer = send(client, tenant, HttpMethod::Get, &path, None)?;
        if answer.status == NOT_FOUND && answer.body.contains(NONEXISTENT_TENANT) {
            return Ok(Vec::new());
        }
        answer.successful(what)?.json_items()
    })?;
    sort_by_id(&mut entities);
    Ok(entities)
}

/// Makes Andromeda hold `tenant`, empty: creates the entity [`marker`] in it, which creates the
/// tenant when Andromeda holds no such tenant and is refused as a conflict when it holds the entity
/// already, then removes every entity of the tenant, refusing a removal that left any, and the
/// history of every entity, which outlives the entity's removal (ETSI GS CIM 009 v1.9.1 clause
/// 5.6.16 removes it).
pub(crate) fn prepare_tenant(client: &StackClient, tenant: &Tenant) -> Result<(), HarnessError> {
    let created = send(client, tenant, HttpMethod::Post, "/ngsi-ld/v1/entities", Some(&marker()))?;
    if created.status != CONFLICT {
        created.successful("making the trial's tenant in Andromeda")?;
    }
    let what = "removing the entities of an earlier trial from Andromeda";
    let purged = send(client, tenant, HttpMethod::Delete, "/ngsi-ld/v1/entities?type=*", None)?.successful(what)?;
    if purged.status == MULTI_STATUS {
        return Err(HarnessError::Refused {
            what: what.to_owned(),
            url: purged.url,
            status: purged.status,
            body: purged.body,
        });
    }
    let histories = read_every(
        client,
        tenant,
        &format!("{EVERY_HISTORY}&lastN=1"),
        "listing the histories of an earlier trial in Andromeda",
    )?;
    for entity in &histories {
        let path = format!("/ngsi-ld/v1/temporal/entities/{}", utf8_percent_encode(id_of(entity), NON_ALPHANUMERIC));
        send(client, tenant, HttpMethod::Delete, &path, None)?.successful("removing the history of an earlier trial from Andromeda")?;
    }
    Ok(())
}

/// The entity that makes a tenant, and is removed with every other entity of it.
fn marker() -> Value {
    json!({ "id": "urn:ngsi-ld:BrokerSuiteTenant:marker", "type": "BrokerSuiteTenant" })
}

/// Sends a request to Andromeda in `tenant`.
fn send(client: &StackClient, tenant: &Tenant, method: HttpMethod, path: &str, body: Option<&Value>) -> Result<Answer, HarnessError> {
    let headers = BTreeMap::from([(TENANT_HEADER.to_owned(), tenant.to_string())]);
    client.send(&StackRequest {
        service: Service::Ld,
        method,
        path,
        tenancy: &Tenancy::default(),
        headers: &headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use crate::ld_broker::LdExpectation;
    use pretty_assertions::assert_eq;

    #[test]
    fn what_andromeda_holds_is_none_the_files_or_a_snapshot() {
        assert_eq!(serde_json5::from_str::<LdExpectation>(r#""empty""#).unwrap(), LdExpectation::Empty);
        assert_eq!(
            serde_json5::from_str::<LdExpectation>(r#""same-as-files""#).unwrap(),
            LdExpectation::SameAsFiles
        );
        assert!(matches!(
            serde_json5::from_str::<LdExpectation>(r#"{ snapshot: "mirror" }"#).unwrap(),
            LdExpectation::Snapshot(_)
        ));
        assert!(matches!(
            serde_json5::from_str::<LdExpectation>(r#"{ history: "history" }"#).unwrap(),
            LdExpectation::History(_)
        ));
    }
}
