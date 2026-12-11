use crate::{
    body_read::{AnsweredBody, read_body},
    downloaded_file::DownloadedFile,
    error::{CollectorError, ERROR_BODY_CAP},
    fetched_body::FetchedBody,
    oversize::RaiseMaximum,
    redirect::follower::RedirectFollower,
};
use cassiopeia_common::{
    http_retry::{
        backoff::{BackoffSleep, DEFAULT_MAX_ATTEMPTS, backoff_delay, retry_delay, sleep_or_shutdown},
        retry_after::RetryAfter,
        transient_status::is_transient,
    },
    masked_url::MaskedUrl,
    max_body_size::MaxBodySize,
    request_header::RequestHeaders,
    user_agent::UserAgent,
};
use http::StatusCode;
use mediatype::MediaTypeBuf;
use reqwest::header::CONTENT_TYPE;
use std::{
    io::{ErrorKind, Result as IoResult, Write},
    path::Path,
    sync::atomic::AtomicBool,
};
use tempfile::NamedTempFile;
use tracing::debug;

/// Fetches remote sources over HTTP, announcing every request with one fixed `User-Agent`,
/// attaching the same user-supplied headers to each request to the origin it is meant for, and
/// reading no response body past one maximum.
///
/// The HTTP clients are built on first use rather than at construction: a blocking reqwest client
/// eagerly spawns its own runtime thread, and a run whose sources are all local files never reaches
/// the network.
pub struct Downloader {
    /// Sends each request and follows its redirects, carrying the user-supplied headers, typically the
    /// source's API key, within the origin alone.
    follower: RedirectFollower,
    /// The most bytes one response body may hold.
    maximum: MaxBodySize,
    /// The process-wide shutdown flag, which ends a wait between attempts.
    shutdown: &'static AtomicBool,
}

/// One answer a server gave to a download request, its body read up to the maximum, a success's
/// into a store of type `S`.
struct Answer<S> {
    /// The status the server answered with.
    status: StatusCode,
    /// The URL the answer was served from after any redirects, masked as the requested one is.
    served_from: MaskedUrl,
    /// The media type the server declared, when it declared one that parses.
    content_type: Option<MediaTypeBuf>,
    /// The least wait the server asked for before the next request.
    retry_after: Option<RetryAfter>,
    /// The body: the resource on a success, the server's explanation otherwise.
    body: AnsweredBody<S>,
}

impl Downloader {
    /// Creates a downloader that identifies itself as `user_agent`, attaches `headers` to every
    /// request to the origin it is meant for, reads no response body past `maximum`, stops waiting to
    /// retry once `shutdown` is set, and has not yet touched the network.
    #[must_use]
    pub const fn new(user_agent: UserAgent, headers: RequestHeaders, maximum: MaxBodySize, shutdown: &'static AtomicBool) -> Downloader {
        Downloader {
            follower: RedirectFollower::new(user_agent, headers),
            maximum,
            shutdown,
        }
    }

    /// Downloads a single file from `url` to `dest`, returning that path with the URL it was served
    /// from after any redirects and the media type the server declared for it.
    ///
    /// The file is fetched as [`Downloader::fetch`] fetches a body, except that its body is written
    /// as it arrives into a temporary file in the folder of `dest`, so a body of any size up to the
    /// maximum passes through memory one read at a time. Each attempt that is answered with a success
    /// writes a temporary file of its own, removed once the attempt fails. The file that holds a body
    /// served whole is moved to `dest`, replacing any file there, so a download that fails leaves
    /// `dest` as it was and no file beside it.
    ///
    /// # Errors
    ///
    /// Returns every error [`Downloader::fetch`] returns, [`CollectorError::BodyUnstored`] when the
    /// temporary file cannot be created or written, and [`CollectorError::Io`] when `dest` names no
    /// file in a folder or the temporary file cannot be moved to it.
    pub fn download_to_file(&mut self, url: &MaskedUrl, dest: &Path) -> Result<DownloadedFile, CollectorError> {
        let failed_at = |source| CollectorError::Io {
            source,
            path: dest.to_path_buf(),
        };
        // Only a root or an empty path has no parent, and neither names a file.
        let folder = dest.parent().ok_or_else(|| failed_at(ErrorKind::InvalidFilename.into()))?;
        let fetched = self.fetch_into(url, &RequestHeaders::default(), || NamedTempFile::new_in(folder))?;
        fetched.persist(dest).map_err(failed_at)
    }

