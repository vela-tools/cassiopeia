//! Checking what a run did against what it expects.

use crate::{
    broker_ids::{IdsCheck, first_few},
    catalogue::{Catalogue, SnapshotKind},
    command::CommandOutcome,
    diagnostics::reason_codes,
    expectation::{ExitExpectation, ExitRule, Expectation, FilesExpectation, TextExpectation, refuse_texts, require_texts},
    ld_broker::{LdExpectation, ld_entities, ld_history},
    load::service_restart::Outages,
    mismatch::{Mismatch, OutputStream},
    normalisation::Normalisation,
    recorder::journalled,
    requests_check::check_requests,
    retry_rule::{RetryVerdict, retry_verdict},
    scenario_id::ScenarioId,
    service::Service,
    snapshot_check::SnapshotPlace,
    stack::Stack,
    stack_client::StackClient,
    tenant::Tenant,
    trial_failure::TrialCause,
    value_difference::first_difference,
    wiremock::count,
    written_files::{id_of, sort_by_id, summarised, written_files},
    written_folder::folder_documents,
};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// What a check reads beside the run's own outcome.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckContext<'t> {
    /// Every scenario, for a comparison with another's snapshot.
    pub(crate) catalogue: &'t Catalogue,
    /// The stack.
    pub(crate) stack: &'t Stack,
    /// The client that reads the recorder and the provider.
    pub(crate) client: &'t StackClient,
    /// The trial's tenant.
    pub(crate) tenant: &'t Tenant,
    /// The trial's folder.
    pub(crate) folder: &'t Path,
    /// The trial's replacements.
    pub(crate) normalisation: &'t Normalisation,
    /// Where the scenario keeps its snapshots on the stack.
    pub(crate) place: &'t SnapshotPlace,
    /// The outages the trial's restarts made.
    pub(crate) outages: &'t Outages,
}

/// What one run left to check beside the outcome of its command.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RunRecord<'r> {
    /// The run, from 1.
    pub(crate) number: usize,
    /// The run's output folder.
    pub(crate) out: &'r Path,
    /// The check of the ids the run wrote, with what it read of the broker before the run.
    pub(crate) ids: Option<IdsCheck<'r>>,
}

/// How a command was expected to end, once its exit status is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunEnd {
    /// With status 0, having written what it read.
    Succeeded,
    /// With another status.
    Failed,
}

/// Checks what a run did against `expect`: a command's outcome when the run ran one, then the files,
/// the ids written by a command expected to succeed, the trial's other folder, what Andromeda holds,
/// the journal and the provider.
pub(crate) fn check(expect: &Expectation, outcome: Option<&CommandOutcome>, run: &RunRecord<'_>, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let ended = outcome.map(|outcome| check_outcome(expect, outcome, context)).transpose()?;
    if let Some(files) = &expect.files {
        check_files(files, run.out, context)?;
    }
    if let Some(ids) = run.ids.filter(|_| ended != Some(RunEnd::Failed)) {
        let log = context.folder.join(format!("run-{}.lasting.txt", run.number));
        ids.check(context.client, context.tenant, &written_files(run.out)?, &log)?;
    }
    if let Some(folder) = &expect.folder {
        let documents = folder_documents(&context.folder.join(&folder.path))?;
        context
            .place
            .assert_json(&folder.snapshot, &context.normalisation.json(Value::Object(documents)));
    }
    if let Some(ld) = &expect.ld {
        check_ld(ld, run.out, context)?;
    }
    if let Some(requests) = &expect.requests {
        check_requests(requests, context)?;
    }
    if let Some(expected) = expect.provider {
        let pattern = json!({ "method": "ANY", "urlPattern": format!("/{}/.*", context.tenant) });
        let found = count(context.client, Service::Provider, &pattern)?;
        if !expected.admits(found) {
            return Err(Mismatch::ProviderCount { expected, found }.into());
        }
    }
    Ok(())
}

/// Checks a command's exit status, how long it ran, the reasons its summary counts, and what it
/// printed; how it was expected to end.
fn check_outcome(expect: &Expectation, outcome: &CommandOutcome, context: &CheckContext<'_>) -> Result<RunEnd, TrialCause> {
    let printed_stderr = context.normalisation.text(&outcome.stderr);
    let expected = match expect.exit {
        ExitExpectation::Status(status) => status,
        ExitExpectation::Rule(ExitRule::ByRetryRule) => {
            let events = journalled(context.client, Some(context.tenant))?;
            let verdict = retry_verdict(&events, &context.outages.recorded()?)?;
            if let RetryVerdict::Failed { url } = &verdict {
                let named = context.normalisation.text(&format!("{}{url}", context.client.origin(Service::Recorder)));
                require_texts(OutputStream::Stderr, &[named], &printed_stderr)?;
            }
            verdict.status()
        }
    };
    if outcome.status != Some(expected) {
        return Err(Mismatch::Exit {
            expected,
            found: outcome.status_text(),
        }
        .into());
    }
    if let Some(lasted) = expect.lasted {
        let least = lasted.at_least.duration();
        if outcome.elapsed < least {
            return Err(Mismatch::LastedTooShort {
                found: outcome.elapsed.as_millis(),
                least: least.as_millis(),
            }
            .into());
        }
    }
    let found = reason_codes(&outcome.stderr);
    let expected_codes = expect.diagnostics.on(context.stack.traits());
    if found.iter().collect::<BTreeSet<_>>() != expected_codes {
        let joined = |codes: &mut dyn Iterator<Item = String>| codes.collect::<Vec<_>>().join(", ");
        return Err(Mismatch::Diagnostics {
            expected: joined(&mut expected_codes.iter().map(ToString::to_string)),
            found: joined(&mut found.iter().map(ToString::to_string)),
        }
        .into());
    }
    let streams = [
        (
            OutputStream::Stdout,
            &expect.stdout,
            &outcome.stdout,
            context.normalisation.text(&outcome.stdout),
        ),
        (OutputStream::Stderr, &expect.stderr, &outcome.stderr, printed_stderr),
    ];
    for (stream, expected, raw, printed) in streams {
        match expected {
            Some(TextExpectation::Snapshot(name)) => context.place.assert_text(name, &printed),
            Some(TextExpectation::Contains(texts)) => require_texts(stream, texts, &printed)?,
            // A text that must not appear is looked for as printed, since normalisation could
            // rewrite a secret that holds a path, the tenant or an instant.
            Some(TextExpectation::Excludes(texts)) => refuse_texts(stream, texts, raw)?,
            None => {}
        }
    }
    Ok(if expected == 0 { RunEnd::Succeeded } else { RunEnd::Failed })
}

