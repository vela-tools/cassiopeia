//! A request a scenario sends to the stack, and what its answer must be.

use crate::{load::Loader, mismatch::Mismatch, request_step::RequestStep, span::Span, stack_client::StackRequest, trial_failure::TrialCause};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    thread::sleep,
    time::{Duration, Instant},
};

/// The wait between two sends of a request that must be answered as expected within a span.
const RESEND_INTERVAL: Duration = Duration::from_millis(200);

/// Sends the step's request and checks its answer: its status, and the entities it must hold. A step
/// with a span to answer within is sent again while its answer is not yet as expected.
pub(crate) fn send_checked(loader: &Loader<'_>, step: &RequestStep) -> Result<(), TrialCause> {
    answered_within(step.within, || send_once(loader, step))
}

/// Runs `attempt` once, or, given `within`, again after each mismatch until it passes or the span has
/// passed, and returns its last outcome. A failure of the harness ends it at once.
fn answered_within(within: Option<Span>, mut attempt: impl FnMut() -> Result<(), TrialCause>) -> Result<(), TrialCause> {
    let Some(within) = within else {
        return attempt();
    };
    let deadline = Instant::now() + within.duration();
    loop {
        match attempt() {
            Err(TrialCause::Mismatch(_)) if Instant::now() < deadline => sleep(RESEND_INTERVAL),
            outcome @ (Ok(()) | Err(TrialCause::Mismatch(_) | TrialCause::Harness(_))) => return outcome,
        }
    }
}

/// Sends the step's request once and checks its answer.
fn send_once(loader: &Loader<'_>, step: &RequestStep) -> Result<(), TrialCause> {
    let tenancy = loader.tenancy(&step.tenant, step.service_path.as_ref())?;
    let path = loader.placeholders.expand(&step.path);
    let headers = step
        .headers
        .iter()
        // The request owns its headers, whose values are expanded anew.
        .map(|(name, value)| (name.clone(), loader.placeholders.expand(value)))
        .collect();
    let body = step.body.as_ref().map(|body| loader.placeholders.expand_value(body));
    let request = StackRequest {
        service: step.target,
        method: step.method,
        path: &path,
        tenancy: &tenancy,
        headers: &headers,
        body: body.as_ref(),
    };
    let answer = loader.client.send(&request)?;
    if answer.status != step.status {
        return Err(Mismatch::AnswerStatus {
            url: answer.url,
            expected: step.status,
            found: answer.status,
            body: answer.body,
        }
        .into());
    }
    let Some(holds) = &step.holds else {
        return Ok(());
    };
    let entities = answer.json()?;
    let ids: BTreeSet<&str> = entities
        .as_array()
        .map(|entities| entities.iter().filter_map(|entity| entity.get("id").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    if holds.admits(&ids) {
        return Ok(());
    }
    Err(Mismatch::AnswerIds {
        url: answer.url,
        // The failure outlives the step it reports.
        expected: holds.clone(),
        found: ids.into_iter().collect::<Vec<_>>().join(", "),
    }
    .into())
}

#[cfg(test)]
mod tests {
    use crate::{harness_error::HarnessError, load::stack_request::answered_within, mismatch::Mismatch, span::Span, trial_failure::TrialCause};
    use pretty_assertions::assert_eq;

    fn mismatch() -> TrialCause {
        Mismatch::IdWrittenTwice { id: "v-0001".to_owned() }.into()
    }

    fn span(text: &str) -> Span {
        Span::try_from(text.to_owned()).unwrap()
    }

    #[test]
    fn a_request_without_a_span_is_sent_once() {
        let mut attempts = 0;

        let outcome = answered_within(None, || {
            attempts += 1;
            Err(mismatch())
        });

        assert!(matches!(outcome, Err(TrialCause::Mismatch(_))));
        assert_eq!(attempts, 1);
    }

    #[test]
    fn a_mismatch_is_sent_again_until_the_answer_is_as_expected() {
        let mut attempts = 0;

        let outcome = answered_within(Some(span("30s")), || {
            attempts += 1;
            if attempts < 3 { Err(mismatch()) } else { Ok(()) }
        });

        assert!(outcome.is_ok());
        assert_eq!(attempts, 3);
    }

    #[test]
    fn the_last_mismatch_fails_once_the_span_has_passed() {
        let outcome = answered_within(Some(span("300ms")), || Err(mismatch()));

        assert!(matches!(outcome, Err(TrialCause::Mismatch(Mismatch::IdWrittenTwice { .. }))));
    }

    #[test]
    fn a_failure_of_the_harness_is_not_sent_again() {
        let mut attempts = 0;

        let outcome = answered_within(Some(span("30s")), || {
            attempts += 1;
            Err(HarnessError::ConcurrentPanicked.into())
        });

        assert!(matches!(outcome, Err(TrialCause::Harness(_))));
        assert_eq!(attempts, 1);
    }
}
