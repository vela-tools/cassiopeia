//! The steps that put data in a broker, each in a module of its own, and what they share.

mod attribute_requests;
mod batch_update;
pub(crate) mod command_step;
mod entity_requests;
mod mongo_shell;
mod ngsiv1;
mod registration;
pub(crate) mod service_restart;
mod snapshot_file;
pub(crate) mod stack_request;
mod stub;
pub(crate) mod tenant_reset;

use crate::{
    dataset::{Dataset, DatasetName},
    harness_error::HarnessError,
    ld_broker::prepare_tenant,
    load::{command_step::CommandSteps, service_restart::Outages},
    ngsi_entity::{PlacedEntity, ServicePath},
    placeholders::Placeholders,
    service::Service,
    stack::Stack,
    stack_client::{StackClient, Tenancy},
    step::{DatasetLoad, EntityOptions, Step, TargetBroker},
    suite_folders::SuiteFolders,
    tenant::{Tenant, TenantChoice},
    trial_failure::TrialCause,
    trial_folder::TrialFolder,
};
use std::{num::NonZeroU32, path::Path, thread::sleep};

/// Where a step writes: the broker, the tenant and the service path every entity is written in, or
/// each entity's own when there is none.
#[derive(Debug, Clone)]
pub(crate) struct Destination {
    /// The broker's service.
    pub(crate) service: Service,
    /// The tenant, the broker's default when `None`.
    pub(crate) tenant: Option<Tenant>,
    /// The service path every entity is written in.
    pub(crate) service_path: Option<ServicePath>,
}

impl Destination {
    /// The destination of a step that writes to Orion in `tenant`, each entity in its own path.
    pub(crate) const fn orion(tenant: Option<Tenant>) -> Destination {
        Destination {
            service: Service::Orion,
            tenant,
            service_path: None,
        }
    }

    /// The tenancy headers of an entity whose own service path is `own`.
    pub(crate) fn tenancy(&self, own: Option<&ServicePath>) -> Tenancy {
        Tenancy {
            // The headers of a request own their values, and a tenant and a path are a few bytes.
            tenant: self.tenant.clone(),
            service_path: self.service_path.as_ref().or(own).cloned(),
        }
    }
}

/// What a step needs of its trial: the stack, the client that reaches it, the trial's tenant,
/// placeholders and folder, what a command step runs with, where a restart records its outage, and
/// where the scenario and the shared files are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Loader<'t> {
    /// The client every request goes through.
    pub(crate) client: &'t StackClient,
    /// The stack the trial runs on.
    pub(crate) stack: &'t Stack,
    /// The suite's folders.
    pub(crate) folders: &'t SuiteFolders,
    /// The scenario's own folder.
    pub(crate) scenario_folder: &'t Path,
    /// The trial's tenant.
    pub(crate) tenant: &'t Tenant,
    /// The placeholders of the trial.
    pub(crate) placeholders: &'t Placeholders,
    /// The trial's folder, which a command step runs in and a snapshot step writes into.
    pub(crate) trial_folder: &'t TrialFolder,
    /// What a command step runs with.
    pub(crate) commands: &'t CommandSteps<'t>,
    /// The outages the trial's restarts made.
    pub(crate) outages: &'t Outages,
}

