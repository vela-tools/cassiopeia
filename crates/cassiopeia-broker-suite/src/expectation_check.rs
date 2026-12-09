//! Checking what a run did against what it expects.

use crate::{
    broker_ids::{IdsCheck, first_few},
    catalogue::{Catalogue, SnapshotKind},
    command::CommandOutcome,
    diagnostics::reason_codes,
    expectation::{Expectation, FilesExpectation, TextExpectation, missing_text},
    harness_error::HarnessError,
    ld_broker::{LdExpectation, ld_entities},
    mismatch::{Mismatch, OutputStream},
    normalisation::Normalisation,
    recorder::{RecordedRequest, journalled, journalled_requests, recorded_requests},
    request_expectation::{RequestMatch, RequestsExpectation},
    scenario_id::ScenarioId,
    service::Service,
    snapshot_check::SnapshotPlace,
    span::Span,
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

/// Checks what a run did against `expect`: a command's outcome when the run ran one, then the files,
/// the ids written, the trial's other folder, what Andromeda holds, the journal and the provider.
pub(crate) fn check(expect: &Expectation, outcome: Option<&CommandOutcome>, run: &RunRecord<'_>, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    if let Some(outcome) = outcome {
        check_outcome(expect, outcome, context)?;
    }
    if let Some(files) = &expect.files {
        check_files(files, run.out, context)?;
    }
    if let Some(ids) = run.ids {
        let log = context.folder.join(format!("run-{}.lasting.txt", run.number));
        ids.check(context.client, context.tenant, &written_files(run.out)?, &log)?;
    }
    if let Some(folder) = &expect.folder {
        let documents = folder_documents(&context.folder.join(&folder.path))?;
        context.place.assert_json(&folder.snapshot, &Value::Object(documents));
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

/// Checks a command's exit status, the reasons its summary counts, and what it printed.
fn check_outcome(expect: &Expectation, outcome: &CommandOutcome, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    if outcome.status != Some(expect.exit) {
        return Err(Mismatch::Exit {
            expected: expect.exit,
            found: outcome.status_text(),
        }
        .into());
    }
    let found = reason_codes(&outcome.stderr);
    let expected = expect.diagnostics.on(context.stack.traits());
    if found.iter().collect::<BTreeSet<_>>() != expected {
        let joined = |codes: &mut dyn Iterator<Item = String>| codes.collect::<Vec<_>>().join(", ");
        return Err(Mismatch::Diagnostics {
            expected: joined(&mut expected.iter().map(ToString::to_string)),
            found: joined(&mut found.iter().map(ToString::to_string)),
        }
        .into());
    }
    let streams = [
        (OutputStream::Stdout, &expect.stdout, &outcome.stdout),
        (OutputStream::Stderr, &expect.stderr, &outcome.stderr),
    ];
    for (stream, expected, printed) in streams {
        let printed = context.normalisation.text(printed);
        match expected {
            Some(TextExpectation::Snapshot(name)) => context.place.assert_text(name, &printed),
            Some(TextExpectation::Contains(texts)) => {
                if let Some(text) = missing_text(texts, &printed) {
                    return Err(Mismatch::TextMissing {
                        stream,
                        // The failure outlives the expectation it quotes.
                        text: text.clone(),
                    }
                    .into());
                }
            }
            None => {}
        }
    }
    Ok(())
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
    let entities = ld_entities(context.client, context.tenant)?;
    match expected {
        LdExpectation::Empty if entities.is_empty() => Ok(()),
        LdExpectation::Empty => {
            let ids: Vec<&str> = entities.iter().map(id_of).collect();
            Err(Mismatch::LdNotEmpty { ids: first_few(&ids) }.into())
        }
        LdExpectation::Snapshot(name) => {
            context.place.assert_json(name, &context.normalisation.json(Value::Array(entities)));
            Ok(())
        }
        LdExpectation::SameAsFiles => {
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

/// Checks the requests the recorder journalled for the trial during the run: a snapshot and a
/// comparison with another scenario's after normalisation, a pattern as journalled.
fn check_requests(expected: &RequestsExpectation, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let normalised = || -> Result<Value, HarnessError> {
        let recorded = recorded_requests(context.client, Some(context.tenant), context.normalisation)?;
        serde_json::to_value(&recorded).map_err(|source| HarnessError::AnswerJson {
            url: "the recorder's journal".to_owned(),
            source,
        })
    };
    let as_journalled = || journalled_requests(context.client, Some(context.tenant));
    match expected {
        RequestsExpectation::Snapshot(name) => {
            context.place.assert_json(name, &normalised()?);
            Ok(())
        }
        RequestsExpectation::SameAs(scenario) => same_as(*scenario, SnapshotKind::Requests, &normalised()?, context),
        RequestsExpectation::Exactly(matches) => {
            let recorded = as_journalled()?;
            requests_match(matches, &recorded, recorded.len() == matches.len())
        }
        RequestsExpectation::EndsWith(matches) => {
            let recorded = as_journalled()?;
            let tail = recorded.get(recorded.len().saturating_sub(matches.len())..).unwrap_or_default();
            requests_match(matches, tail, tail.len() == matches.len())
        }
        RequestsExpectation::Apart(least) => requests_apart(*least, context),
        RequestsExpectation::Excludes(pattern) => match as_journalled()?.into_iter().find(|request| pattern.matches(&request.url)) {
            Some(request) => Err(Mismatch::RequestPresent {
                pattern: pattern.to_string(),
                url: request.url,
            }
            .into()),
            None => Ok(()),
        },
        RequestsExpectation::Includes(pattern) => {
            let recorded = as_journalled()?;
            if recorded.iter().any(|request| pattern.matches(&request.url)) {
                return Ok(());
            }
            Err(Mismatch::RequestAbsent {
                pattern: pattern.to_string(),
                found: recorded.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"),
            }
            .into())
        }
    }
}

/// Checks that every journalled request of the trial was received at least `least` after the one
/// before it.
fn requests_apart(least: Span, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let events = journalled(context.client, Some(context.tenant))?;
    let least = least.duration().as_millis();
    let close = events.windows(2).find_map(|pair| match pair {
        [earlier, later] => {
            let apart = later.request.logged_date.saturating_sub(earlier.request.logged_date);
            (u128::from(apart) < least).then_some((earlier, later, apart))
        }
        _ => None,
    });
    match close {
        Some((earlier, later, apart)) => Err(Mismatch::RequestsTooClose {
            earlier: context.normalisation.url(&earlier.request.url),
            later: context.normalisation.url(&later.request.url),
            apart,
            least,
        }
        .into()),
        None => Ok(()),
    }
}

/// Checks that `recorded` are the requests `matches` describe, one for one.
fn requests_match(matches: &[RequestMatch], recorded: &[RecordedRequest], same_length: bool) -> Result<(), TrialCause> {
    let each_matches = matches.iter().zip(recorded).all(|(expected, request)| {
        request.method == expected.method.to_string() && expected.url.matches(&request.url) && request.status == Some(expected.status)
    });
    if same_length && each_matches {
        return Ok(());
    }
    let lines = |items: &mut dyn Iterator<Item = String>| items.collect::<Vec<_>>().join("\n");
    Err(Mismatch::RequestsDiffer {
        expected: lines(&mut matches.iter().map(|request| format!("{} {} {}", request.method, request.url, request.status))),
        found: lines(&mut recorded.iter().map(ToString::to_string)),
    }
    .into())
}

/// Checks `found` against what the snapshot of `kind` of `scenario` holds on the same stack.
fn same_as(scenario: ScenarioId, kind: SnapshotKind, found: &Value, context: &CheckContext<'_>) -> Result<(), TrialCause> {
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
