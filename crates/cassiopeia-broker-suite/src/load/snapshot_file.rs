//! The NGSI-v2 snapshot file the harness writes of the entities a tenant holds, as the guide's
//! "The NGSI-v2 snapshot file" gives it, for the commands that read a snapshot rather than a broker.

use crate::{
    harness_error::{HarnessError, IoAction},
    load::Loader,
    offset_pages::{PAGE, every_page},
    request_expectation::HttpMethod,
    service::Service,
    service_ports::Origin,
    stack_client::{StackRequest, Tenancy},
    step::SnapshotStep,
};
use humantime::format_rfc3339_seconds;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, fs::write, time::SystemTime};

/// Reads every entity the step's tenant holds in Orion, page by page, as a read asks for them, and
/// writes them into the step's file after a header.
pub(super) fn write_snapshot(loader: &Loader<'_>, step: &SnapshotStep) -> Result<(), HarnessError> {
    let tenancy = loader.tenancy(&step.tenant, None)?;
    let entities = every_page(|offset| {
        let path = format!(
            "/v2/entities?attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*&orderBy=dateCreated,id,type&limit={PAGE}&offset={offset}"
        );
        let request = StackRequest::<Value> {
            service: Service::Orion,
            method: HttpMethod::Get,
            path: &path,
            tenancy: &tenancy,
            headers: &BTreeMap::new(),
            body: None,
        };
        loader
            .client
            .send(&request)?
            .successful("reading the entities of a snapshot file")?
            .json_items()
    })?;
    let lines: Vec<String> = [header(&tenancy, loader.client.origin(Service::Orion))]
        .into_iter()
        .chain(entities.into_iter().map(|entity| json!({ "entity": entity })))
        .map(|line| line.to_string())
        .collect();
    let target = loader.trial_folder.path().join(&step.path);
    write(&target, lines.join("\n") + "\n").map_err(|source| HarnessError::Io {
        action: IoAction::Write,
        path: target,
        source,
    })
}

/// The snapshot's header: the version, the API root of Orion at `orion`, the tenant when one is read,
/// a current read, and now.
fn header(tenancy: &Tenancy, orion: Origin) -> Value {
    let mut header = Map::new();
    header.insert("ngsiV2Snapshot".to_owned(), json!(1));
    header.insert("apiRoot".to_owned(), json!(format!("{orion}/v2")));
    if let Some(tenant) = &tenancy.tenant {
        header.insert("tenant".to_owned(), json!(tenant.as_ref()));
    }
    header.insert("read".to_owned(), json!("current"));
    header.insert("collectedAt".to_owned(), json!(format_rfc3339_seconds(SystemTime::now()).to_string()));
    Value::Object(header)
}
