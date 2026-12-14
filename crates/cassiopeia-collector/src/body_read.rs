use crate::{error::ERROR_BODY_CAP, oversize::Oversize};
use cassiopeia_common::{captured_body::CapturedBody, max_body_size::MaxBodySize};
use reqwest::blocking::Response;
use std::io::{Error as IoError, ErrorKind, Result as IoResult, Write};

/// The body of one answer, read up to the most an input may read.
pub(crate) enum AnsweredBody<S> {
    /// A success's body, written whole into the store opened for it.
    Served(S),
    /// A success's body, larger than the maximum, so it was not read to its end.
    TooLarge(Oversize),
    /// A success's body whose store could not be opened or failed a write, so the read stopped at
    /// that failure.
    Unstored(IoError),
    /// A refusal's body: its first bytes, which stop at [`ERROR_BODY_CAP`] or the maximum, whichever
    /// is less.
    Refused(CapturedBody),
}

/// Reads the body of `response` up to `maximum`, writing a success's body into the store `open`
/// opens for it.
///
/// A success whose `Content-Length` declares more than the maximum is refused before any byte of
/// its body is read, and before its store is opened. Any other body is counted as it is read, after
/// the framing of its transfer is removed and before any content coding is undone, and the read
/// stops at the first write that takes it past the maximum, so a body that never ends is not waited
/// on. Dropping the response then closes its connection, so no more of the body is read.
///
/// A success's body goes into its store as it arrives, so no more of it passes through memory at
/// once than one read of the response returns. The store is handed back only once the whole body
/// is in it; on any other end it is dropped with the read.
///
/// A refusal's body is read only as far as its first bytes, [`ERROR_BODY_CAP`] of them or the
/// maximum, whichever is less, since it is read for the server's explanation and the status is the
/// failure. The read stops at the first write past them, so a refusal of any length is read and
/// waited on no longer than its first bytes take to arrive. How long it was is the length its
/// `Content-Length` declares, and is not known when it declares none. No store is opened for it.
///
/// # Errors
///
/// Returns the transport failure that cut a success's body short, stripped of the URL reqwest would
/// quote. A refusal's body that cannot be read is captured as unreadable instead, since the status
/// is the failure.
pub(crate) fn read_body<S: Write>(mut response: Response, maximum: MaxBodySize, open: impl FnOnce() -> IoResult<S>) -> Result<AnsweredBody<S>, reqwest::Error> {
    if !response.status().is_success() {
        let declared = response.content_length();
        // A maximum past what an address can hold is past the cap as well.
        let keep = usize::try_from(maximum.bytes()).map_or(ERROR_BODY_CAP, |maximum| maximum.min(ERROR_BODY_CAP));
        let mut head = KeptHead::new(keep);
        let read = response.copy_to(&mut head);
        return Ok(AnsweredBody::Refused(match read {
            Err(source) if !head.cut => CapturedBody::unreadable(&source.without_url()),
            Ok(_) | Err(_) => head.into_capture(declared),
        }));
    }

    if let Some(declared) = response.content_length()
        && declared > maximum.bytes()
    {
        return Ok(AnsweredBody::TooLarge(Oversize::Declared(declared)));
    }
    let store = match open() {
        Ok(store) => store,
        Err(failure) => return Ok(AnsweredBody::Unstored(failure)),
    };
    let mut sink = BoundedSink::new(store, maximum);
    match response.copy_to(&mut sink) {
        Ok(_) => match sink.store.flush() {
            Ok(()) => Ok(AnsweredBody::Served(sink.store)),
            Err(failure) => Ok(AnsweredBody::Unstored(failure)),
        },
        Err(_) if sink.passed() => Ok(AnsweredBody::TooLarge(Oversize::Counted(maximum.bytes()))),
        Err(source) => match sink.store_failure {
            Some(failure) => Ok(AnsweredBody::Unstored(failure)),
            None => Err(source.without_url()),
        },
    }
}