impl Loader<'_> {
    /// Carries out `step`.
    pub(crate) fn apply(&self, step: &Step) -> Result<(), TrialCause> {
        match step {
            Step::Dataset(load) => self.load_dataset(load)?,
            Step::Entities(entities) => entity_requests::post_each(self, entities)?,
            Step::Batch(batch) => batch_update::post_by_path(self, batch)?,
            Step::Attributes(attributes) => attribute_requests::change_each(self, attributes)?,
            Step::Delete(delete) => attribute_requests::delete_entity(self, delete)?,
            Step::Ngsiv1(ngsiv1) => ngsiv1::append_by_path(self, ngsiv1)?,
            Step::Registration(registration) => registration::register(self, registration)?,
            Step::Mongo(mongo) => mongo_shell::run_step(self, mongo)?,
            Step::Index(index) => mongo_shell::create_index(self, index)?,
            Step::Request(request) => stack_request::send_checked(self, request)?,
            Step::Stub(stub) => stub::set(self, stub)?,
            Step::RemoveStubs(on) => stub::remove(self, *on)?,
            Step::LdTenant(tenant) => self.prepare_ld_tenant(tenant)?,
            Step::Restart(service) => service_restart::restart(self, *service)?,
            Step::Command(command) => command_step::run_checked(self, command)?,
            Step::Snapshot(snapshot) => snapshot_file::write_snapshot(self, snapshot)?,
            Step::Wait(span) => sleep(span.duration()),
        }
        Ok(())
    }

    /// Makes Andromeda hold the tenant `tenant` names, empty.
    fn prepare_ld_tenant(&self, tenant: &TenantChoice) -> Result<(), HarnessError> {
        let tenant = tenant.resolve(self.tenant, self.placeholders)?.ok_or(HarnessError::LdDefaultTenant)?;
        prepare_tenant(self.client, &tenant)
    }

    /// The tenancy headers of a step that chose `tenant` and names `service_path`.
    fn tenancy(&self, tenant: &TenantChoice, service_path: Option<&ServicePath>) -> Result<Tenancy, HarnessError> {
        Ok(Tenancy {
            tenant: tenant.resolve(self.tenant, self.placeholders)?,
            // The headers of a request own their values, and a step's path is a few bytes.
            service_path: service_path.cloned(),
        })
    }

    /// The entities of the listed dataset `name`, which `step` writes.
    fn listed(&self, name: &DatasetName, step: &'static str) -> Result<Vec<PlacedEntity>, HarnessError> {
        match Dataset::read(self.folders, name)? {
            Dataset::Entities(entities) => Ok(entities),
            Dataset::Generate(_) => Err(HarnessError::DatasetUse {
                step,
                dataset: name.to_string(),
                reason: "it is generated, and only a `dataset` step generates entities",
            }),
        }
    }

    /// Writes a dataset the way it is written by default: a list one entity at a time, a template in
    /// batches.
    fn load_dataset(&self, load: &DatasetLoad) -> Result<(), HarnessError> {
        let (count, first, service_path, tenant, broker) = match load {
            DatasetLoad::Named(_) => (None, None, None, &TenantChoice::Trial, TargetBroker::Orion),
            DatasetLoad::Detailed(spec) => (spec.count, spec.first, spec.service_path.as_ref(), &spec.tenant, spec.broker),
        };
        let name = load.name();
        let dataset = Dataset::read(self.folders, name)?;
        let destination = Destination {
            service: broker.service(),
            tenant: tenant.resolve(self.tenant, self.placeholders)?,
            // The destination owns its path, which every request of the step sends.
            service_path: service_path.cloned(),
        };
        match (dataset, count, first) {
            (Dataset::Entities(entities), None, None) => entity_requests::post_placed(self, &entities, &destination, EntityOptions::Normalized),
            (Dataset::Generate(generator), Some(count), first) => {
                let first = first.map_or(1, NonZeroU32::get);
                let entities = generator.entities(first, count.get()).map_err(|source| HarnessError::Generated {
                    dataset: name.to_string(),
                    source,
                })?;
                batch_update::append_generated(self, &entities, generator.batch_size(), &destination)
            }
            (Dataset::Entities(_), None, Some(_)) => Err(HarnessError::DatasetUse {
                step: "a `dataset` step",
                dataset: name.to_string(),
                reason: "it lists its entities, so it takes no `first`",
            }),
            (Dataset::Entities(_), Some(_), _) => Err(HarnessError::DatasetUse {
                step: "a `dataset` step",
                dataset: name.to_string(),
                reason: "it lists its entities, so it takes no `count`",
            }),
            (Dataset::Generate(_), None, _) => Err(HarnessError::DatasetUse {
                step: "a `dataset` step",
                dataset: name.to_string(),
                reason: "it generates its entities, so it needs a `count`",
            }),
        }
    }
}
