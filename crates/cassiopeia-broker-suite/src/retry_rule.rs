//! The exit status the guide's retry rule gives a read whose broker a step restarted while it ran.
//!
//! A request answered `429` or `5xx`, or not answered at all, is asked again 1s and then 2s later,
//! three attempts in all, and only when the attempts are spent does the read fail, naming the URL of
//! the request ("Retried requests" of the manifest guide). The recorder journals every attempt with
//! the time it was received and the status it was answered with, and the restart step records when
//! the broker did not answer, so the harness reads from the journal which outcome the rule gives,
//! checks that every attempt followed the rule and failed only while the broker was restarting, and
//! the run's exit status and standard error are compared with that outcome.
//!
//! The rule is written down here from the guide on purpose, apart from the code that retries in
//! Cassiopeia: a suite that read its expectation from the code under test would agree with any
//! change of it.

use crate::{load::service_restart::Outage, mismatch::Mismatch, service::Service, wiremock::ServeEvent};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The waits before the second and the third attempt at a request; there is no fourth.
const WAITS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

/// How far a failed attempt may fall outside an outage: the recorder's container stamps a request
/// with its own clock, which can run a little apart from the host's.
const CLOCK_SLACK: Duration = Duration::from_secs(1);

/// The service whose restarts fail a read through the recorder, which proxies every request to it.
const BROKER: Service = Service::Orion;

/// The outcome the rule gives a read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RetryVerdict {
    /// Every request was answered in the end, so the read succeeds.
    Read,
    /// Every attempt at the request of this path and query failed, so the read fails, naming it.
    Failed {
        /// The path and query, as journalled.
        url: String,
    },
}

impl RetryVerdict {
    /// The exit status of a one-shot run the verdict gives.
    pub(crate) const fn status(&self) -> i32 {
        match self {
            RetryVerdict::Read => 0,
            RetryVerdict::Failed { .. } => 1,
        }
    }
}

/// One attempt at a request: when the recorder received it, in milliseconds since the epoch, and the
/// status it was answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Attempt {
    received: u64,
    status: Option<u16>,
}

impl Attempt {
    /// Whether the rule asks the request again after this answer: `429`, `5xx`, or none.
    fn failed(self) -> bool {
        self.status.is_none_or(|status| status == 429 || status >= 500)
    }
}

/// The attempts at one request: journalled requests of one path and query, one after another.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request<'e> {
    url: &'e str,
    attempts: Vec<Attempt>,
}

/// The verdict the rule gives the requests of `events`, journalled oldest first, once each request is
/// checked against the rule and every failed attempt against the restarts of the broker among
/// `outages`, at least one of which the read must have met.
pub(crate) fn retry_verdict(events: &[ServeEvent], outages: &[Outage]) -> Result<RetryVerdict, Mismatch> {
    let restarts: Vec<&Outage> = outages.iter().filter(|outage| outage.service == BROKER).collect();
    let requests = requests(events);
    if !requests.iter().any(|request| request.attempts.iter().any(|attempt| attempt.failed())) {
        return Err(Mismatch::RestartMissed { restarts: restarts.len() });
    }
    let last = requests.len().saturating_sub(1);
    for (index, request) in requests.iter().enumerate() {
        check_request(request, &restarts)?;
        let spent = request.attempts.len() == WAITS.len() + 1 && request.attempts.last().is_some_and(|attempt| attempt.failed());
        match (spent, index == last) {
            (true, true) => return Ok(RetryVerdict::Failed { url: request.url.to_owned() }),
            (true, false) => return Err(broken(request, "the read went on after its attempts at it were spent".to_owned())),
            (false, true | false) => {}
        }
    }
    Ok(RetryVerdict::Read)
}

/// The journalled requests, the attempts at one path and query one after another taken as one.
fn requests(events: &[ServeEvent]) -> Vec<Request<'_>> {
    let mut requests: Vec<Request<'_>> = Vec::new();
    for event in events {
        let attempt = Attempt {
            received: event.request.logged_date,
            status: event.response.as_ref().map(|response| response.status),
        };
        match requests.last_mut() {
            Some(request) if request.url == event.request.url => request.attempts.push(attempt),
            Some(_) | None => requests.push(Request {
                url: &event.request.url,
                attempts: vec![attempt],
            }),
        }
    }
    requests
}

