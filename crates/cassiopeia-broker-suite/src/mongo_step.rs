//! The steps that write straight into a broker's database with the stack's own Mongo shell: a script,
//! for what the API refuses, and the indexes the guide names.

use crate::{dataset::DatasetName, tenant::TenantChoice};
use serde::Deserialize;
use std::num::NonZeroU32;
use thiserror::Error;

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

#[cfg(test)]
mod tests {
    use crate::mongo_step::{MongoScript, MongoStep};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_mongo_step_names_one_script() {
        let step: MongoStep = serde_json5::from_str(r#"{ dataset: "fleet", count: 100 }"#).unwrap();

        assert_eq!(step.script, MongoScript::Dataset("fleet".to_owned().try_into().unwrap()));
        assert!(serde_json5::from_str::<MongoStep>(r#"{ file: "a.js", eval: "db.x.drop()" }"#).is_err());
    }
}
