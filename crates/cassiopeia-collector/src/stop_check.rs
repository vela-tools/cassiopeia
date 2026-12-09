use crate::{error::CollectorError, request_pacing::RequestPacing};
use cassiopeia_common::{http_retry::backoff::BackoffSleep, masked_url::MaskedUrl};
use std::sync::atomic::{AtomicBool, Ordering};

/// Ends a read made of several requests once the run is being stopped: before each request, and
/// during the wait its pacing asks for between two of them.
///
/// A read it ends fails with [`CollectorError::Interrupted`], which names the read's source, and the
/// collector turns that failure into a stopped collection.
#[derive(Debug)]
pub(crate) struct StopCheck {
    /// The source the read is made from, which the failure of a stopped read names.
    source: MaskedUrl,
    /// The process-wide shutdown flag, set while the run is being stopped.
    shutdown: &'static AtomicBool,
}

impl StopCheck {
    /// The check of a read of `source` that ends it once `shutdown` is set.
    pub(crate) const fn new(source: MaskedUrl, shutdown: &'static AtomicBool) -> StopCheck {
        StopCheck { source, shutdown }
    }

    /// The source the read is made from.
    pub(crate) const fn source(&self) -> &MaskedUrl {
        &self.source
    }

    /// Fails with [`CollectorError::Interrupted`] once the run is being stopped.
    pub(crate) fn ensure_running(&self) -> Result<(), CollectorError> {
        if self.shutdown.load(Ordering::Acquire) {
            return Err(self.interrupted());
        }
        Ok(())
    }

    /// Waits until `pacing` lets the next request go.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Interrupted`] when the run's stop cuts the wait short.
    pub(crate) fn wait_turn(&self, pacing: &RequestPacing) -> Result<(), CollectorError> {
        match pacing.wait_turn(self.shutdown) {
            BackoffSleep::Completed => Ok(()),
            BackoffSleep::ShutdownRequested => Err(self.interrupted()),
        }
    }

    /// The failure of a read the run's stop ended.
    fn interrupted(&self) -> CollectorError {
        CollectorError::Interrupted {
            // The error owns the source, while the check keeps its own for the read's next request.
            url: Box::new(self.source.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{error::CollectorError, request_pacing::RequestPacing, stop_check::StopCheck};
    use cassiopeia_common::masked_url::MaskedUrl;
    use cassiopeia_paged_read::request_delay::RequestDelay;
    use pretty_assertions::assert_eq;
    use std::{sync::atomic::AtomicBool, time::Duration};
    use url::Url;

    static RUNNING: AtomicBool = AtomicBool::new(false);
    static STOPPING: AtomicBool = AtomicBool::new(true);

    fn source() -> MaskedUrl {
        MaskedUrl::plain(Url::parse("https://h.example/v1.1").unwrap())
    }

    /// The source a failure names, when it is the failure of a stopped read.
    fn stopped_source(error: CollectorError) -> MaskedUrl {
        let CollectorError::Interrupted { url } = error else {
            panic!("expected a stopped read, got {error}");
        };
        *url
    }

    #[test]
    fn a_read_the_run_does_not_stop_goes_on() {
        let check = StopCheck::new(source(), &RUNNING);

        assert!(check.ensure_running().is_ok());
        assert!(check.wait_turn(&RequestPacing::new(None)).is_ok());
    }

    #[test]
    fn a_read_of_a_run_being_stopped_fails_as_stopped_naming_its_source() {
        let check = StopCheck::new(source(), &STOPPING);

        assert_eq!(stopped_source(check.ensure_running().unwrap_err()), source());
    }

    #[test]
    fn a_stop_during_the_wait_between_two_requests_fails_the_read_as_stopped() {
        let check = StopCheck::new(source(), &STOPPING);
        let mut pacing = RequestPacing::new(Some(RequestDelay::try_from(Duration::from_secs(5)).unwrap()));
        check.wait_turn(&pacing).unwrap();
        pacing.record_answer();

        assert_eq!(stopped_source(check.wait_turn(&pacing).unwrap_err()), source());
    }
}
