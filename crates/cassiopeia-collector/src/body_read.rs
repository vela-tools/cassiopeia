use crate::{error::ERROR_BODY_CAP, oversize::Oversize};
use cassiopeia_common::{captured_body::CapturedBody, max_body_size::MaxBodySize};
use reqwest::blocking::Response;
use std::io::{ErrorKind, Result as IoResult, Write};

/// The body of one answer, read up to the most an input may read.
pub(crate) enum AnsweredBody {
    /// A success's body, read whole.
    Served(CapturedBody),
    /// A success's body, larger than the maximum, so it was not read to its end.
    TooLarge(Oversize),
    /// A refusal's body: its first bytes, of as many as were read, which stop at the maximum.
    Refused(CapturedBody),
}

/// Reads the body of `response` up to `maximum`.
///
/// A success whose `Content-Length` declares more than the maximum is refused before any byte of
/// its body is read. Any other body is counted as it is read, after the framing of its transfer is
/// removed and before any content coding is undone, and the read stops at the first write that
/// takes it past the maximum, so a body that never ends is not waited on. Dropping the response
/// then closes its connection, so no more of the body is read.
///
/// A refusal's body is read up to the maximum too, keeping only its first bytes, since it is read
/// for the server's explanation and the status is the failure.
///
/// # Errors
///
/// Returns the transport failure that cut a success's body short, stripped of the URL reqwest would
/// quote. A refusal's body that cannot be read is captured as unreadable instead, since the status
/// is the failure.
pub(crate) fn read_body(mut response: Response, maximum: MaxBodySize) -> Result<AnsweredBody, reqwest::Error> {
    if !response.status().is_success() {
        let mut sink = BoundedSink::keeping(ERROR_BODY_CAP, maximum);
        return Ok(AnsweredBody::Refused(match response.copy_to(&mut sink) {
            Ok(_) => sink.into_capture(),
            Err(_) if sink.passed() => sink.into_capture(),
            Err(source) => CapturedBody::unreadable(&source.without_url()),
        }));
    }

    if let Some(declared) = response.content_length()
        && declared > maximum.bytes()
    {
        return Ok(AnsweredBody::TooLarge(Oversize::Declared(declared)));
    }
    let mut sink = BoundedSink::keeping(usize::MAX, maximum);
    match response.copy_to(&mut sink) {
        Ok(_) => Ok(AnsweredBody::Served(sink.into_capture())),
        Err(_) if sink.passed() => Ok(AnsweredBody::TooLarge(Oversize::Counted(maximum.bytes()))),
        Err(source) => Err(source.without_url()),
    }
}

/// Where a body is written as it is read: it keeps the body's first bytes, counts every byte, and
/// refuses the write that would take the count past the maximum.
struct BoundedSink {
    /// The body's first bytes, never more than `keep`.
    kept: Vec<u8>,
    /// How many of the body's first bytes are kept.
    keep: usize,
    /// How many bytes the body was written, the refused write's among them.
    count: u64,
    /// The most bytes the body may hold.
    maximum: u64,
}

impl BoundedSink {
    /// A sink that keeps a body's first `keep` bytes and refuses one past `maximum`.
    const fn keeping(keep: usize, maximum: MaxBodySize) -> BoundedSink {
        BoundedSink {
            kept: Vec::new(),
            keep,
            count: 0,
            maximum: maximum.bytes(),
        }
    }

    /// Whether the body went on past the maximum.
    const fn passed(&self) -> bool {
        self.count > self.maximum
    }

    /// The bytes kept, as the capture of a body of as many bytes as were counted.
    fn into_capture(self) -> CapturedBody {
        // A count past what an address can hold is reported as the most it can.
        let total = usize::try_from(self.count).unwrap_or(usize::MAX);
        CapturedBody::counted(self.kept, total, self.keep)
    }
}

impl Write for BoundedSink {
    fn write(&mut self, bytes: &[u8]) -> IoResult<usize> {
        self.count = self.count.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        if self.passed() {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let room = self.keep.saturating_sub(self.kept.len());
        self.kept.extend(bytes.iter().take(room));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> IoResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        body_read::BoundedSink,
        downloader::Downloader,
        error::CollectorError,
        fetched_body::FetchedBody,
        oversize::Oversize,
        recording_server::{RecordingServer, Reply, chunked, head},
        test_collection::{RUNNING, reading, rendered},
    };
    use cassiopeia_common::{captured_body::BodyCapture, max_body_size::MaxBodySize, request_header::RequestHeaders, user_agent::UserAgent};
    use pretty_assertions::assert_eq;
    use std::{
        fs,
        io::{ErrorKind, Write},
        str::FromStr,
        time::{Duration, Instant},
    };
    use tempfile::TempDir;

    /// A body that inflates to 5000 bytes, 599 bytes as gzip sends it.
    const INFLATES_TO_5000: &[u8] = include_bytes!("../tests/fixtures/gzip/inflates-to-5000.gz");

    /// A body that inflates to 2000 bytes, 1099 bytes as gzip sends it.
    const INFLATES_TO_2000: &[u8] = include_bytes!("../tests/fixtures/gzip/inflates-to-2000.gz");

    fn kibibyte() -> MaxBodySize {
        MaxBodySize::from_str("1KiB").unwrap()
    }

    /// A downloader whose bodies hold at most `maximum`, written as a manifest writes it.
    fn downloader(maximum: &str) -> Downloader {
        Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::default(),
            MaxBodySize::from_str(maximum).unwrap(),
            &RUNNING,
        )
    }

