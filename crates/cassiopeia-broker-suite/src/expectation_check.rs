//! Checking what a run did against what it expects.

use crate::{
    broker_ids::check_ids,
    catalogue::{Catalogue, SnapshotKind},
    command::CommandOutcome,
    diagnostics::reason_codes,
    expectation::{Expectation, FilesExpectation, TextExpectation},
    harness_error::HarnessError,
    mismatch::{Mismatch, OutputStream},
    normalisation::Normalisation,
    recorder::{RecordedRequest, journalled, recorded_requests},
    request_expectation::{RequestMatch, RequestsExpectation},
    scenario_id::ScenarioId,
    service::Service,
    snapshot_check::SnapshotPlace,
    span::Span,
    stack::Stack,
    stack_client::StackClient,
    tenant::Tenant,
    trial_failure::TrialCause,
    wiremock::count,
    written_files::written_files,
    written_folder::folder_documents,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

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
    /// The trial's output folder.
    pub(crate) out: &'t Path,
    /// The trial's replacements.
    pub(crate) normalisation: &'t Normalisation,
    /// Where the scenario keeps its snapshots on the stack.
    pub(crate) place: &'t SnapshotPlace,
}

/// Checks what a run did against `expect`: a command's outcome when the run ran one, then the files,
/// the ids written, the trial's other folder, the journal and the provider.
pub(crate) fn check(expect: &Expectation, outcome: Option<&CommandOutcome>, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    if let Some(outcome) = outcome {
        check_outcome(expect, outcome, context)?;
    }
    if let Some(files) = &expect.files {
        check_files(files, context)?;
    }
    if expect.ids.is_some() {
        check_ids(context.client, context.tenant, &written_files(context.out)?)?;
    }
    if let Some(folder) = &expect.folder {
        let documents = folder_documents(&context.folder.join(&folder.path))?;
        context.place.assert_json(&folder.snapshot, &Value::Object(documents));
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
            found: outcome.status.map_or_else(|| "a signal".to_owned(), |status| status.to_string()),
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
                if let Some(text) = texts.iter().find(|text| !printed.contains(text.as_str())) {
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

/// Checks what the output folder holds.
fn check_files(expected: &FilesExpectation, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let files = written_files(context.out)?;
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

/// Checks the requests the recorder journalled for the trial.
fn check_requests(expected: &RequestsExpectation, context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let recorded = recorded_requests(context.client, Some(context.tenant), context.normalisation)?;
    let as_value = || {
        serde_json::to_value(&recorded).map_err(|source| HarnessError::AnswerJson {
            url: "the recorder's journal".to_owned(),
            source,
        })
    };
    match expected {
        RequestsExpectation::Snapshot(name) => {
            context.place.assert_json(name, &as_value()?);
            Ok(())
        }
        RequestsExpectation::SameAs(scenario) => same_as(*scenario, SnapshotKind::Requests, &as_value()?, context),
        RequestsExpectation::Exactly(matches) => requests_match(matches, &recorded, recorded.len() == matches.len()),
        RequestsExpectation::EndsWith(matches) => {
            let tail = recorded.get(recorded.len().saturating_sub(matches.len())..).unwrap_or_default();
            requests_match(matches, tail, tail.len() == matches.len())
        }
        RequestsExpectation::Apart(least) => requests_apart(*least, context),
        RequestsExpectation::Excludes(pattern) => match recorded.iter().find(|request| pattern.matches(&request.url)) {
            Some(request) => Err(Mismatch::RequestPresent {
                pattern: pattern.to_string(),
                // The failure outlives the journal it quotes.
                url: request.url.clone(),
            }
            .into()),
            None => Ok(()),
        },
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
    let path = place.place.file(&place.name);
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

/// Where `found` first departs from `expected`, as a JSON pointer and the two values, or `None` when
/// they are equal.
fn first_difference(expected: &Value, found: &Value, at: &str) -> Option<String> {
    match (expected, found) {
        (Value::Object(expected), Value::Object(found)) => {
            let names = expected.keys().chain(found.keys().filter(|name| !expected.contains_key(*name)));
            names.into_iter().find_map(|name| {
                let at = format!("{at}/{name}");
                match (expected.get(name), found.get(name)) {
                    (Some(expected), Some(found)) => first_difference(expected, found, &at),
                    (Some(_), None) => Some(format!("`{at}` is missing")),
                    (None, Some(_)) => Some(format!("`{at}` is more")),
                    (None, None) => None,
                }
            })
        }
        (Value::Array(expected_items), Value::Array(found_items)) if expected_items.len() == found_items.len() => expected_items
            .iter()
            .zip(found_items)
            .enumerate()
            .find_map(|(index, (expected, found))| first_difference(expected, found, &format!("{at}/{index}"))),
        (expected, found) if expected == found => None,
        (expected, found) => Some(format!("`{at}` is {found}, not {expected}")),
    }
}

#[cfg(test)]
mod tests {
    use crate::expectation_check::first_difference;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn the_first_difference_is_named_by_its_pointer() {
        let expected = json!({ "Device.json": [{ "id": "a", "name": "x" }] });

        assert_eq!(first_difference(&expected, &expected, ""), None);
        assert_eq!(
            first_difference(&expected, &json!({ "Device.json": [{ "id": "a", "name": "y" }] }), ""),
            Some("`/Device.json/0/name` is \"y\", not \"x\"".to_owned())
        );
        assert_eq!(
            first_difference(&expected, &json!({ "Device.json": [] }), ""),
            Some("`/Device.json` is [], not [{\"id\":\"a\",\"name\":\"x\"}]".to_owned())
        );
    }
}
