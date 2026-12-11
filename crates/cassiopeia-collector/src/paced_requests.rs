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
    /// The next request's turn counts from the end of this one's answer, whether it succeeded or
    /// failed; a wait the run's stop cuts short sends nothing.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Interrupted`] when the run is stopped during the wait, and every
    /// error [`Downloader::fetch`] returns, which name `request`.
    pub(crate) fn send(&mut self, request: &Url, headers: &RequestHeaders) -> Result<FetchedBody, CollectorError> {
        self.stop.wait_turn(&self.pacing)?;
        // The downloader names the URL in a failure, while the read keeps the URL it asked for, to
        // resolve a next link against or to name a body it cannot read. A request holds no secret: a
        // service root or an API root reads none from the environment, and the server wrote the rest.
        let answer = self.downloader.fetch(&MaskedUrl::plain(request.clone()), headers);
        self.pacing.record_answer();
        answer
    }
}

#[cfg(test)]
mod tests {
    use crate::{downloader::Downloader, paced_requests::PacedRequests, stop_check::StopCheck, test_collection::RUNNING};
    use cassiopeia_common::{masked_url::MaskedUrl, max_body_size::MaxBodySize, request_header::RequestHeaders, user_agent::UserAgent};
    use cassiopeia_paged_read::request_delay::RequestDelay;
    use std::{
        sync::{Arc, OnceLock},
        thread,
        time::{Duration, Instant},
    };
    use url::Url;

    #[test]
    fn a_server_receives_the_next_request_no_sooner_than_the_delay_after_it_answered() {
        let mut server = mockito::Server::new();
        let answered = Arc::new(OnceLock::new());
        let arrived = Arc::new(OnceLock::new());
        // The server's own instants, the end of the first answer and the arrival of the second
        // request, which its handlers set and the test reads.
        let answer_end = Arc::clone(&answered);
        let first = server
            .mock("GET", "/first")
            .with_chunked_body(move |body| {
                body.write_all(b"[]")?;
                // An answer that takes twice the delay, which a wait counted from the request spends.
                thread::sleep(Duration::from_millis(100));
                answer_end.get_or_init(Instant::now);
                Ok(())
            })
            .expect(1)
            .create();
        let next_arrival = Arc::clone(&arrived);
        let second = server
            .mock("GET", "/second")
            .with_body_from_request(move |_| {
                next_arrival.get_or_init(Instant::now);
                b"[]".to_vec()
            })
            .expect(1)
            .create();
        let downloader = Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::default(),
            MaxBodySize::default(),
            &RUNNING,
        );
        let root = Url::parse(&server.url()).unwrap();
        let (first_request, second_request) = (root.join("/first").unwrap(), root.join("/second").unwrap());
        let delay = RequestDelay::try_from(Duration::from_millis(50)).unwrap();
        let mut requests = PacedRequests::new(downloader, Some(delay), StopCheck::new(MaskedUrl::plain(root), &RUNNING));

        requests.send(&first_request, &RequestHeaders::default()).unwrap();
        requests.send(&second_request, &RequestHeaders::default()).unwrap();

        first.assert();
        second.assert();
        let gap = arrived.get().unwrap().duration_since(*answered.get().unwrap());
        assert!(gap >= Duration::from_millis(50), "the second request arrived {gap:?} after the first answer");
    }
}
