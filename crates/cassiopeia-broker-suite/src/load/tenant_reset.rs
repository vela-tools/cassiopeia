//! What a trial clears before it starts, so a scenario run again on a running stack starts from
//! nothing: its tenants' entities, registrations and indexes, the recorder's and the provider's
//! journals and stubs of it, and its tenant in Andromeda when it writes there; and what it clears
//! before each run, the recorder's journal of it, so a run's journal holds the run's requests alone.

use crate::{
    harness_error::HarnessError,
    ld_broker::prepare_tenant,
    load::mongo_shell::{DEFAULT_DATABASE, eval},
    scenario::Concurrency,
    service::Service,
    stack::Stack,
    stack_client::StackClient,
    tenant::Tenant,
    wiremock::{remove_requests, remove_stubs},
};
use serde_json::json;
use std::collections::BTreeSet;

/// The database of the Orion run without `-multiservice`, named by its `-db`, which Orion holds to
/// ten characters.
const SINGLE_DATABASE: &str = "single";

/// Clears what an earlier trial of the scenario left. Every database whose name starts with the
/// tenant's, such as that of `{tenant}x`, loses its entities, registrations and subscriptions, and
/// the two indexes a scenario can create; a serial trial clears the default tenant's database and
/// that of `orion-single` too. The collections and Orion's own indexes stay, since Orion creates
/// those once per tenant. A scenario that names Andromeda among its `services` gets its tenant there,
/// made when Andromeda holds no such tenant and emptied of its entities and their history.
pub(crate) fn reset(client: &StackClient, stack: &Stack, tenant: &Tenant, concurrency: Concurrency, services: &BTreeSet<Service>) -> Result<(), HarnessError> {
    let shared = match concurrency {
        Concurrency::Serial => format!("'{DEFAULT_DATABASE}', '{SINGLE_DATABASE}'"),
        Concurrency::Parallel => String::new(),
    };
    let script = format!(
        "var prefix = '{prefix}'; var shared = [{shared}];
db.adminCommand({{listDatabases: 1, nameOnly: true}}).databases
  .map(function (d) {{ return d.name; }})
  .filter(function (name) {{ return name.indexOf(prefix) === 0 || shared.indexOf(name) >= 0; }})
  .forEach(function (name) {{
    var tenant = db.getSiblingDB(name);
    ['entities', 'registrations', 'csubs'].forEach(function (collection) {{ tenant.getCollection(collection).deleteMany({{}}); }});
    tenant.entities.getIndexes().forEach(function (index) {{
      if (index.key.creDate !== undefined || index.key.modDate !== undefined) {{ tenant.entities.dropIndex(index.name); }}
    }});
  }});",
        prefix = tenant.database(),
    );
    eval(stack, "admin", &script)?;
    clear_journal(client, tenant, concurrency)?;
    remove_requests(client, Service::Provider, &json!({ "method": "ANY", "urlPattern": format!("/{tenant}/.*") }))?;
    remove_stubs(client, Service::Recorder, tenant)?;
    remove_stubs(client, Service::Provider, tenant)?;
    if services.contains(&Service::Ld) {
        prepare_tenant(client, tenant)?;
    }
    Ok(())
}

/// Removes from the recorder's journal every request of the trial: those whose `Fiware-Service`
/// starts with the tenant's name, and for a serial trial those without one too.
pub(crate) fn clear_journal(client: &StackClient, tenant: &Tenant, concurrency: Concurrency) -> Result<(), HarnessError> {
    let tenant_pattern = format!("{tenant}.*");
    remove_requests(
        client,
        Service::Recorder,
        &json!({ "method": "ANY", "urlPattern": ".*", "headers": { "Fiware-Service": { "matches": tenant_pattern } } }),
    )?;
    match concurrency {
        Concurrency::Serial => remove_requests(
            client,
            Service::Recorder,
            &json!({ "method": "ANY", "urlPattern": ".*", "headers": { "Fiware-Service": { "absent": true } } }),
        ),
        Concurrency::Parallel => Ok(()),
    }
}
