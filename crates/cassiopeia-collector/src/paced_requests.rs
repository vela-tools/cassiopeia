use crate::{downloader::Downloader, error::CollectorError, fetched_body::FetchedBody, request_pacing::RequestPacing, stop_check::StopCheck};
use cassiopeia_common::{masked_url::MaskedUrl, request_header::RequestHeaders};
use cassiopeia_paged_read::request_delay::RequestDelay;
use url::Url;

/// Sends the requests of one cycle's read one at a time, each once its turn has come, through the
/// downloader, which sends the input's headers with each, and ends the read once the run is being
/// stopped.
pub(crate) struct PacedRequests {
    /// The downloader every request is sent through, with the input's headers.
    downloader: Downloader,
    /// The spacing between the cycle's requests.
    pacing: RequestPacing,
    /// The check that ends the read once the run is being stopped.
    stop: StopCheck,
}

impl PacedRequests {
    /// The requests of a read sent through `downloader`, at least `delay` apart, which `stop` ends
    /// once the run is being stopped.
    pub(crate) const fn new(downloader: Downloader, delay: Option<RequestDelay>, stop: StopCheck) -> PacedRequests {
        PacedRequests {
            downloader,
            pacing: RequestPacing::new(delay),
            stop,
        }
    }

    /// The check that ends the read once the run is being stopped.
    pub(crate) const fn stop(&self) -> &StopCheck {
        &self.stop
    }

    /// Sends `request` with `headers` beside the input's own, once its turn in the cycle has come,
    /// and returns the body the server answered with.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Interrupted`] when the run is stopped during the wait, and every
    /// error [`Downloader::fetch`] returns, which name `request`.
    pub(crate) fn send(&mut self, request: &Url, headers: &RequestHeaders) -> Result<FetchedBody, CollectorError> {
        self.stop.wait_turn(&mut self.pacing)?;
        // The downloader names the URL in a failure, while the read keeps the URL it asked for, to
        // resolve a next link against or to name a body it cannot read. A request holds no secret: a
        // service root or an API root reads none from the environment, and the server wrote the rest.
        self.downloader.fetch(&MaskedUrl::plain(request.clone()), headers)
    }
}
