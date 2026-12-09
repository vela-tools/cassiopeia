//! Checking the requests the recorder journalled for a run against what the run expects of them.

use crate::{
    catalogue::SnapshotKind,
    expectation_check::{CheckContext, same_as},
    harness_error::HarnessError,
    mismatch::Mismatch,
    recorder::{RecordedRequest, journalled, journalled_requests, recorded_requests},
    request_expectation::{RequestMatch, RequestsExpectation},
    span::Span,
    trial_failure::TrialCause,
    wiremock::ServeEvent,
};
use serde_json::Value;

/// Checks the requests the recorder journalled for the trial during the run: a snapshot and a
/// comparison with another scenario's after normalisation, a pattern as journalled.
pub(crate) fn check_requests(expected: &RequestsExpectation, context: &CheckContext<'_>) -> Result<(), TrialCause> {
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
        RequestsExpectation::Apart(least) => {
            let events = journalled(context.client, Some(context.tenant))?;
            requests_apart(*least, &events, context)
        }
        RequestsExpectation::SecondAfter(least) => {
            let events = journalled(context.client, Some(context.tenant))?;
            match events.get(..2) {
                Some(first_two) => requests_apart(*least, first_two, context),
                None => Err(Mismatch::RequestsTooFew { least: 2, found: events.len() }.into()),
            }
        }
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

/// Checks that every one of `events` after the first was received at least `least` after the one
/// before it.
fn requests_apart(least: Span, events: &[ServeEvent], context: &CheckContext<'_>) -> Result<(), TrialCause> {
    let least = least.duration().as_millis();
    let close = events.windows(2).find_map(|pair| {
        let [earlier, later] = pair else { return None };
        let apart = later.request.logged_date.saturating_sub(earlier.request.logged_date);
        (u128::from(apart) < least).then_some((earlier, later, apart))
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