    /// Fetches the body `url` serves, with the URL it was served from after any redirects and the
    /// media type the server declared for it.
    ///
    /// The body is held in memory whole, for a reader that takes it whole, such as one that parses a
    /// page of a paged read. [`Downloader::download_to_file`] writes a body to a file as it arrives
    /// instead.
    ///
    /// The request carries this downloader's own headers and `headers` beside them, which belong to
    /// this one request, such as those that name where in a server a read reads. Every attempt sends
    /// them.
    ///
    /// A redirect within the origin, or from `http` to `https` on the same host, is followed with the
    /// headers. A redirect to another server is followed only by a request that carries no headers,
    /// and then without them, never from `https` to `http`, and only to a public address. Any other
    /// redirect, and one past the tenth, fails the fetch at once, naming where it led, since asking
    /// again cannot change it.
    ///
    /// A server that answers `429` or a `5xx` is asked again with backoff, waiting at least the
    /// `Retry-After` it sent, up to [`DEFAULT_MAX_ATTEMPTS`] attempts in all; its last answer is the
    /// failure once they are spent. One whose `Retry-After` asks for a longer wait than
    /// [`MAX_RETRY_AFTER`](cassiopeia_common::http_retry::backoff::MAX_RETRY_AFTER) is not asked
    /// again, and its answer is the failure at once. A request that fails in transport, such as a
    /// connection refused or reset, or a success whose body is cut short, is asked again with the
    /// same backoff, and its last failure is the failure once the attempts are spent. A stop that
    /// cuts a wait short ends the fetch as interrupted, since a stop is no failure of the source. Any
    /// other non-success status fails at once, since sending the same request again cannot change it.
    ///
    /// No body is read past this downloader's maximum, as `read_body` reads it. A success whose
    /// body is larger fails at once and is not asked for again, since asking again meets the same
    /// body. A refusal's body is read no further than its first [`ERROR_BODY_CAP`] bytes, whatever
    /// its length, and fails with its status, a `429` or `5xx` among them asked again as any is.
    /// Each attempt counts its body from zero.
    ///
    /// Every URL a failure names is masked as `url` is, and a transport failure is stripped of the
    /// URL reqwest would quote, which is the request URL secrets and all.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::ClientInit`] when an HTTP client cannot be built,
    /// [`CollectorError::Http`] when the request does not complete on any attempt,
    /// [`CollectorError::HttpStatus`] when the server answers with a non-success status,
    /// [`CollectorError::RedirectRefused`] when a redirect is not followed,
    /// [`CollectorError::RetryAfterTooLong`] when it answers `429` or a `5xx` and asks for too long a
    /// wait to be asked again, [`CollectorError::BodyTooLarge`] when a success's body is larger than
    /// the maximum, and [`CollectorError::Interrupted`] when the run is stopped during a wait to ask
    /// again.
    pub fn fetch(&mut self, url: &MaskedUrl, headers: &RequestHeaders) -> Result<FetchedBody, CollectorError> {
        self.fetch_into(url, headers, || Ok(Vec::new()))
    }

    /// Fetches the body `url` serves as [`Downloader::fetch`] does, writing a success's body as it
    /// arrives into the store `open` opens afresh for each attempt answered with a success.
    ///
    /// A store that cannot be opened, or that fails a write, fails the fetch at once, since asking
    /// again cannot mend it.
    ///
    /// # Errors
    ///
    /// Returns every error [`Downloader::fetch`] returns, and [`CollectorError::BodyUnstored`] when
    /// the store cannot be opened or written.
    fn fetch_into<S: Write>(
        &mut self,
        url: &MaskedUrl,
        headers: &RequestHeaders,
        mut open: impl FnMut() -> IoResult<S>,
    ) -> Result<FetchedBody<S>, CollectorError> {
        let shutdown = self.shutdown;
        let maximum = self.maximum;
        let mut attempt: u32 = 1;
        let answer = loop {
            let spent = attempt >= DEFAULT_MAX_ATTEMPTS;
            let asked = self.ask(url, headers, &mut open)?;
            let delay = match &asked {
                // A `429` or `5xx` is no success, so its body is always read as a refusal's.
                Ok(Answer {
                    status,
                    retry_after,
                    body: AnsweredBody::Refused(body),
                    ..
                }) if is_transient(*status) => {
                    debug!("{url} answered {status} (attempt {attempt} of {DEFAULT_MAX_ATTEMPTS})");
                    if spent {
                        break asked;
                    }
                    match retry_delay(attempt, *retry_after) {
                        Ok(delay) => delay,
                        Err(source) => {
                            return Err(CollectorError::RetryAfterTooLong {
                                // The error owns the URL, while the caller keeps the one it asked for.
                                url: Box::new(url.clone()),
                                status: *status,
                                body: Box::new(body.echo(ERROR_BODY_CAP)),
                                source,
                            });
                        }
                    }
                }
                Ok(_) => break asked,
                Err(source) => {
                    debug!("{url} failed: {source} (attempt {attempt} of {DEFAULT_MAX_ATTEMPTS})");
                    if spent {
                        break asked;
                    }
                    backoff_delay(attempt)
                }
            };
            debug!("Asking {url} again in {delay:?}");
            if sleep_or_shutdown(delay, shutdown) == BackoffSleep::ShutdownRequested {
                return Err(CollectorError::Interrupted {
                    // The error owns the URL, while the caller keeps the one it asked for.
                    url: Box::new(url.clone()),
                });
            }
            attempt += 1;
        }
        .map_err(|source| CollectorError::Http {
            source,
            // The error owns the URL, while the caller keeps the one it asked for.
            url: Box::new(url.clone()),
        })?;

        match answer.body {
            AnsweredBody::Served(body) => Ok(FetchedBody::new(body, answer.served_from, answer.content_type)),
            AnsweredBody::TooLarge(oversize) => Err(CollectorError::BodyTooLarge {
                // The error owns the URL, while the caller keeps the one it asked for.
                url: Box::new(url.clone()),
                maximum,
                oversize,
                advice: RaiseMaximum,
            }),
            AnsweredBody::Unstored(source) => Err(CollectorError::BodyUnstored {
                // The error owns the URL, while the caller keeps the one it asked for.
                url: Box::new(url.clone()),
                source,
            }),
            // A 4xx/5xx answers with an error page, not the resource; treating that body as the
            // resource would silently hand on garbage in its place, so a non-success status is a
            // failure.
            AnsweredBody::Refused(body) => Err(CollectorError::HttpStatus {
                // The error owns the URL, while the caller keeps the one it asked for.
                url: Box::new(url.clone()),
                status: answer.status,
                body: Box::new(body.echo(ERROR_BODY_CAP)),
            }),
        }
    }

