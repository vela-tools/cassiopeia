//! One run of a scenario: a command of the binary, or a request to the stack, and what it expects.

use crate::{
    command::VariableName,
    concurrent_steps::ConcurrentSteps,
    expectation::Expectation,
    manifest_spec::{ManifestSpec, TrialPath},
    request_step::RequestStep,
    service::Service,
    signal::SignalSend,
    step::Step,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use thiserror::Error;

/// The API root a command reads through: Orion's own, or another service's in front of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Via {
    /// Orion's API root.
    #[default]
    Orion,
    /// The recorder's, so every request is journalled.
    Recorder,
    /// The root of the Orion run without `-multiservice`.
    OrionSingle,
}

impl Via {
    /// The service the command reads through.
    pub(crate) const fn service(self) -> Service {
        match self {
            Via::Orion => Service::Orion,
            Via::Recorder => Service::Recorder,
            Via::OrionSingle => Service::OrionSingle,
        }
    }
}

/// A command of the binary.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CommandAction {
    /// The arguments after `cassiopeia`, with placeholders.
    pub(crate) arguments: Vec<String>,
    /// The API root `{root}` names.
    pub(crate) via: Via,
    /// Environment variables set for the command beside the trial's own, such as a token a
    /// manifest reads with `${NAME}`.
    pub(crate) variables: BTreeMap<VariableName, String>,
    /// Steps run on other threads while the command runs.
    pub(crate) concurrent: Vec<ConcurrentSteps>,
    /// A signal sent to the command while it runs.
    pub(crate) signal: Option<SignalSend>,
}

/// What a run does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RunAction {
    /// Runs the binary.
    Command(CommandAction),
    /// Sends a request to the stack, for what a scenario checks of a broker beside a command.
    Request(RequestStep),
}

/// One run of a scenario.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "ScenarioRunMembers")]
pub(crate) struct ScenarioRun {
    /// Steps carried out before the run, such as an index the run reads with.
    pub(crate) before: Vec<Step>,
    /// What the run does.
    pub(crate) action: RunAction,
    /// Manifests written into the trial's folder before this run, beside the scenario's own.
    pub(crate) manifests: BTreeMap<TrialPath, ManifestSpec>,
    /// What the run expects.
    pub(crate) expect: Expectation,
}

/// The members of a run as written: `command` or `request`, and the members that go with each.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ScenarioRunMembers {
    #[serde(default)]
    before: Vec<Step>,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    request: Option<RequestStep>,
    #[serde(default)]
    via: Option<Via>,
    #[serde(default)]
    env: BTreeMap<VariableName, String>,
    #[serde(default, rename = "while")]
    concurrent: Vec<ConcurrentSteps>,
    #[serde(default)]
    signal: Option<SignalSend>,
    #[serde(default)]
    manifests: BTreeMap<TrialPath, ManifestSpec>,
    expect: Expectation,
}

impl TryFrom<ScenarioRunMembers> for ScenarioRun {
    type Error = ScenarioRunError;

    fn try_from(members: ScenarioRunMembers) -> Result<ScenarioRun, ScenarioRunError> {
        let action = match (members.command, members.request) {
            (Some(arguments), None) => RunAction::Command(CommandAction {
                arguments,
                via: members.via.unwrap_or_default(),
                variables: members.env,
                concurrent: members.concurrent,
                signal: members.signal,
            }),
            (None, Some(request)) if members.via.is_none() && members.env.is_empty() && members.concurrent.is_empty() && members.signal.is_none() => {
                RunAction::Request(request)
            }
            (None, Some(_)) => return Err(ScenarioRunError::RequestWithCommandMembers),
            (Some(_), Some(_)) | (None, None) => return Err(ScenarioRunError::NotOneAction),
        };
        Ok(ScenarioRun {
            before: members.before,
            action,
            manifests: members.manifests,
            expect: members.expect,
        })
    }
}

/// A run that is neither one command nor one request.
#[derive(Debug, Error)]
pub(crate) enum ScenarioRunError {
    /// The run names both, or neither.
    #[error("a run names exactly one of `command` and `request`")]
    NotOneAction,
    /// The run of a request names what only a command has.
    #[error("a run of a `request` names no `via`, `env`, `while` or `signal`, which only a command has")]
    RequestWithCommandMembers,
}

#[cfg(test)]
mod tests {
    use crate::scenario_run::{RunAction, ScenarioRun, Via};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_command_run_reads_through_orion_unless_it_names_another_root() {
        let run: ScenarioRun = serde_json5::from_str(r#"{ command: ["map", "--manifest", "{dir}/current.json5"], expect: { files: "empty" } }"#).unwrap();

        let RunAction::Command(command) = run.action else { panic!("a command") };
        assert_eq!((command.arguments.len(), command.via), (3, Via::Orion));
    }

    #[test]
    fn a_run_of_both_a_command_and_a_request_is_refused() {
        let both = r#"{ command: ["map"], request: { method: "GET", path: "/version", status: 200 }, expect: {} }"#;

        assert!(serde_json5::from_str::<ScenarioRun>(both).is_err());
    }

    #[test]
    fn a_command_sets_environment_variables_and_a_request_none() {
        let command: ScenarioRun = serde_json5::from_str(r#"{ command: ["map"], env: { BROKER_SUITE_TOKEN: "t" }, expect: { files: "empty" } }"#).unwrap();
        let request = r#"{ request: { method: "GET", path: "/version", status: 200 }, env: { BROKER_SUITE_TOKEN: "t" }, expect: {} }"#;

        let RunAction::Command(command) = command.action else { panic!("a command") };
        assert_eq!(command.variables.values().collect::<Vec<_>>(), ["t"]);
        assert!(serde_json5::from_str::<ScenarioRun>(request).is_err());
    }
}
