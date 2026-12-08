//! The steps that put data in a broker, or ask something of a stack beside a command.
//!
//! Every step writes in the trial's tenant unless it names another with `tenant`, and sends
//! `Fiware-ServicePath` when it, or the entity it writes, names a service path.

use crate::{dataset::DatasetName, ngsi_entity::ServicePath, request_step::RequestStep, service::Service, span::Span, tenant::TenantChoice};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::num::NonZeroU32;
use thiserror::Error;

/// One step, named by its one member.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Step {
    /// A dataset, written the way it is written by default.
    Dataset(DatasetLoad),
    /// A listed dataset written one entity at a time with `POST /v2/entities`, with an option.
    Entities(EntitiesStep),
    /// A listed dataset written with `POST /v2/op/update`, one request per service path.
    Batch(BatchStep),
    /// The attributes of each entity of a listed dataset changed with a request of
    /// `/v2/entities/{id}/attrs`.
    Attributes(AttributesStep),
    /// One entity deleted with `DELETE /v2/entities/{id}`.
    Delete(DeleteStep),
    /// A listed dataset written with `NGSIv1`, `POST /v1/updateContext` and `APPEND`, one request per
    /// service path.
    Ngsiv1(Ngsiv1Step),
    /// A registration of a context provider, `POST /v2/registrations`.
    Registration(RegistrationStep),
    /// A script run by the stack's own Mongo shell in the tenant's database, for what the API refuses.
    Mongo(MongoStep),
    /// One of the two indexes the guide names, on the tenant's entities collection.
    Index(IndexStep),
    /// Any request to a service of the stack, with the status it must be answered with.
    Request(RequestStep),
    /// A `WireMock` stub mapping on the recorder or the provider.
    Stub(StubStep),
    /// A wait.
    Wait(Span),
}

/// Which dataset a `dataset` step writes, by its name alone or with the members a step may add.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub(crate) enum DatasetLoad {
    /// The dataset as it is.
    Named(DatasetName),
    /// The dataset with the members the step adds.
    Detailed(DatasetLoadSpec),
}

impl DatasetLoad {
    /// The dataset's name.
    pub(crate) const fn name(&self) -> &DatasetName {
        match self {
            DatasetLoad::Named(name) | DatasetLoad::Detailed(DatasetLoadSpec { name, .. }) => name,
        }
    }
}

/// A dataset with the members a step adds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct DatasetLoadSpec {
    /// The dataset.
    pub(crate) name: DatasetName,
    /// How many entities a generated dataset generates; required for one, refused for a list.
    #[serde(default)]
    pub(crate) count: Option<NonZeroU32>,
    /// The number of the first entity a generated dataset generates, 1 unless named, so a later step
    /// can add entities after those an earlier one wrote.
    #[serde(default)]
    pub(crate) first: Option<NonZeroU32>,
    /// The service path every entity is written in, in place of the dataset's own.
    #[serde(default)]
    pub(crate) service_path: Option<ServicePath>,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
    /// The broker written to.
    #[serde(default)]
    pub(crate) broker: TargetBroker,
}

/// The Orion of the stack a step writes to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum TargetBroker {
    /// The Orion run with `-multiservice`.
    #[default]
    Orion,
    /// The Orion run without it, which keeps every entity in one database whatever the tenant.
    OrionSingle,
}

impl TargetBroker {
    /// The service the broker answers as.
    pub(crate) const fn service(self) -> Service {
        match self {
            TargetBroker::Orion => Service::Orion,
            TargetBroker::OrionSingle => Service::OrionSingle,
        }
    }
}

/// How `POST /v2/entities` writes each entity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum EntityOptions {
    /// The normalized form, every attribute with its type and metadata.
    #[default]
    Normalized,
    /// `options=keyValues`: each attribute's value alone, so the broker infers its type; without
    /// `dateExpires`, which a broker takes only as a `DateTime`.
    KeyValues,
    /// `options=upsert`: the entity is created or its attributes replaced.
    Upsert,
}

/// A listed dataset written one entity at a time.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct EntitiesStep {
    /// The dataset.
    pub(crate) from: DatasetName,
    /// How each entity is written.
    #[serde(default)]
    pub(crate) options: EntityOptions,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// The `actionType` of a batch update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BatchAction {
    /// Creates each entity, or adds and replaces its attributes.
    Append,
    /// Creates each entity, refusing one that exists.
    AppendStrict,
    /// Updates attributes that exist.
    Update,
    /// Replaces each entity's attributes.
    Replace,
    /// Deletes each entity, or the attributes named.
    Delete,
}

/// A listed dataset written with batch updates.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct BatchStep {
    /// The dataset.
    pub(crate) from: DatasetName,
    /// The `actionType`.
    pub(crate) action: BatchAction,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// What a step does to each entity's attributes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AttributeChange {
    /// `PATCH /v2/entities/{id}/attrs` with the entity's own attributes from the dataset.
    Patch,
    /// `PUT /v2/entities/{id}/attrs` with the entity's own attributes from the dataset.
    Put,
    /// `POST /v2/entities/{id}/attrs` with these attributes.
    Post(Map<String, Value>),
    /// `DELETE /v2/entities/{id}/attrs/{name}` of the attribute named.
    Delete(String),
}