    /// Sends one request for `url`, carrying `headers` beside the downloader's own, follows its
    /// redirects, and reads the answer, whatever its status, with its body read up to the maximum, a
    /// success's into the store `open` opens.
    ///
    /// The status is checked by the caller rather than through `error_for_status`, which consumes the
    /// response and throws the body away, and that body is the server's only explanation of a refusal.
    /// The outer error ends the fetch at once: a client that cannot be built, or a redirect that is
    /// not followed. The inner error is a transport failure, stripped of the URL reqwest would quote,
    /// so it can be logged and reported as it is, and asked again.
    fn ask<S: Write>(
        &mut self,
        url: &MaskedUrl,
        headers: &RequestHeaders,
        open: impl FnOnce() -> IoResult<S>,
    ) -> Result<Result<Answer<S>, reqwest::Error>, CollectorError> {
        let response = match self.follower.get(url, headers)? {
            Ok(response) => response,
            Err(source) => return Ok(Err(source)),
        };

        let status = response.status();
        // The body consumes the response, while the download keeps naming where it was served from.
        let served_from = url.led_to(response.url().clone());
        // An unparseable `Content-Type` declares nothing a reader could rely on, so it is dropped.
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<MediaTypeBuf>().ok());
        let retry_after = RetryAfter::from_headers(response.headers());
        Ok(read_body(response, self.maximum, open).map(|body| Answer {
            status,
            served_from,
            content_type,
            retry_after,
            body,
        }))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        downloader::Downloader,
        error::CollectorError,
        redirect::refusal::RedirectRefusal,
        test_collection::{reading, rendered},
    };
    use cassiopeia_common::{
        masked_url::MaskedUrl,
        max_body_size::MaxBodySize,
        request_header::{RequestHeader, RequestHeaders},
        user_agent::UserAgent,
    };
    use mockito::Matcher;
    use pretty_assertions::assert_eq;
    use std::{
        fs::read_to_string,
        io::{Read as _, Write as _},
        net::TcpListener,
        sync::{
            atomic::AtomicBool,
            mpsc::{Receiver, channel},
        },
        thread,
        time::{Duration, Instant},
    };
    use tempfile::TempDir;
    use url::Url;

    /// Serves exactly one HTTP response with the given status line and body, then closes. The
    /// receiver hands back the raw request the server read, so a test can assert on its headers.
    fn serve_once(status_line: &'static str, body: &'static str) -> (MaskedUrl, Receiver<String>) {
        serve_once_with_headers(status_line, "", body)
    }

    /// Serves one response like [`serve_once`], with `headers` (each line ending in `\r\n`) added.
    fn serve_once_with_headers(status_line: &'static str, headers: impl Into<String>, body: &'static str) -> (MaskedUrl, Receiver<String>) {
        let headers = headers.into();
        let listener = TcpListener::bind("127.0.0.1:0").expect("a bindable port");
        let port = listener.local_addr().expect("a local address").port();
        let (request_tx, request_rx) = channel();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0_u8; 1024];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let _ = request_tx.send(String::from_utf8_lossy(&buffer[..read]).into_owned());
                let response = format!(
                    "HTTP/1.1 {status_line}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (
            MaskedUrl::plain(Url::parse(&format!("http://127.0.0.1:{port}/Sensor.json")).expect("a valid URL")),
            request_rx,
        )
    }

    /// A whole `200` answer with the body `abc`.
    const WHOLE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc";

    /// A `200` answer that promises ten bytes of body and closes after three.
    const CUT_SHORT: &str = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabc";

    /// No answer at all: the connection is closed once the request is read.
    const UNANSWERED: &str = "";

    /// Answers one connection per entry of `responses`, in order, with that entry's raw bytes, then
    /// stops listening, so a further request is refused. The receiver yields one message per
    /// connection accepted.
    fn serve_in_turn(responses: Vec<&'static str>) -> (MaskedUrl, Receiver<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a bindable port");
        let port = listener.local_addr().expect("a local address").port();
        let (answered_tx, answered_rx) = channel();
        thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buffer = [0_u8; 1024];
                let _ = stream.read(&mut buffer);
                // Counted before the answer is written, so the count is complete once the fetch ends.
                let _ = answered_tx.send(());
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (
            MaskedUrl::plain(Url::parse(&format!("http://127.0.0.1:{port}/Observations")).expect("a valid URL")),
            answered_rx,
        )
    }

    /// A shutdown flag never set, so every wait between attempts runs to its end.
    static RUNNING: AtomicBool = AtomicBool::new(false);

    /// A shutdown flag already set, so every wait between attempts ends at once.
    static STOPPING: AtomicBool = AtomicBool::new(true);

    fn downloader() -> Downloader {
        Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::default(),
            MaxBodySize::default(),
            &RUNNING,
        )
    }

    fn downloader_with_headers(headers: Vec<RequestHeader>) -> Downloader {
        Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::new(headers),
            MaxBodySize::default(),
            &RUNNING,
        )
    }

    /// The URL of the one resource a mock server serves in these tests.
    fn feed(server: &mockito::ServerGuard) -> MaskedUrl {
        MaskedUrl::plain(Url::parse(&format!("{}/feed.csv", server.url())).expect("a valid URL"))
    }

    #[test]
    fn a_refused_download_keeps_the_servers_own_explanation() {
        let (url, _requests) = serve_once("404 Not Found", "no schema published under that name");
        let directory = TempDir::new().expect("a temporary directory");

        let error = downloader()
            .download_to_file(&url, &directory.path().join("Sensor.json"))
            .expect_err("a refusal");

        let CollectorError::HttpStatus { url: named, status, body } = error else {
            panic!("expected a status failure");
        };
        assert_eq!(*named, url);
        assert_eq!(status.as_u16(), 404);
        assert_eq!(body.text(), "no schema published under that name");
    }

    #[test]
    fn a_refused_download_names_its_url_with_the_secret_masked() {
        let (url, _requests) = serve_once("401 Unauthorized", "bad key");
        let url = reading(&format!("{url}?apikey=refused-key-0a1"), "SOURCE_KEY", "refused-key-0a1");
        let directory = TempDir::new().expect("a temporary directory");

        let error = downloader()
            .download_to_file(&url, &directory.path().join("Sensor.json"))
            .expect_err("a refusal");

        let text = rendered(&error);
        assert!(text.contains("apikey=${SOURCE_KEY}"), "{text}");
        assert!(!text.contains("refused-key-0a1"), "{text}");
    }

    #[test]
    fn a_transport_failure_never_quotes_the_secret_its_url_carries() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a bindable port");
        let port = listener.local_addr().expect("a local address").port();
        drop(listener);
        let url = reading(&format!("http://127.0.0.1:{port}/feed?apikey=closed-key-7e2"), "SOURCE_KEY", "closed-key-7e2");
        let directory = TempDir::new().expect("a temporary directory");

        let error = downloader()
            .download_to_file(&url, &directory.path().join("feed.json"))
            .expect_err("a transport failure");

        let text = rendered(&error);
        assert!(matches!(error, CollectorError::Http { .. }), "{text}");
        assert!(!text.contains("closed-key-7e2"), "{text}");
    }

    #[test]
    fn a_redirected_download_masks_the_secret_on_the_url_it_was_served_from() {
        let mut server = mockito::Server::new();
        let _moved = server
            .mock("GET", "/feed.csv")
            .match_query(Matcher::Any)
            .with_status(302)
            .with_header("Location", "/moved.csv?apikey=moved-key-3b9")
            .create();
        let _delivered = server.mock("GET", "/moved.csv").match_query(Matcher::Any).with_body("id;name\n").create();
        let requested = reading(&format!("{}/feed.csv?apikey=moved-key-3b9", server.url()), "SOURCE_KEY", "moved-key-3b9");
        let directory = TempDir::new().expect("a temporary directory");

        let downloaded = downloader()
            .download_to_file(&requested, &directory.path().join("feed.csv"))
            .expect("a download");

        assert_eq!(downloaded.url().to_string(), format!("{}/moved.csv?apikey=${{SOURCE_KEY}}", server.url()));
    }

    #[test]
    fn a_refused_download_writes_no_file() {
        // A 4xx answers with an error page, not the resource; writing it would leave garbage behind.
        let (url, _requests) = serve_once("404 Not Found", "no such feed");
        let directory = TempDir::new().expect("a temporary directory");
        let destination = directory.path().join("Sensor.json");

        let _ = downloader().download_to_file(&url, &destination).expect_err("a refusal");

        assert!(!destination.exists());
    }

    #[test]
    fn a_successful_download_writes_the_body() {
        let (url, _requests) = serve_once("200 OK", r#"{"type":"object"}"#);
        let directory = TempDir::new().expect("a temporary directory");
        let destination = directory.path().join("Sensor.json");

        let downloaded = downloader().download_to_file(&url, &destination).expect("a download");

        assert_eq!(read_to_string(downloaded.path()).expect("the written file"), r#"{"type":"object"}"#);
    }

    #[test]
    fn a_download_announces_the_user_agent_it_was_built_with() {
        let (url, requests) = serve_once("200 OK", "{}");
        let directory = TempDir::new().expect("a temporary directory");

        downloader().download_to_file(&url, &directory.path().join("Sensor.json")).expect("a download");

        let request = requests.recv().expect("the served request");
        assert!(request.contains("user-agent: cassiopeia/test"), "request was: {request}");
    }

    #[test]
    fn a_download_sends_every_configured_header() {
        let (url, requests) = serve_once("200 OK", "{}");
        let directory = TempDir::new().expect("a temporary directory");
        let mut downloader = downloader_with_headers(vec![
            RequestHeader::new("Authorization", "Apikey replace-me").expect("a valid header"),
            RequestHeader::new("X-Client-Name", "cassiopeia-test").expect("a valid header"),
        ]);

        downloader.download_to_file(&url, &directory.path().join("Sensor.json")).expect("a download");

        let request = requests.recv().expect("the served request");
        assert!(request.contains("authorization: Apikey replace-me\r\n"), "request was: {request}");
        assert!(request.contains("x-client-name: cassiopeia-test\r\n"), "request was: {request}");
    }

    #[test]
    fn a_reused_downloader_sends_the_headers_on_every_request() {
        let (first, first_requests) = serve_once("200 OK", "{}");
        let (second, second_requests) = serve_once("200 OK", "{}");
        let directory = TempDir::new().expect("a temporary directory");
        let mut downloader = downloader_with_headers(vec![RequestHeader::new("X-Api-Key", "replace-me").expect("a valid header")]);

        downloader.download_to_file(&first, &directory.path().join("a.json")).expect("a download");
        downloader.download_to_file(&second, &directory.path().join("b.json")).expect("a download");

        for requests in [first_requests, second_requests] {
            let request = requests.recv().expect("the served request");
            assert!(request.contains("x-api-key: replace-me\r\n"), "request was: {request}");
        }
    }

    #[test]
    fn a_download_without_configured_headers_sends_none_of_them() {
        let (url, requests) = serve_once("200 OK", "{}");
        let directory = TempDir::new().expect("a temporary directory");

        downloader().download_to_file(&url, &directory.path().join("Sensor.json")).expect("a download");

        let request = requests.recv().expect("the served request").to_ascii_lowercase();
        assert!(!request.contains("authorization"), "request was: {request}");
        assert!(!request.contains("x-api-key"), "request was: {request}");
    }

    #[test]
    fn headers_given_with_one_request_are_sent_beside_the_downloaders_own() {
        let (url, requests) = serve_once("200 OK", "[]");
        let mut downloader = downloader_with_headers(vec![RequestHeader::new("X-Auth-Token", "t").expect("a valid header")]);
        let tenancy = RequestHeaders::new(vec![
            RequestHeader::new("Fiware-Service", "smartcity").expect("a valid header"),
            RequestHeader::new("Fiware-ServicePath", "/Madrid/#,/Lisbon").expect("a valid header"),
        ]);

        downloader.fetch(&url, &tenancy).expect("a body");

        let request = requests.recv().expect("the served request");
        assert!(request.contains("x-auth-token: t\r\n"), "request was: {request}");
        assert!(request.contains("fiware-service: smartcity\r\n"), "request was: {request}");
        assert!(request.contains("fiware-servicepath: /Madrid/#,/Lisbon\r\n"), "request was: {request}");
    }

    #[test]
    fn a_remote_source_of_another_format_sends_its_headers_unchanged() {
        let (url, requests) = serve_once("200 OK", "{}");
        let directory = TempDir::new().expect("a temporary directory");
        let mut downloader = downloader_with_headers(vec![RequestHeader::new("X-Api-Key", "k").expect("a valid header")]);

        downloader.download_to_file(&url, &directory.path().join("feed.json")).expect("a download");

        let request = requests.recv().expect("the served request").to_ascii_lowercase();
        assert!(request.contains("x-api-key: k\r\n"), "request was: {request}");
        assert!(!request.contains("fiware-service"), "request was: {request}");
    }

    #[test]
    fn a_download_asks_for_no_compressed_encoding() {
        let (url, requests) = serve_once("200 OK", "{}");
        let directory = TempDir::new().expect("a temporary directory");

        downloader().download_to_file(&url, &directory.path().join("Sensor.json")).expect("a download");

        let request = requests.recv().expect("the served request").to_ascii_lowercase();
        assert!(!request.contains("accept-encoding"), "request was: {request}");
        for encoding in ["gzip", "br", "deflate", "zstd"] {
            assert!(!request.contains(encoding), "{encoding} in request: {request}");
        }
    }

    #[test]
    fn a_download_keeps_the_content_type_its_server_declared() {
        let (url, _requests) = serve_once_with_headers("200 OK", "Content-Type: text/csv; charset=windows-1252\r\n", "id;name\n");
        let directory = TempDir::new().expect("a temporary directory");

        let downloaded = downloader().download_to_file(&url, &directory.path().join("feed.csv")).expect("a download");

        assert_eq!(
            downloaded.content_type().as_ref().map(ToString::to_string).as_deref(),
            Some("text/csv; charset=windows-1252")
        );
    }

    #[test]
    fn a_redirected_download_is_served_from_the_url_redirected_to() {
        let mut server = mockito::Server::new();
        let _moved = server.mock("GET", "/feed.csv").with_status(301).with_header("Location", "/moved.csv").create();
        let _delivered = server.mock("GET", "/moved.csv").with_body("id;name\n").create();
        let directory = TempDir::new().expect("a temporary directory");

        let downloaded = downloader()
            .download_to_file(&feed(&server), &directory.path().join("feed.csv"))
            .expect("a download");

        assert_eq!(downloaded.url().to_string(), format!("{}/moved.csv", server.url()));
    }

    #[test]
    fn a_redirect_within_the_origin_carries_every_header_to_where_it_leads() {
        let mut server = mockito::Server::new();
        let moved = server
            .mock("GET", "/feed.csv")
            .with_status(307)
            .with_header("Location", "/moved.csv")
            .expect(1)
            .create();
        let delivered = server
            .mock("GET", "/moved.csv")
            .match_header("x-api-key", "k")
            .match_header("fiware-service", "smartcity")
            .with_body("abc")
            .expect(1)
            .create();
        let mut downloader = downloader_with_headers(vec![RequestHeader::new("X-Api-Key", "k").expect("a valid header")]);
        let tenancy = RequestHeaders::new(vec![RequestHeader::new("Fiware-Service", "smartcity").expect("a valid header")]);

        let fetched = downloader.fetch(&feed(&server), &tenancy).expect("a body");

        moved.assert();
        delivered.assert();
        assert_eq!(fetched.bytes(), b"abc");
    }

    #[test]
    fn a_redirect_to_another_server_is_not_followed_when_the_request_carries_headers() {
        for (own, per_request) in [
            (vec![RequestHeader::new("X-Api-Key", "HEADER-SECRET").expect("a valid header")], Vec::new()),
            (Vec::new(), vec![RequestHeader::new("Fiware-Service", "smartcity").expect("a valid header")]),
        ] {
            let mut elsewhere = mockito::Server::new();
            let unreached = elsewhere.mock("GET", Matcher::Any).expect(0).create();
            let mut origin = mockito::Server::new();
            let redirecting = origin
                .mock("GET", "/feed.csv")
                .match_query(Matcher::Any)
                .with_status(302)
                .with_header("Location", &format!("{}/collect.csv?apikey=QUERY-SECRET", elsewhere.url()))
                .expect(1)
                .create();
            let requested = reading(&format!("{}/feed.csv?apikey=QUERY-SECRET", origin.url()), "SOURCE_KEY", "QUERY-SECRET");

            let error = downloader_with_headers(own)
                .fetch(&requested, &RequestHeaders::new(per_request))
                .expect_err("a refused redirect");

            redirecting.assert();
            unreached.assert();
            let text = rendered(&error);
            let CollectorError::RedirectRefused { url, to, reason } = error else {
                panic!("expected a refused redirect: {text}");
            };
            assert_eq!(*url, requested);
            assert_eq!(to.to_string(), format!("{}/collect.csv?apikey=${{SOURCE_KEY}}", elsewhere.url()));
            assert_eq!(reason, RedirectRefusal::LeavesOrigin);
            assert!(!text.contains("QUERY-SECRET"), "{text}");
        }
    }

    #[test]
    fn a_redirect_to_an_address_of_the_network_is_not_followed() {
        let mut internal = mockito::Server::new();
        let unreached = internal.mock("GET", Matcher::Any).expect(0).create();
        let port = internal.socket_address().port();
        for location in [
            format!("http://127.0.0.1:{port}/latest/meta-data/"),
            format!("http://localhost:{port}/latest/meta-data/"),
        ] {
            let mut origin = mockito::Server::new();
            let redirecting = origin
                .mock("GET", "/feed.csv")
                .with_status(302)
                .with_header("Location", &location)
                .expect(1)
                .create();

            let error = downloader().fetch(&feed(&origin), &RequestHeaders::default()).expect_err("a refused redirect");

            redirecting.assert();
            let text = rendered(&error);
            assert!(
                matches!(&error, CollectorError::RedirectRefused { to, reason: RedirectRefusal::NotPublic, .. } if to.to_string() == location),
                "{location}: {text}"
            );
        }
        unreached.assert();
    }

    #[test]
    fn a_redirect_to_a_url_that_is_neither_http_nor_https_is_not_followed() {
        let mut server = mockito::Server::new();
        let _redirecting = server
            .mock("GET", "/feed.csv")
            .with_status(302)
            .with_header("Location", "file:///etc/passwd")
            .create();

        let error = downloader().fetch(&feed(&server), &RequestHeaders::default()).expect_err("a refused redirect");

        assert!(
            matches!(
                error,
                CollectorError::RedirectRefused {
                    reason: RedirectRefusal::UnsupportedScheme,
                    ..
                }
            ),
            "{}",
            rendered(&error)
        );
    }

    #[test]
    fn a_request_that_keeps_redirecting_stops_after_ten_redirects() {
        let mut server = mockito::Server::new();
        let looping = server
            .mock("GET", "/feed.csv")
            .with_status(302)
            .with_header("Location", "/feed.csv")
            .expect(11)
            .create();

        let error = downloader().fetch(&feed(&server), &RequestHeaders::default()).expect_err("a refused redirect");

        looping.assert();
        assert!(
            matches!(
                error,
                CollectorError::RedirectRefused {
                    reason: RedirectRefusal::TooMany,
                    ..
                }
            ),
            "{}",
            rendered(&error)
        );
    }

    #[test]
    fn a_redirect_without_a_location_fails_with_the_status_it_answered() {
        let mut server = mockito::Server::new();
        let _unplaced = server.mock("GET", "/feed.csv").with_status(302).with_body("moved somewhere").create();

        let error = downloader().fetch(&feed(&server), &RequestHeaders::default()).expect_err("a failure");

        let CollectorError::HttpStatus { status, body, .. } = error else {
            panic!("expected a status failure");
        };
        assert_eq!(status.as_u16(), 302);
        assert_eq!(body.text(), "moved somewhere");
    }

    #[test]
    fn an_unredirected_download_is_served_from_the_url_requested() {
        let (url, _requests) = serve_once("200 OK", "id;name\n");
        let directory = TempDir::new().expect("a temporary directory");

        let downloaded = downloader().download_to_file(&url, &directory.path().join("feed.csv")).expect("a download");

        assert_eq!(downloaded.url(), &url);
    }

    #[test]
    fn a_download_without_a_content_type_declares_none() {
        let (url, _requests) = serve_once("200 OK", "id;name\n");
        let directory = TempDir::new().expect("a temporary directory");

        let downloaded = downloader().download_to_file(&url, &directory.path().join("feed.csv")).expect("a download");

        assert!(downloaded.content_type().is_none());
    }

    #[test]
    fn a_source_that_answers_too_many_requests_is_asked_again_until_it_serves_the_file() {
        let mut server = mockito::Server::new();
        let limited = server.mock("GET", "/feed.csv").with_status(429).expect(1).create();
        let delivered = server.mock("GET", "/feed.csv").with_status(200).with_body("id;name\n").expect(1).create();
        let directory = TempDir::new().expect("a temporary directory");

        let downloaded = downloader()
            .download_to_file(&feed(&server), &directory.path().join("feed.csv"))
            .expect("a download");

        limited.assert();
        delivered.assert();
        assert_eq!(read_to_string(downloaded.path()).expect("the written file"), "id;name\n");
    }

    #[test]
    fn a_source_that_keeps_failing_fails_with_its_last_answer_once_the_attempts_are_spent() {
        let mut server = mockito::Server::new();
        let failing = server.mock("GET", "/feed.csv").with_status(503).with_body("upstream busy").expect(3).create();
        let directory = TempDir::new().expect("a temporary directory");
        let destination = directory.path().join("feed.csv");

        let error = downloader().download_to_file(&feed(&server), &destination).expect_err("a failure");

        failing.assert();
        let CollectorError::HttpStatus { status, body, .. } = error else {
            panic!("expected a status failure");
        };
        assert_eq!(status.as_u16(), 503);
        assert_eq!(body.text(), "upstream busy");
        assert!(!destination.exists());
    }

    #[test]
    fn a_client_error_other_than_too_many_requests_is_not_asked_again() {
        let mut server = mockito::Server::new();
        let refused = server.mock("GET", "/feed.csv").with_status(403).with_body("key revoked").expect(1).create();
        let directory = TempDir::new().expect("a temporary directory");

        let error = downloader()
            .download_to_file(&feed(&server), &directory.path().join("feed.csv"))
            .expect_err("a refusal");

        refused.assert();
        assert!(matches!(error, CollectorError::HttpStatus { status, .. } if status.as_u16() == 403));
    }

    #[test]
    fn the_next_attempt_waits_at_least_the_retry_after_the_source_sent() {
        let mut server = mockito::Server::new();
        let limited = server
            .mock("GET", "/feed.csv")
            .with_status(503)
            .with_header("Retry-After", "2")
            .expect(1)
            .create();
        let delivered = server.mock("GET", "/feed.csv").with_status(200).with_body("id;name\n").expect(1).create();
        let warm = server.mock("GET", "/warm.csv").with_status(200).expect(1).create();
        let directory = TempDir::new().expect("a temporary directory");
        let mut downloader = downloader();
        // The first request also builds the HTTP client, which takes long enough to blur the wait.
        let warm_url = MaskedUrl::plain(Url::parse(&format!("{}/warm.csv", server.url())).expect("a valid URL"));
        downloader.download_to_file(&warm_url, &directory.path().join("warm.csv")).expect("a download");
        let started = Instant::now();

        downloader
            .download_to_file(&feed(&server), &directory.path().join("feed.csv"))
            .expect("a download");

        warm.assert();
        limited.assert();
        delivered.assert();
        // The first backoff is 1s, so only the server's own `Retry-After` makes the wait 2s.
        assert!(started.elapsed() >= Duration::from_secs(2), "waited {:?}", started.elapsed());
    }

    #[test]
    fn a_source_asking_for_a_longer_wait_than_cassiopeia_makes_fails_at_once_with_its_answer() {
        for retry_after in ["18446744073709551615", "61", "Fri, 31 Dec 9999 23:59:59 GMT"] {
            let mut server = mockito::Server::new();
            let deferring = server
                .mock("GET", "/feed.csv")
                .with_status(503)
                .with_header("Retry-After", retry_after)
                .with_body("down for maintenance")
                .expect(1)
                .create();
            let started = Instant::now();

            let error = downloader().fetch(&feed(&server), &RequestHeaders::default()).expect_err("a failure");

            deferring.assert();
            let CollectorError::RetryAfterTooLong { status, body, .. } = &error else {
                panic!("expected a refusal to wait, got {}", rendered(&error));
            };
            assert_eq!(status.as_u16(), 503);
            assert_eq!(body.text(), "down for maintenance");
            // The first backoff is 1s, so a failure sooner proves the run did not wait at all.
            assert!(started.elapsed() < Duration::from_secs(1), "waited {:?}", started.elapsed());
        }
    }

    #[test]
    fn a_source_asking_for_a_longer_wait_on_its_last_attempt_fails_with_its_last_answer() {
        let mut server = mockito::Server::new();
        let busy = server.mock("GET", "/feed.csv").with_status(503).expect(2).create();
        let deferring = server
            .mock("GET", "/feed.csv")
            .with_status(503)
            .with_header("Retry-After", "18446744073709551615")
            .expect(1)
            .create();

        let error = downloader().fetch(&feed(&server), &RequestHeaders::default()).expect_err("a failure");

        busy.assert();
        deferring.assert();
        assert!(
            matches!(error, CollectorError::HttpStatus { status, .. } if status.as_u16() == 503),
            "{}",
            rendered(&error)
        );
    }

    #[test]
    fn fetch_returns_the_body_and_where_it_was_served_from() {
        let (url, _requests) = serve_once("200 OK", "abc");

        let fetched = downloader().fetch(&url, &RequestHeaders::default()).expect("a body");

        assert_eq!(fetched.bytes(), b"abc");
        assert_eq!(fetched.served_from(), &url);
    }

    #[test]
    fn fetch_retries_a_transient_answer() {
        let mut server = mockito::Server::new();
        let busy = server.mock("GET", "/feed.csv").with_status(503).expect(1).create();
        let delivered = server.mock("GET", "/feed.csv").with_status(200).with_body("abc").expect(1).create();

        let fetched = downloader().fetch(&feed(&server), &RequestHeaders::default()).expect("a body");

        busy.assert();
        delivered.assert();
        assert_eq!(fetched.bytes(), b"abc");
    }

    #[test]
    fn a_body_cut_short_is_asked_for_again_until_it_arrives_whole() {
        let (url, answered) = serve_in_turn(vec![CUT_SHORT, WHOLE]);

        let fetched = downloader().fetch(&url, &RequestHeaders::default()).expect("a body");

        assert_eq!(fetched.bytes(), b"abc");
        assert_eq!(answered.try_iter().count(), 2);
    }

    #[test]
    fn a_connection_closed_without_an_answer_is_asked_again() {
        let (url, answered) = serve_in_turn(vec![UNANSWERED, WHOLE]);

        let fetched = downloader().fetch(&url, &RequestHeaders::default()).expect("a body");

        assert_eq!(fetched.bytes(), b"abc");
        assert_eq!(answered.try_iter().count(), 2);
    }

    #[test]
    fn a_source_that_keeps_failing_in_transport_fails_with_a_transport_failure_once_the_attempts_are_spent() {
        let (url, answered) = serve_in_turn(vec![UNANSWERED, CUT_SHORT, UNANSWERED, WHOLE]);

        let error = downloader().fetch(&url, &RequestHeaders::default()).expect_err("a transport failure");

        assert!(matches!(error, CollectorError::Http { .. }), "{}", rendered(&error));
        assert_eq!(answered.try_iter().count(), 3);
    }

    #[test]
    fn a_requested_shutdown_after_a_transport_failure_ends_the_fetch_as_interrupted() {
        let (url, answered) = serve_in_turn(vec![UNANSWERED, WHOLE]);
        let mut downloader = Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::default(),
            MaxBodySize::default(),
            &STOPPING,
        );

        let error = downloader.fetch(&url, &RequestHeaders::default()).expect_err("an interruption");

        assert!(matches!(error, CollectorError::Interrupted { .. }), "{}", rendered(&error));
        assert_eq!(answered.try_iter().count(), 1);
    }

    #[test]
    fn a_requested_shutdown_ends_the_wait_as_interrupted_rather_than_with_the_last_answer() {
        let mut server = mockito::Server::new();
        let failing = server.mock("GET", "/feed.csv").with_status(503).expect(1).create();
        let directory = TempDir::new().expect("a temporary directory");
        let mut downloader = Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::default(),
            MaxBodySize::default(),
            &STOPPING,
        );

        let error = downloader
            .download_to_file(&feed(&server), &directory.path().join("feed.csv"))
            .expect_err("a failure");

        failing.assert();
        assert!(matches!(error, CollectorError::Interrupted { .. }));
    }
}