    /// Fetches what `server` serves with a downloader whose bodies hold at most `maximum`.
    fn fetch(server: &RecordingServer, maximum: &str) -> Result<FetchedBody, CollectorError> {
        downloader(maximum).fetch(server.url(), &RequestHeaders::default())
    }

    /// A `200` whose `Content-Length` declares the `length` bytes of `x` it sends.
    fn declared(length: usize) -> Reply {
        Reply::Whole {
            head: head("200 OK", &format!("Content-Length: {length}\r\n")),
            body: vec![b'x'; length],
        }
    }

    /// A `200` that sends `length` bytes of `x` in chunks, declaring no length.
    fn chunked_body(length: usize) -> Reply {
        Reply::Whole {
            head: head("200 OK", "Transfer-Encoding: chunked\r\n"),
            body: chunked(&vec![b'x'; length]),
        }
    }

    /// A `200` that declares a `Content-Length` of `length` and sends no body until `wait` has passed
    /// with the connection still open.
    fn held(length: u64, wait: Duration) -> Reply {
        Reply::Held {
            head: head("200 OK", &format!("Content-Length: {length}\r\n")),
            body: vec![b'x'; 100],
            wait,
        }
    }

    /// The failure of a body too large: what showed it so, and the maximum it passed.
    fn oversize(error: &CollectorError) -> (Oversize, String) {
        let CollectorError::BodyTooLarge { oversize, maximum, .. } = error else {
            panic!("expected a body too large, not {}", rendered(error));
        };
        (*oversize, maximum.to_string())
    }

    #[test]
    fn a_response_of_exactly_the_maximum_is_read_whole_into_the_file_the_mapping_reads() {
        let server = RecordingServer::start("/feed.csv", vec![declared(1024)]);
        let directory = TempDir::new().unwrap();

        let downloaded = downloader("1KiB").download_to_file(server.url(), &directory.path().join("feed.csv")).unwrap();

        assert_eq!(fs::read(downloaded.path()).unwrap(), vec![b'x'; 1024]);
    }

    #[test]
    fn a_response_that_declares_one_byte_past_the_maximum_fails_naming_its_length_and_the_maximum() {
        let server = RecordingServer::start("/feed.csv", vec![declared(1025)]);
        let directory = TempDir::new().unwrap();
        let destination = directory.path().join("feed.csv");

        let error = downloader("1KiB").download_to_file(server.url(), &destination).unwrap_err();

        assert_eq!(oversize(&error), (Oversize::Declared(1025), "1KiB".to_owned()));
        assert_eq!(
            error.to_string(),
            format!(
                "'{}' is larger than the 1KiB an input may read: it declares a Content-Length of 1025 bytes",
                server.url()
            )
        );
        assert!(!destination.exists());
    }

    #[test]
    fn a_failure_for_a_body_too_large_says_on_its_second_line_what_raises_the_maximum() {
        let server = RecordingServer::start("/feed.csv", vec![declared(1025)]);

        let error = fetch(&server, "1KiB").unwrap_err();

        assert!(
            rendered(&error)
                .ends_with(" / An input's `maxBodySize` raises the maximum for every response read for its `source`, as in `maxBodySize: \"8GiB\"`"),
            "{}",
            rendered(&error)
        );
    }

    #[test]
    fn a_server_that_holds_back_a_body_declared_too_large_is_not_waited_on_and_sends_none_of_it() {
        let warm = RecordingServer::start("/warm.csv", vec![declared(3)]);
        let server = RecordingServer::start("/feed.csv", vec![held(1025, Duration::from_secs(3))]);
        let mut downloader = downloader("1KiB");
        // The first request also builds the HTTP client, which is no part of the wait under test.
        downloader.fetch(warm.url(), &RequestHeaders::default()).unwrap();
        let started = Instant::now();

        let error = downloader.fetch(server.url(), &RequestHeaders::default()).unwrap_err();

        assert!(started.elapsed() < Duration::from_secs(1), "waited {:?}", started.elapsed());
        assert_eq!(oversize(&error).0, Oversize::Declared(1025));
        drop(downloader);
        let connections = server.served();
        assert_eq!(connections.len(), 1);
        assert_eq!(connections[0].body_sent, 0);
    }