/// Checks that `request` was asked at most three times, again only after a failure and at least the
/// rule's wait later, and failed only within one of `restarts`.
fn check_request(request: &Request<'_>, restarts: &[&Outage]) -> Result<(), Mismatch> {
    let attempts = &request.attempts;
    if attempts.len() > WAITS.len() + 1 {
        return Err(broken(
            request,
            format!("it was asked {} times, not at most {}", attempts.len(), WAITS.len() + 1),
        ));
    }
    for ((earlier, later), least) in attempts.iter().zip(attempts.iter().skip(1)).zip(WAITS) {
        if !earlier.failed() {
            return Err(broken(request, format!("it was asked again after the answer {}", status_text(*earlier))));
        }
        let waited = later.received.saturating_sub(earlier.received);
        if u128::from(waited) < least.as_millis() {
            return Err(broken(
                request,
                format!("an attempt came {waited} ms after the one before it, not at least {} ms", least.as_millis()),
            ));
        }
    }
    if let Some(outside) = attempts.iter().find(|attempt| attempt.failed() && !within_restart(attempt.received, restarts)) {
        return Err(broken(
            request,
            format!(
                "it failed with {} at {} ms since the epoch, outside every restart of `{BROKER}`",
                status_text(*outside),
                outside.received
            ),
        ));
    }
    match attempts.last() {
        Some(last) if last.failed() && attempts.len() <= WAITS.len() => Err(broken(
            request,
            format!(
                "its last attempt failed with {} after {} attempts, and it was not asked again",
                status_text(*last),
                attempts.len()
            ),
        )),
        Some(_) | None => Ok(()),
    }
}

/// Whether `received`, in milliseconds since the epoch, falls within one of `restarts`.
fn within_restart(received: u64, restarts: &[&Outage]) -> bool {
    let millis = |time: SystemTime| time.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let slack = CLOCK_SLACK.as_millis();
    let received = u128::from(received);
    restarts
        .iter()
        .any(|outage| millis(outage.from).saturating_sub(slack) <= received && received <= millis(outage.to).saturating_add(slack))
}

/// An attempt's status as a mismatch names it.
fn status_text(attempt: Attempt) -> String {
    attempt.status.map_or_else(|| "no answer".to_owned(), |status| status.to_string())
}

/// The mismatch of a request that did not follow the rule.
fn broken(request: &Request<'_>, reason: String) -> Mismatch {
    Mismatch::RetryRuleBroken {
        url: request.url.to_owned(),
        reason,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        load::service_restart::Outage,
        mismatch::Mismatch,
        retry_rule::{RetryVerdict, retry_verdict},
        service::Service,
        wiremock::ServeEvent,
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::time::{Duration, UNIX_EPOCH};

    fn event(url: &str, received: u64, status: u16) -> ServeEvent {
        serde_json::from_value(json!({ "request": { "url": url, "method": "GET", "loggedDate": received }, "response": { "status": status } })).unwrap()
    }

    fn outage(service: Service, from: u64, to: u64) -> Outage {
        Outage {
            service,
            from: UNIX_EPOCH + Duration::from_millis(from),
            to: UNIX_EPOCH + Duration::from_millis(to),
        }
    }

    #[test]
    fn a_page_that_fails_twice_within_the_restart_and_is_then_answered_is_read() {
        let events = [
            event("/p1", 0, 200),
            event("/p2", 10_000, 500),
            event("/p2", 11_000, 500),
            event("/p2", 13_000, 200),
            event("/p3", 14_000, 200),
        ];

        assert_eq!(retry_verdict(&events, &[outage(Service::Orion, 9_500, 12_500)]).unwrap(), RetryVerdict::Read);
    }

    #[test]
    fn a_page_that_fails_three_times_fails_the_read_naming_it() {
        let events = [
            event("/p1", 0, 200),
            event("/p2", 10_000, 500),
            event("/p2", 11_000, 500),
            event("/p2", 13_000, 500),
        ];

        let verdict = retry_verdict(&events, &[outage(Service::Orion, 9_500, 20_000)]).unwrap();

        assert_eq!(verdict, RetryVerdict::Failed { url: "/p2".to_owned() });
        assert_eq!(verdict.status(), 1);
    }

    #[test]
    fn an_attempt_too_soon_a_failure_outside_the_restart_or_one_left_unasked_breaks_the_rule() {
        let too_soon = [event("/p2", 10_000, 500), event("/p2", 10_500, 200)];
        let outside = [event("/p2", 30_000, 500), event("/p2", 31_000, 200)];
        let given_up = [event("/p2", 10_000, 500), event("/p2", 11_000, 500)];
        let went_on = [
            event("/p2", 10_000, 500),
            event("/p2", 11_000, 500),
            event("/p2", 13_000, 500),
            event("/p3", 14_000, 200),
        ];
        let restart = [outage(Service::Orion, 9_500, 20_000)];

        assert!(retry_verdict(&too_soon, &restart).is_err());
        assert!(retry_verdict(&outside, &restart).is_err());
        assert!(retry_verdict(&given_up, &restart).is_err());
        assert!(retry_verdict(&went_on, &restart).is_err());
    }

    #[test]
    fn a_read_that_never_met_the_restart_tests_nothing_and_fails() {
        let events = [event("/p1", 0, 200), event("/p2", 1_000, 200)];

        assert!(matches!(
            retry_verdict(&events, &[outage(Service::Orion, 400, 600)]),
            Err(Mismatch::RestartMissed { restarts: 1 })
        ));
    }

    #[test]
    fn a_failure_while_another_service_restarted_breaks_the_rule() {
        let events = [event("/p2", 10_000, 500), event("/p2", 11_000, 200)];

        assert!(retry_verdict(&events, &[outage(Service::Ld, 9_500, 12_500)]).is_err());
    }
}
