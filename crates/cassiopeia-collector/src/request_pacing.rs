use cassiopeia_common::http_retry::backoff::{BackoffSleep, sleep_or_shutdown};
use cassiopeia_paged_read::request_delay::RequestDelay;
use std::{sync::atomic::AtomicBool, time::Instant};

/// Spaces the requests of one cycle so a server receives none sooner than `delay` after it answered
/// the one before, so a read spares its server a burst.
///
/// The wait counts from the answer, not from the request: a request's time in transit can only make
/// the server receive the next one later, never sooner.
#[derive(Debug)]
pub(crate) struct RequestPacing {
    /// The least time between an answer and the next request; none when `None`.
    delay: Option<RequestDelay>,
    /// When the cycle's previous request was answered; `None` before its first answer.
    answered: Option<Instant>,
}

impl RequestPacing {
    /// Pacing for a cycle that has sent no request yet.
    pub(crate) const fn new(delay: Option<RequestDelay>) -> RequestPacing {
        RequestPacing { delay, answered: None }
    }

    /// Waits until `delay` has passed since the cycle's previous request was answered, if one was.
    ///
    /// Returns [`BackoffSleep::ShutdownRequested`] when `shutdown` cut the wait short.
    pub(crate) fn wait_turn(&self, shutdown: &AtomicBool) -> BackoffSleep {
        match (self.delay, self.answered) {
            (Some(delay), Some(answered)) => sleep_or_shutdown(delay.get().saturating_sub(answered.elapsed()), shutdown),
            (Some(_) | None, None) | (None, Some(_)) => BackoffSleep::Completed,
        }
    }

    /// Counts the cycle's latest request as answered now, so the next one waits `delay` from here.
    pub(crate) fn record_answer(&mut self) {
        self.answered = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use crate::request_pacing::RequestPacing;
    use cassiopeia_common::http_retry::backoff::BackoffSleep;
    use cassiopeia_paged_read::request_delay::RequestDelay;
    use pretty_assertions::assert_eq;
    use std::{
        sync::atomic::AtomicBool,
        thread,
        time::{Duration, Instant},
    };

    static RUNNING: AtomicBool = AtomicBool::new(false);
    static STOPPING: AtomicBool = AtomicBool::new(true);

    fn pacing(delay: Duration) -> RequestPacing {
        RequestPacing::new(Some(RequestDelay::try_from(delay).unwrap()))
    }

    #[test]
    fn the_first_request_does_not_wait() {
        let started = Instant::now();

        assert_eq!(pacing(Duration::from_secs(5)).wait_turn(&RUNNING), BackoffSleep::Completed);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_later_request_waits_the_delay() {
        let mut pacing = pacing(Duration::from_millis(50));
        pacing.wait_turn(&RUNNING);
        pacing.record_answer();
        let started = Instant::now();

        pacing.wait_turn(&RUNNING);

        assert!(started.elapsed() >= Duration::from_millis(40), "waited {:?}", started.elapsed());
    }

    #[test]
    fn the_delay_counts_from_the_previous_answer() {
        let mut pacing = pacing(Duration::from_millis(50));
        pacing.wait_turn(&RUNNING);
        // The time the server takes to answer, which a wait counted from the request would spend.
        thread::sleep(Duration::from_millis(30));
        pacing.record_answer();
        let started = Instant::now();

        pacing.wait_turn(&RUNNING);

        assert!(started.elapsed() >= Duration::from_millis(40), "waited {:?}", started.elapsed());
    }

    #[test]
    fn a_stop_cuts_the_wait_short() {
        let mut pacing = pacing(Duration::from_secs(5));
        pacing.wait_turn(&STOPPING);
        pacing.record_answer();

        assert_eq!(pacing.wait_turn(&STOPPING), BackoffSleep::ShutdownRequested);
    }

    #[test]
    fn without_a_delay_no_request_waits() {
        let mut pacing = RequestPacing::new(None);
        pacing.wait_turn(&RUNNING);
        pacing.record_answer();
        let started = Instant::now();

        pacing.wait_turn(&RUNNING);

        assert!(started.elapsed() < Duration::from_millis(40));
    }
}