/// Checks what the run's output folder `out` holds.
fn check_files(expected: &FilesExpectation, out: &Path, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let files = written_files(out)?;
    match expected {
        FilesExpectation::Empty if files.is_empty() => Ok(()),
        FilesExpectation::Empty => Err(Mismatch::FilesNotEmpty {
            // The failure outlives the files it names.
            files: files.keys().cloned().collect::<Vec<_>>().join(", "),
        }
        .into()),
        FilesExpectation::Snapshot(name) => {
            context.place.assert_json(name, &Value::Object(files));
            Ok(())
        }
        FilesExpectation::SameAs(scenario) => same_as(*scenario, SnapshotKind::Files, &Value::Object(files), context),
    }
}

/// Checks what Andromeda holds in the trial's tenant, against the run's output folder `out` when it
/// is compared with the files the run wrote.
fn check_ld(expected: &LdExpectation, out: &Path, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    match expected {
        LdExpectation::Empty => {
            let entities = ld_entities(context.client, context.tenant)?;
            if entities.is_empty() {
                return Ok(());
            }
            let ids: Vec<&str> = entities.iter().map(id_of).collect();
            Err(Mismatch::LdNotEmpty { ids: first_few(&ids) }.into())
        }
        LdExpectation::Snapshot(name) => {
            let entities = ld_entities(context.client, context.tenant)?;
            context.place.assert_json(name, &context.normalisation.json(Value::Array(entities)));
            Ok(())
        }
        LdExpectation::History(name) => {
            let history = ld_history(context.client, context.tenant)?;
            context.place.assert_json(name, &context.normalisation.json(Value::Array(history)));
            Ok(())
        }
        LdExpectation::SameAsFiles => {
            let entities = ld_entities(context.client, context.tenant)?;
            let written = files_entities(written_files(out)?);
            if written.len() != entities.len() {
                return Err(Mismatch::LdDiffersFromFiles {
                    difference: format!("Andromeda holds {} entities, and the files {}", entities.len(), written.len()),
                }
                .into());
            }
            let held: Vec<Value> = entities.into_iter().map(summarised).collect();
            match first_difference(&Value::Array(written), &Value::Array(held), "") {
                Some(difference) => Err(Mismatch::LdDiffersFromFiles { difference }.into()),
                None => Ok(()),
            }
        }
    }
}

/// The entities of every file of an output folder, sorted by id.
fn files_entities(files: Map<String, Value>) -> Vec<Value> {
    let mut entities: Vec<Value> = files
        .into_iter()
        .flat_map(|(_, entities)| match entities {
            Value::Array(entities) => entities,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => Vec::new(),
        })
        .collect();
    sort_by_id(&mut entities);
    entities
}

/// Checks `found` against what the snapshot of `kind` of `scenario` holds on the same stack.
pub(crate) fn same_as(scenario: ScenarioId, kind: SnapshotKind, found: &Value, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let place = context.catalogue.snapshot_of(scenario, kind, context.stack)?;
    let path: PathBuf = place.place.file(&place.name);
    let Some(stored) = place.place.stored_json(&place.name)? else {
        return Err(Mismatch::SameAsUnrecorded { scenario, kind, path }.into());
    };
    match first_difference(&stored, found, "") {
        Some(difference) => Err(Mismatch::SameAsDiffers {
            scenario,
            kind,
            path,
            difference,
        }
        .into()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::expectation_check::files_entities;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    #[test]
    fn the_entities_of_every_file_are_compared_as_one_list_sorted_by_id() {
        let Value::Object(files) = json!({ "Bus.json": [{ "id": "urn:c" }, { "id": "urn:a" }], "Tram.json": [{ "id": "urn:b" }] }) else {
            panic!("an object")
        };

        assert_eq!(
            Value::Array(files_entities(files)),
            json!([{ "id": "urn:a" }, { "id": "urn:b" }, { "id": "urn:c" }])
        );
    }
}