    #[test]
    fn a_chunked_body_of_exactly_the_maximum_is_read_and_one_byte_more_fails_as_counted_past_it() {
        let whole = RecordingServer::start("/feed.csv", vec![chunked_body(1024)]);
        let past = RecordingServer::start("/feed.csv", vec![chunked_body(1025)]);

        let fetched = fetch(&whole, "1KiB").unwrap();
        let error = fetch(&past, "1KiB").unwrap_err();

        assert_eq!(fetched.bytes(), vec![b'x'; 1024]);
        assert_eq!(oversize(&error).0, Oversize::Counted(1024));
        assert_eq!(
            error.to_string(),
            format!("'{}' is larger than the 1KiB an input may read: it went on past 1024 bytes", past.url())
        );
    }

    #[test]
    fn a_body_that_ends_where_the_connection_closes_is_counted_as_it_arrives() {
        let unframed = |length: usize| Reply::Whole {
            head: head("200 OK", ""),
            body: vec![b'x'; length],
        };
        let whole = RecordingServer::start("/feed.csv", vec![unframed(1024)]);
        let past = RecordingServer::start("/feed.csv", vec![unframed(1025)]);

        assert_eq!(fetch(&whole, "1KiB").unwrap().bytes(), vec![b'x'; 1024]);
        assert_eq!(oversize(&fetch(&past, "1KiB").unwrap_err()).0, Oversize::Counted(1024));
    }

    #[test]
    fn a_chunked_body_that_never_ends_fails_once_it_passes_the_maximum() {
        let server = RecordingServer::start(
            "/events",
            vec![Reply::Endless {
                head: head("200 OK", "Transfer-Encoding: chunked\r\n"),
                chunk: vec![b'x'; 100],
            }],
        );

        let error = fetch(&server, "1KiB").unwrap_err();

        assert_eq!(oversize(&error).0, Oversize::Counted(1024));
        let connections = server.served();
        assert_eq!(connections.len(), 1);
        assert!(connections[0].body_sent > 1024, "sent {}", connections[0].body_sent);
    }

    #[test]
    fn a_gzip_body_is_kept_and_counted_as_the_server_sent_it() {
        let gzip = |body: &[u8]| Reply::Whole {
            head: head("200 OK", &format!("Content-Encoding: gzip\r\nContent-Length: {}\r\n", body.len())),
            body: body.to_vec(),
        };
        let small = RecordingServer::start("/feed.csv", vec![gzip(INFLATES_TO_5000)]);
        let large = RecordingServer::start("/feed.csv", vec![gzip(INFLATES_TO_2000)]);
        let directory = TempDir::new().unwrap();

        let downloaded = downloader("1KiB").download_to_file(small.url(), &directory.path().join("feed.csv")).unwrap();
        let error = fetch(&large, "1KiB").unwrap_err();

        assert_eq!(fs::read(downloaded.path()).unwrap(), INFLATES_TO_5000);
        assert_eq!(oversize(&error).0, Oversize::Declared(1099));
    }

    #[test]
    fn without_a_stated_maximum_a_body_declared_one_byte_past_four_gibibytes_fails_before_a_byte_is_sent() {
        let server = RecordingServer::start("/archive.nc", vec![held(4_294_967_297, Duration::from_secs(3))]);
        let mut downloader = Downloader::new(
            UserAgent::from("cassiopeia/test".to_owned()),
            RequestHeaders::default(),
            MaxBodySize::default(),
            &RUNNING,
        );

        let error = downloader.fetch(server.url(), &RequestHeaders::default()).unwrap_err();

        assert_eq!(oversize(&error), (Oversize::Declared(4_294_967_297), "4GiB".to_owned()));
        assert!(
            error
                .to_string()
                .contains("the 4GiB an input may read: it declares a Content-Length of 4294967297 bytes"),
            "{error}"
        );
        drop(downloader);
        assert_eq!(server.served()[0].body_sent, 0);
    }

    #[test]
    fn a_body_declared_past_four_gibibytes_under_a_larger_maximum_is_read_and_fails_as_cut_short() {
        let cut_short = || Reply::Whole {
            head: head("200 OK", "Content-Length: 4294967297\r\n"),
            body: vec![b'x'; 100],
        };
        let server = RecordingServer::start("/archive.nc", vec![cut_short(), cut_short(), cut_short()]);

        let error = fetch(&server, "8GiB").unwrap_err();

        assert!(matches!(error, CollectorError::Http { .. }), "{}", rendered(&error));
        assert_eq!(server.served().len(), 3);
    }