/// A change of the attributes of each entity of a listed dataset, in the entity's service path.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct AttributesStep {
    /// The dataset whose entities are changed.
    pub(crate) from: DatasetName,
    /// The change.
    pub(crate) change: AttributeChange,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// One entity deleted.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct DeleteStep {
    /// The entity's id.
    pub(crate) id: String,
    /// The entity's type.
    #[serde(rename = "type")]
    pub(crate) entity_type: String,
    /// The entity's service path.
    #[serde(default)]
    pub(crate) service_path: Option<ServicePath>,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// A listed dataset written with `NGSIv1`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Ngsiv1Step {
    /// The dataset.
    pub(crate) from: DatasetName,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// A registration of a context provider. `legacyForwarding: true` is added to its `provider` on a
/// stack whose broker forwards only `NGSIv1`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RegistrationStep {
    /// The registration as Orion's API takes it, with placeholders, such as `{provider}`.
    pub(crate) body: Map<String, Value>,
    /// The service path the registration is made in.
    #[serde(default)]
    pub(crate) service_path: Option<ServicePath>,
    /// The tenant written to.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// The script a `mongo` step runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MongoScript {
    /// The mongo form of a dataset, `scenarios/datasets/<name>.mongo.js`.
    Dataset(DatasetName),
    /// A file of the scenario's folder.
    File(String),
    /// The script itself.
    Eval(String),
}

/// A script run in the tenant's database by the stack's Mongo shell. Before it the shell defines
/// `NOW`, the time of the step as the broker stores an entity's `creDate` and `modDate`; `S`, the
/// whole seconds of that time; `T(x)`, which stores the seconds `x` as the broker stores a creation
/// or modification time; `D(x)`, which stores a number as a double, as the broker stores a `DateTime`
/// value; and `COUNT`, when the step names a `count`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "MongoStepMembers")]
pub(crate) struct MongoStep {
    /// The script.
    pub(crate) script: MongoScript,
    /// How many entities a script that writes as many as it is asked for writes, as `COUNT`.
    pub(crate) count: Option<NonZeroU32>,
    /// The tenant whose database the script runs in.
    pub(crate) tenant: TenantChoice,
}

/// The members of a `mongo` step as written: exactly one of `dataset`, `file` and `eval`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MongoStepMembers {
    #[serde(default)]
    dataset: Option<DatasetName>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    eval: Option<String>,
    #[serde(default)]
    count: Option<NonZeroU32>,
    #[serde(default)]
    tenant: TenantChoice,
}

impl TryFrom<MongoStepMembers> for MongoStep {
    type Error = MongoStepError;

    fn try_from(members: MongoStepMembers) -> Result<MongoStep, MongoStepError> {
        let script = match (members.dataset, members.file, members.eval) {
            (Some(dataset), None, None) => MongoScript::Dataset(dataset),
            (None, Some(file), None) => MongoScript::File(file),
            (None, None, Some(eval)) => MongoScript::Eval(eval),
            (Some(_) | None, Some(_) | None, Some(_) | None) => return Err(MongoStepError),
        };
        Ok(MongoStep {
            script,
            count: members.count,
            tenant: members.tenant,
        })
    }
}

/// A `mongo` step that names no script, or more than one.
#[derive(Debug, Error)]
#[error("a `mongo` step names exactly one of `dataset`, `file` and `eval`")]
pub(crate) struct MongoStepError;

/// An index the guide names, on the entities collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, strum::Display)]
#[serde(rename_all = "camelCase")]
#[strum(serialize_all = "camelCase")]
pub(crate) enum IndexKey {
    /// `{creDate: 1, "_id.id": 1, "_id.type": 1}`, which serves a current read.
    CreDate,
    /// `{modDate: 1, "_id.id": 1, "_id.type": 1}`, which serves an incremental read.
    ModDate,
}

/// An index created in the tenant's database.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct IndexStep {
    /// The index.
    pub(crate) key: IndexKey,
    /// The tenant whose database holds it.
    #[serde(default)]
    pub(crate) tenant: TenantChoice,
}

/// The `WireMock` a stub is set on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum StubTarget {
    /// The recorder: the stub answers only requests that carry the trial's tenant, and every other
    /// request is still proxied.
    Recorder,
    /// The provider: the stub answers as written, its URL holding the trial's own path, such as
    /// `/{tenant}/v2/op/query`.
    Provider,
}

/// A `WireMock` stub mapping.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct StubStep {
    /// The `WireMock` the stub is set on.
    pub(crate) on: StubTarget,
    /// The stub mapping, as `WireMock`'s admin API takes it, with placeholders.
    pub(crate) mapping: Map<String, Value>,
}
