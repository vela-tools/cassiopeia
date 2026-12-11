use crate::http_retry::retry_after::RetryAfter;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::sleep,
    time::Duration,
};

/// The default number of attempts a request gets before a transient answer is taken as final. Three
/// attempts wait 1s and then 2s between them, or as long as the server asks up to
/// [`MAX_RETRY_AFTER`], which bounds the time one request can block.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 3;

/// The ceiling on the backoff delay between retries.
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// The longest `Retry-After` waited out before the next attempt. It covers a server that limits
/// requests per minute, and is twice the longest backoff.
pub const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);

/// The slice a backoff sleeps in, so shutdown is observed promptly mid-wait.
const SLEEP_SLICE: Duration = Duration::from_millis(100);

/// Why an interruptible backoff sleep returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackoffSleep {
    /// The full backoff elapsed.
    Completed,
    /// Shutdown was observed before the backoff elapsed, or as it elapsed.
    ShutdownRequested,
}

/// A server answered that a request may succeed later, and asked in `Retry-After` for a longer wait
/// before the next attempt than [`MAX_RETRY_AFTER`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "the answer asks for a wait of {} s before the next request, longer than the {} s Cassiopeia waits",
    .asked.delay().as_secs(),
    MAX_RETRY_AFTER.as_secs()
)]
pub struct RetryAfterTooLong {
    /// The wait the server asked for.
    asked: RetryAfter,
}

/// Exponential backoff: 1s, 2s, 4s, …, capped at 30s. `attempt` is the 1-based retry count.
#[must_use]
pub fn backoff_delay(attempt: u32) -> Duration {
    let shift = attempt.saturating_sub(1).min(30);
    let seconds = 1_u64.checked_shl(shift).unwrap_or(u64::MAX);
    Duration::from_secs(seconds).min(MAX_BACKOFF)
}

/// The wait before the next attempt: the backoff for `attempt`, or the wait the server asked for in
/// `Retry-After` when that is longer. RFC 9110 section 10.2.3 lets a server name the least time a
/// client should wait, so a shorter backoff never cuts it short, and the backoff cap does not apply.
///
/// # Errors
///
/// Returns [`RetryAfterTooLong`] when the server asked for a longer wait than [`MAX_RETRY_AFTER`].
/// Asking sooner would ignore the server, and waiting would let one answer stall the run for as long
/// as the server likes, so there is no next attempt and the answer is final.
pub fn retry_delay(attempt: u32, retry_after: Option<RetryAfter>) -> Result<Duration, RetryAfterTooLong> {
    let backoff = backoff_delay(attempt);
    match retry_after {
        Some(asked) if asked.delay() > MAX_RETRY_AFTER => Err(RetryAfterTooLong { asked }),
        Some(asked) => Ok(backoff.max(asked.delay())),
        None => Ok(backoff),
    }
}

/// Sleeps in short increments, returning early if shutdown is observed mid-sleep.
///
/// Shutdown is checked once more as the sleep ends, so one requested during the last increment is
/// observed too, and what the caller does after the sleep is not done.
pub fn sleep_or_shutdown(duration: Duration, shutdown: &AtomicBool) -> BackoffSleep {
    let mut remaining = duration;
    loop {
        if shutdown.load(Ordering::Acquire) {
            return BackoffSleep::ShutdownRequested;
        }
        if remaining.is_zero() {
            return BackoffSleep::Completed;
        }
        let slice = remaining.min(SLEEP_SLICE);
        sleep(slice);
        remaining = remaining.saturating_sub(slice);
    }
}

#[cfg(test)]
mod tests {
    use crate::http_retry::{
        backoff::{BackoffSleep, MAX_RETRY_AFTER, RetryAfterTooLong, backoff_delay, retry_delay, sleep_or_shutdown},
        retry_after::RetryAfter,
    };
    use pretty_assertions::assert_eq;
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        thread::{self, sleep},
        time::Duration,
    };

    #[test]
    fn backoff_grows_then_caps_at_thirty_seconds() {
        assert_eq!(backoff_delay(1), Duration::from_secs(1));
        assert_eq!(backoff_delay(2), Duration::from_secs(2));
        assert_eq!(backoff_delay(6), Duration::from_secs(30));
        assert_eq!(backoff_delay(u32::MAX), Duration::from_secs(30));
    }

    #[test]
    fn without_a_retry_after_the_wait_is_the_backoff() {
        assert_eq!(retry_delay(2, None), Ok(Duration::from_secs(2)));
    }

    #[test]
    fn a_longer_retry_after_outlasts_the_backoff_and_its_cap() {
        assert_eq!(retry_delay(1, Some(RetryAfter::new(Duration::from_secs(45)))), Ok(Duration::from_secs(45)));
    }

    #[test]
    fn a_shorter_retry_after_never_cuts_the_backoff_short() {
        assert_eq!(retry_delay(3, Some(RetryAfter::new(Duration::from_secs(1)))), Ok(Duration::from_secs(4)));
    }

    #[test]
    fn a_retry_after_of_exactly_the_limit_is_waited_out() {
        assert_eq!(retry_delay(1, Some(RetryAfter::new(MAX_RETRY_AFTER))), Ok(MAX_RETRY_AFTER));
    }

    #[test]
    fn a_retry_after_past_the_limit_leaves_no_next_attempt() {
        let asked = RetryAfter::new(MAX_RETRY_AFTER + Duration::from_secs(1));

        assert_eq!(retry_delay(1, Some(asked)), Err(RetryAfterTooLong { asked }));
    }

    #[test]
    fn a_retry_after_too_long_names_the_wait_asked_for_and_the_limit() {
        let refusal = RetryAfterTooLong {
            asked: RetryAfter::new(Duration::from_secs(u64::MAX)),
        };

        assert_eq!(
            refusal.to_string(),
            "the answer asks for a wait of 18446744073709551615 s before the next request, longer than the 60 s Cassiopeia waits"
        );
    }

    #[test]
    fn a_requested_shutdown_ends_the_wait_at_once() {
        let shutdown = AtomicBool::new(true);

        assert_eq!(sleep_or_shutdown(Duration::from_secs(30), &shutdown), BackoffSleep::ShutdownRequested);
    }

    #[test]
    fn a_shutdown_requested_during_the_last_increment_is_observed() {
        let shutdown = AtomicBool::new(false);

        let slept = thread::scope(|scope| {
            scope.spawn(|| {
                sleep(Duration::from_millis(10));
                shutdown.store(true, Ordering::Release);
            });
            sleep_or_shutdown(Duration::from_millis(100), &shutdown)
        });

        assert_eq!(slept, BackoffSleep::ShutdownRequested);
    }

    #[test]
    fn a_zero_backoff_completes_without_sleeping() {
        let shutdown = AtomicBool::new(false);

        assert_eq!(sleep_or_shutdown(Duration::ZERO, &shutdown), BackoffSleep::Completed);
    }
}