    #[test]
    fn a_body_too_large_after_an_answer_to_ask_again_is_not_asked_for_a_third_time() {
        let busy = Reply::Whole {
            head: head("503 Service Unavailable", "Content-Length: 0\r\n"),
            body: Vec::new(),
        };
        let server = RecordingServer::start("/feed.csv", vec![busy, declared(1025)]);

        let error = fetch(&server, "1KiB").unwrap_err();

        assert_eq!(oversize(&error).0, Oversize::Declared(1025));
        assert_eq!(server.served().len(), 2);
    }

    #[test]
    fn a_body_cut_short_is_counted_from_zero_again_when_it_is_asked_for_again() {
        let cut_short = Reply::Whole {
            head: head("200 OK", "Content-Length: 1000\r\n"),
            body: vec![b'x'; 600],
        };
        let server = RecordingServer::start("/feed.csv", vec![cut_short, declared(1000)]);

        let fetched = fetch(&server, "1KiB").unwrap();

        assert_eq!(fetched.bytes(), vec![b'x'; 1000]);
        assert_eq!(server.served().len(), 2);
    }

    #[test]
    fn a_refusal_whose_body_passes_the_maximum_fails_with_its_status() {
        let server = RecordingServer::start(
            "/feed.csv",
            vec![Reply::Whole {
                head: head("404 Not Found", "Content-Length: 5000\r\n"),
                body: vec![b'x'; 5000],
            }],
        );

        let error = fetch(&server, "1KiB").unwrap_err();

        let CollectorError::HttpStatus { status, body, .. } = &error else {
            panic!("expected a status failure, not {}", rendered(&error));
        };
        assert_eq!(status.as_u16(), 404);
        assert!(
            matches!(body.capture(), BodyCapture::Truncated { total } if *total > 1024),
            "{:?}",
            body.capture()
        );
        assert_eq!(error.to_string(), format!("'{}' answered 404 Not Found", server.url()));
    }

    #[test]
    fn a_body_too_large_names_its_url_with_the_secret_masked() {
        let server = RecordingServer::start("/feed.csv", vec![declared(1025)]);
        let url = reading(&format!("{}?apikey=large-key-5c8", server.url()), "SOURCE_KEY", "large-key-5c8");

        let error = downloader("1KiB").fetch(&url, &RequestHeaders::default()).unwrap_err();

        let text = rendered(&error);
        assert!(text.contains("feed.csv?apikey=${SOURCE_KEY}' is larger than the 1KiB"), "{text}");
        assert!(!text.contains("large-key-5c8"), "{text}");
    }

    #[test]
    fn a_body_of_exactly_the_maximum_is_kept_whole() {
        let mut sink = BoundedSink::keeping(usize::MAX, kibibyte());

        sink.write_all(&[b'a'; 1000]).unwrap();
        sink.write_all(&[b'b'; 24]).unwrap();

        assert!(!sink.passed());
        let capture = sink.into_capture();
        assert_eq!(capture.capture(), &BodyCapture::Complete);
        assert_eq!(capture.bytes().len(), 1024);
    }

    #[test]
    fn one_byte_past_the_maximum_is_refused() {
        let mut sink = BoundedSink::keeping(usize::MAX, kibibyte());
        sink.write_all(&[b'a'; 1024]).unwrap();

        let refused = sink.write(b"b").unwrap_err();

        assert!(sink.passed());
        assert_eq!(refused.kind(), ErrorKind::FileTooLarge);
    }

    #[test]
    fn a_write_that_straddles_the_maximum_is_refused_whole() {
        let mut sink = BoundedSink::keeping(usize::MAX, kibibyte());
        sink.write_all(&[b'a'; 1000]).unwrap();

        assert!(sink.write(&[b'b'; 100]).is_err());
        assert!(sink.passed());
    }

    #[test]
    fn a_refusal_keeps_its_first_bytes_and_counts_the_rest() {
        let mut sink = BoundedSink::keeping(16, kibibyte());

        sink.write_all(&[b'x'; 600]).unwrap();

        let capture = sink.into_capture();
        assert_eq!(capture.bytes().len(), 16);
        assert_eq!(capture.capture(), &BodyCapture::Truncated { total: 600 });
    }

    #[test]
    fn a_refusal_past_the_maximum_reports_every_byte_it_was_written() {
        let mut sink = BoundedSink::keeping(16, kibibyte());
        sink.write_all(&[b'x'; 1000]).unwrap();

        assert!(sink.write(&[b'x'; 100]).is_err());

        assert_eq!(sink.into_capture().capture(), &BodyCapture::Truncated { total: 1100 });
    }
}
