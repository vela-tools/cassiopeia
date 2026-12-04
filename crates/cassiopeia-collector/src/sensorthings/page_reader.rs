use crate::{downloader::Downloader, error::CollectorError, paced_requests::PacedRequests, stop_check::StopCheck};
use cassiopeia_common::{masked_url::MaskedUrl, request_header::RequestHeaders};
use cassiopeia_paged_read::request_delay::RequestDelay;
use cassiopeia_sensorthings::{paging::page::Page, service_root::ServiceRoot};
use std::sync::atomic::AtomicBool;
use url::Url;

/// Reads the pages of one cycle from a SensorThings server, one request at a time and spaced as the
/// input's settings ask.
pub(crate) struct PageReader {
    /// The server's service root, which every next link is kept on and a reached limit names.
    root: ServiceRoot,
    /// The cycle's requests, sent one at a time through the downloader, with the input's headers,
    /// and spaced as the input's settings ask.
    requests: PacedRequests,
}

impl PageReader {
    /// A reader of `root`'s pages through `downloader`, waiting `delay` between requests, that stops
    /// once `shutdown` is set.
    pub(crate) fn new(root: ServiceRoot, downloader: Downloader, delay: Option<RequestDelay>, shutdown: &'static AtomicBool) -> PageReader {
        // The stop check names the root, while the reader keeps its own. A service root reads no
        // secret from the environment.
        let stop = StopCheck::new(MaskedUrl::plain(root.url().clone()), shutdown);
        PageReader {
            root,
            requests: PacedRequests::new(downloader, delay, stop),
        }
    }

    /// The service root the pages are read from.
    pub(crate) const fn root(&self) -> &ServiceRoot {
        &self.root
    }

    /// The check that ends the read once the run is being stopped.
    pub(crate) const fn stop(&self) -> &StopCheck {
        self.requests.stop()
    }

    /// Requests the page at `url`, once its turn in the cycle has come, and reads its body.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Interrupted`] when the run is stopped during the wait, every error
    /// [`Downloader::fetch`] returns, which name `url`, and [`CollectorError::PageUnreadable`] for a
    /// body that is no page of a collection.
    pub(crate) fn read(&mut self, url: &Url) -> Result<Page, CollectorError> {
        let fetched = self.requests.send(url, &RequestHeaders::default())?;
        Page::from_body(fetched.bytes()).map_err(|source| CollectorError::PageUnreadable {
            // The error owns the URL, while the traversal keeps the one it asked for.
            url: Box::new(url.clone()),
            source,
        })
    }
}