/// Where a body is written as it is read: it counts every byte, refuses the write that would take
/// the count past the maximum, and hands every other write on to the store under it.
struct BoundedSink<S> {
    /// Where the body's bytes go.
    store: S,
    /// How many bytes the body was written, the refused write's among them.
    count: u64,
    /// The most bytes the body may hold.
    maximum: u64,
    /// The failure the store answered a write with, kept whole, since reqwest folds the error a
    /// write returns into a transport failure of its own.
    store_failure: Option<IoError>,
}

impl<S> BoundedSink<S> {
    /// A sink that hands a body to `store` and refuses one past `maximum`.
    const fn new(store: S, maximum: MaxBodySize) -> BoundedSink<S> {
        BoundedSink {
            store,
            count: 0,
            maximum: maximum.bytes(),
            store_failure: None,
        }
    }

    /// Whether the body went on past the maximum.
    const fn passed(&self) -> bool {
        self.count > self.maximum
    }
}

impl<S: Write> Write for BoundedSink<S> {
    fn write(&mut self, bytes: &[u8]) -> IoResult<usize> {
        self.count = self.count.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        if self.passed() {
            return Err(ErrorKind::FileTooLarge.into());
        }
        if let Err(failure) = self.store.write_all(bytes) {
            let kind = failure.kind();
            self.store_failure = Some(failure);
            return Err(kind.into());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> IoResult<()> {
        self.store.flush()
    }
}

/// Where a refusal's body is written as it is read: it keeps the body's first bytes and refuses the
/// write that goes past them, so the read stops there.
struct KeptHead {
    /// The body's first bytes, never more than `keep`.
    head: Vec<u8>,
    /// How many of the body's first bytes are kept.
    keep: usize,
    /// Whether the body went on past the bytes kept, so its read was stopped.
    cut: bool,
}

impl KeptHead {
    /// A sink that keeps a body's first `keep` bytes.
    const fn new(keep: usize) -> KeptHead {
        KeptHead {
            head: Vec::new(),
            keep,
            cut: false,
        }
    }

    /// The bytes kept, as the capture of a body whose `Content-Length` declared `declared`, when it
    /// declared a length.
    fn into_capture(self, declared: Option<u64>) -> CapturedBody {
        match (self.cut, declared) {
            (false, Some(_) | None) => CapturedBody::capped(self.head, self.keep),
            // A length past what an address can hold is reported as the most it can.
            (true, Some(total)) => CapturedBody::counted(self.head, usize::try_from(total).unwrap_or(usize::MAX), self.keep),
            (true, None) => CapturedBody::cut(self.head, self.keep),
        }
    }
}

impl Write for KeptHead {
    fn write(&mut self, bytes: &[u8]) -> IoResult<usize> {
        let room = self.keep.saturating_sub(self.head.len());
        self.head.extend(bytes.iter().take(room));
        if bytes.len() > room {
            self.cut = true;
            return Err(ErrorKind::FileTooLarge.into());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> IoResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        body_read::{BoundedSink, KeptHead},
        downloader::Downloader,
        error::{CollectorError, ERROR_BODY_CAP},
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
        path::Path,
        str::FromStr,
        thread,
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

    /// A `200` whose `Content-Length` declares 1000 bytes, of which it sends 600 before it closes.
    fn cut_short() -> Reply {
        Reply::Whole {
            head: head("200 OK", "Content-Length: 1000\r\n"),
            body: vec![b'y'; 600],
        }
    }

    /// The name of every entry `folder` holds, in order.
    fn entries(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// The size of the largest file `folder` holds, zero when it holds none.
    fn largest_file(folder: &Path) -> u64 {
        fs::read_dir(folder)
            .unwrap()
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .map(|metadata| metadata.len())
            .max()
            .unwrap_or(0)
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
    fn a_download_is_written_to_disk_while_its_body_is_still_arriving() {
        let server = RecordingServer::start(
            "/archive.nc",
            vec![Reply::Paused {
                head: head("200 OK", "Content-Length: 2048\r\n"),
                first: vec![b'x'; 1024],
                rest: vec![b'y'; 1024],
                pause: Duration::from_secs(3),
            }],
        );
        let directory = TempDir::new().unwrap();
        let destination = directory.path().join("archive.nc");
        let url = server.url().clone();
        let download = thread::spawn(move || downloader("1MiB").download_to_file(&url, &destination));

        // Polled for at most 2s, well inside the server's pause before the rest of the body.
        let written_in_the_pause = (0..200)
            .map(|_| {
                thread::sleep(Duration::from_millis(10));
                largest_file(directory.path())
            })
            .find(|&written| written >= 1024)
            .unwrap_or(0);
        let downloaded = download.join().unwrap().unwrap();

        assert_eq!(written_in_the_pause, 1024);
        assert_eq!(fs::read(downloaded.path()).unwrap(), [vec![b'x'; 1024], vec![b'y'; 1024]].concat());
    }

    #[test]
    fn a_download_cut_short_and_asked_for_again_holds_only_the_body_served_whole() {
        let server = RecordingServer::start("/feed.csv", vec![cut_short(), declared(1000)]);
        let directory = TempDir::new().unwrap();

        let downloaded = downloader("1KiB").download_to_file(server.url(), &directory.path().join("feed.csv")).unwrap();

        assert_eq!(fs::read(downloaded.path()).unwrap(), vec![b'x'; 1000]);
        assert_eq!(entries(directory.path()), ["feed.csv"]);
    }

    #[test]
    fn a_download_cut_short_on_every_attempt_leaves_its_folder_empty() {
        let server = RecordingServer::start("/feed.csv", vec![cut_short(), cut_short(), cut_short()]);
        let directory = TempDir::new().unwrap();

        let error = downloader("1KiB")
            .download_to_file(server.url(), &directory.path().join("feed.csv"))
            .unwrap_err();

        assert!(matches!(error, CollectorError::Http { .. }), "{}", rendered(&error));
        assert_eq!(entries(directory.path()), Vec::<String>::new());
    }

    #[test]
    fn a_download_that_goes_on_past_the_maximum_leaves_its_folder_empty() {
        let server = RecordingServer::start("/feed.csv", vec![chunked_body(1025)]);
        let directory = TempDir::new().unwrap();

        let error = downloader("1KiB")
            .download_to_file(server.url(), &directory.path().join("feed.csv"))
            .unwrap_err();

        assert_eq!(oversize(&error).0, Oversize::Counted(1024));
        assert_eq!(entries(directory.path()), Vec::<String>::new());
    }

    #[test]
    fn a_download_replaces_a_file_already_at_its_destination() {
        let server = RecordingServer::start("/feed.csv", vec![declared(3)]);
        let directory = TempDir::new().unwrap();
        let destination = directory.path().join("feed.csv");
        fs::write(&destination, "an earlier download").unwrap();

        downloader("1KiB").download_to_file(server.url(), &destination).unwrap();

        assert_eq!(fs::read(&destination).unwrap(), b"xxx");
        assert_eq!(entries(directory.path()), ["feed.csv"]);
    }

    #[test]
    fn a_failed_download_leaves_a_file_already_at_its_destination_as_it_was() {
        let server = RecordingServer::start("/feed.csv", vec![chunked_body(1025)]);
        let directory = TempDir::new().unwrap();
        let destination = directory.path().join("feed.csv");
        fs::write(&destination, "an earlier download").unwrap();

        let error = downloader("1KiB").download_to_file(server.url(), &destination).unwrap_err();

        assert_eq!(oversize(&error).0, Oversize::Counted(1024));
        assert_eq!(fs::read_to_string(&destination).unwrap(), "an earlier download");
        assert_eq!(entries(directory.path()), ["feed.csv"]);
    }

    #[test]
    fn a_download_into_a_folder_that_is_gone_fails_as_unstored_and_is_not_asked_for_again() {
        let server = RecordingServer::start("/feed.csv", vec![declared(3)]);
        let directory = TempDir::new().unwrap();
        let destination = directory.path().join("gone").join("feed.csv");

        let error = downloader("1KiB").download_to_file(server.url(), &destination).unwrap_err();

        let CollectorError::BodyUnstored { url, source } = &error else {
            panic!("expected a body that could not be stored, not {}", rendered(&error));
        };
        assert_eq!(**url, *server.url());
        assert_eq!(source.kind(), ErrorKind::NotFound);
        assert_eq!(error.to_string(), format!("'{}' served a body that could not be stored", server.url()));
        assert_eq!(server.served().len(), 1);
    }

    #[test]
    fn a_destination_that_names_no_file_fails_before_a_request_is_sent() {
        // A server that answers nothing, so a request sent fails in transport rather than on its path.
        let server = RecordingServer::start("/feed.csv", Vec::new());

        let error = downloader("1KiB").download_to_file(server.url(), Path::new("")).unwrap_err();

        assert!(
            matches!(&error, CollectorError::Io { source, .. } if source.kind() == ErrorKind::InvalidFilename),
            "{}",
            rendered(&error)
        );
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
        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5000 });
        assert_eq!(body.bytes().len(), 1024);
        assert_eq!(error.to_string(), format!("'{}' answered 404 Not Found", server.url()));
    }

    #[test]
    fn a_refusal_is_read_no_further_than_its_first_bytes_while_the_rest_is_still_coming() {
        let warm = RecordingServer::start("/warm.csv", vec![declared(3)]);
        let server = RecordingServer::start(
            "/feed.csv",
            vec![Reply::Paused {
                head: head("404 Not Found", ""),
                first: vec![b'x'; 4096],
                rest: vec![b'y'; 16],
                pause: Duration::from_secs(3),
            }],
        );
        let mut downloader = downloader("4GiB");
        // The first request also builds the HTTP client, which is no part of the wait under test.
        downloader.fetch(warm.url(), &RequestHeaders::default()).unwrap();
        let started = Instant::now();

        let error = downloader.fetch(server.url(), &RequestHeaders::default()).unwrap_err();

        assert!(started.elapsed() < Duration::from_secs(1), "waited {:?}", started.elapsed());
        let CollectorError::HttpStatus { status, body, .. } = &error else {
            panic!("expected a status failure, not {}", rendered(&error));
        };
        assert_eq!(status.as_u16(), 404);
        assert_eq!(body.capture(), &BodyCapture::Cut);
        assert_eq!(body.bytes(), vec![b'x'; ERROR_BODY_CAP]);
    }

    #[test]
    fn a_refusal_declared_longer_than_its_first_bytes_keeps_them_and_reports_the_length_it_declared() {
        let server = RecordingServer::start(
            "/feed.csv",
            vec![Reply::Whole {
                head: head("404 Not Found", "Content-Length: 5000\r\n"),
                body: vec![b'x'; 5000],
            }],
        );

        let error = fetch(&server, "4GiB").unwrap_err();

        let CollectorError::HttpStatus { body, .. } = &error else {
            panic!("expected a status failure, not {}", rendered(&error));
        };
        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5000 });
        assert_eq!(body.bytes().len(), ERROR_BODY_CAP);
    }

    #[test]
    fn a_refusal_whose_first_bytes_end_inside_a_character_is_echoed_without_it() {
        // The last byte kept is the first of a two-byte 'é', so the read stops inside a character.
        let sent = [vec![b'x'; ERROR_BODY_CAP - 1], "é".repeat(1000).into_bytes()].concat();
        let server = RecordingServer::start(
            "/feed.csv",
            vec![Reply::Whole {
                head: head("404 Not Found", &format!("Content-Length: {}\r\n", sent.len())),
                body: sent,
            }],
        );

        let error = fetch(&server, "4GiB").unwrap_err();

        let CollectorError::HttpStatus { body, .. } = &error else {
            panic!("expected a status failure, not {}", rendered(&error));
        };
        assert_eq!(
            body.capture(),
            &BodyCapture::Truncated {
                total: ERROR_BODY_CAP - 1 + 2000
            }
        );
        assert_eq!(body.bytes(), vec![b'x'; ERROR_BODY_CAP - 1]);
        assert!(!body.text().contains('\u{fffd}'));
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
    fn a_body_of_exactly_the_maximum_is_handed_to_its_store_whole() {
        let mut sink = BoundedSink::new(Vec::new(), kibibyte());

        sink.write_all(&[b'a'; 1000]).unwrap();
        sink.write_all(&[b'b'; 24]).unwrap();

        assert!(!sink.passed());
        assert_eq!(sink.store, [vec![b'a'; 1000], vec![b'b'; 24]].concat());
    }

    #[test]
    fn one_byte_past_the_maximum_is_refused() {
        let mut sink = BoundedSink::new(Vec::new(), kibibyte());
        sink.write_all(&[b'a'; 1024]).unwrap();

        let refused = sink.write(b"b").unwrap_err();

        assert!(sink.passed());
        assert_eq!(refused.kind(), ErrorKind::FileTooLarge);
    }

    #[test]
    fn a_write_that_straddles_the_maximum_is_refused_whole_and_none_of_it_is_stored() {
        let mut sink = BoundedSink::new(Vec::new(), kibibyte());
        sink.write_all(&[b'a'; 1000]).unwrap();

        assert!(sink.write(&[b'b'; 100]).is_err());
        assert!(sink.passed());
        assert_eq!(sink.store, vec![b'a'; 1000]);
    }

    #[test]
    fn a_store_that_fails_a_write_keeps_its_own_failure_apart_from_the_maximum() {
        let mut room = [0_u8; 4];
        let mut sink = BoundedSink::new(&mut room[..], kibibyte());

        let refused = sink.write(&[b'x'; 10]).unwrap_err();

        assert!(!sink.passed());
        assert_eq!(refused.kind(), ErrorKind::WriteZero);
        assert_eq!(sink.store_failure.map(|failure| failure.kind()), Some(ErrorKind::WriteZero));
    }

    #[test]
    fn a_refusal_head_keeps_its_first_bytes_and_refuses_the_write_past_them() {
        let mut head = KeptHead::new(16);

        let refused = head.write_all(&[b'x'; 600]).unwrap_err();

        assert_eq!(refused.kind(), ErrorKind::FileTooLarge);
        assert!(head.cut);
        let capture = head.into_capture(None);
        assert_eq!(capture.bytes(), [b'x'; 16]);
        assert_eq!(capture.capture(), &BodyCapture::Cut);
    }

    #[test]
    fn a_refusal_head_that_stops_inside_a_character_leaves_that_character_out() {
        let mut head = KeptHead::new(16);

        assert!(head.write_all(&[vec![b'x'; 15], "éé".as_bytes().to_vec()].concat()).is_err());

        let capture = head.into_capture(None);
        assert_eq!(capture.bytes(), [b'x'; 15]);
        assert_eq!(capture.capture(), &BodyCapture::Cut);
    }

    #[test]
    fn a_refusal_head_cut_short_reports_the_length_its_content_length_declared() {
        let mut head = KeptHead::new(16);

        assert!(head.write_all(&[b'x'; 600]).is_err());

        assert_eq!(head.into_capture(Some(600)).capture(), &BodyCapture::Truncated { total: 600 });
    }

    #[test]
    fn a_refusal_shorter_than_what_is_kept_is_captured_complete() {
        let mut head = KeptHead::new(16);

        head.write_all(b"no such feed").unwrap();

        let capture = head.into_capture(Some(12));
        assert_eq!(capture.bytes(), b"no such feed");
        assert_eq!(capture.capture(), &BodyCapture::Complete);
    }

    #[test]
    fn a_refusal_of_exactly_what_is_kept_is_captured_complete() {
        let mut head = KeptHead::new(16);

        head.write_all(&[b'x'; 16]).unwrap();

        assert!(!head.cut);
        assert_eq!(head.into_capture(None).capture(), &BodyCapture::Complete);
    }
}
