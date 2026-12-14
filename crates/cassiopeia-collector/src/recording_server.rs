//! A server for the collector's tests that answers each connection with raw bytes, as a script
//! says, and records how much body it sent before the connection ended.

use cassiopeia_common::masked_url::MaskedUrl;
use std::{
    io::{Read, Write},
    iter,
    net::{TcpListener, TcpStream},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};
use url::Url;

/// How long the server waits for a request, and a test for what the server recorded.
const PATIENCE: Duration = Duration::from_secs(10);

/// The most body an endless answer sends, so a client that never stops reading cannot keep a test
/// running.
const ENDLESS_CAP: u64 = 64 * 1024 * 1024;

/// How the server answers one connection.
pub(crate) enum Reply {
    /// Sends the head and then the body as they are, and closes the connection.
    Whole {
        /// The status line and headers, ending in the blank line.
        head: String,
        /// The body as it goes on the wire, framing and all.
        body: Vec<u8>,
    },
    /// Sends the head, then waits up to `wait` for the client to close the connection, and sends the
    /// body only if it has not.
    Held {
        /// The status line and headers, ending in the blank line.
        head: String,
        /// The body sent if the client is still there once the wait is over.
        body: Vec<u8>,
        /// How long the client has to close the connection.
        wait: Duration,
    },
    /// Sends the head and the first part of the body, waits `pause` with the connection open, then
    /// sends the rest of the body and closes the connection.
    Paused {
        /// The status line and headers, ending in the blank line.
        head: String,
        /// The part of the body sent before the pause.
        first: Vec<u8>,
        /// The part of the body sent after the pause.
        rest: Vec<u8>,
        /// How long the server waits between the two parts.
        pause: Duration,
    },
    /// Sends the head, then `chunk` as one HTTP/1.1 chunk after another, until the client closes the
    /// connection.
    Endless {
        /// The status line and headers, ending in the blank line.
        head: String,
        /// The data of every chunk.
        chunk: Vec<u8>,
    },
}

/// What the server sent on one connection.
pub(crate) struct Served {
    /// How many bytes the server sent after the head before the connection ended, framing and all.
    pub(crate) body_sent: u64,
}

/// A server on a port of its own that answers one connection for each reply of its script, in
/// order, and then stops listening, so a further request is refused.
pub(crate) struct RecordingServer {
    /// The URL the server serves.
    url: MaskedUrl,
    /// What the server sent on each connection, in the order they ended.
    served: Receiver<Served>,
}

impl RecordingServer {
    /// Starts a server that serves `path` as `replies` say, one connection each.
    pub(crate) fn start(path: &str, replies: Vec<Reply>) -> RecordingServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, served) = channel();
        thread::spawn(move || serve(&listener, replies, &sender));
        RecordingServer {
            url: MaskedUrl::plain(Url::parse(&format!("http://127.0.0.1:{port}{path}")).unwrap()),
            served,
        }
    }

    /// The URL the server serves.
    pub(crate) const fn url(&self) -> &MaskedUrl {
        &self.url
    }

    /// What the server sent on every connection it answered, waiting for each to end.
    pub(crate) fn served(&self) -> Vec<Served> {
        iter::from_fn(|| self.served.recv_timeout(PATIENCE).ok()).collect()
    }
}

/// The head of an answer of `status`, such as `200 OK`, with `headers`, each line ending in `\r\n`,
/// on a connection that closes once the answer ends.
pub(crate) fn head(status: &str, headers: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{headers}Connection: close\r\n\r\n")
}

/// `data` framed as a chunked body (RFC 9112 section 7.1), in chunks of at most 100 bytes.
pub(crate) fn chunked(data: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    for chunk in data.chunks(100) {
        body.extend(format!("{:x}\r\n", chunk.len()).into_bytes());
        body.extend(chunk);
        body.extend(b"\r\n");
    }
    body.extend(b"0\r\n\r\n");
    body
}

/// Answers one connection for each of `replies`, once its request has arrived, telling `sender`
/// what it sent on each.
fn serve(listener: &TcpListener, replies: Vec<Reply>, sender: &Sender<Served>) {
    for reply in replies {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        read_request(&mut stream);
        let body_sent = answer(&mut stream, reply);
        if sender.send(Served { body_sent }).is_err() {
            return;
        }
    }
}

/// Reads the head of the request `stream` carries, so the answer follows a whole request.
fn read_request(stream: &mut TcpStream) {
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut request = Vec::new();
    let mut buffer = [0_u8; 1024];
    while !request.ends_with(b"\r\n\r\n") {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend(&buffer[..read]),
        }
    }
}

/// Answers on `stream` as `reply` says, and returns how many bytes it sent after the head.
fn answer(stream: &mut TcpStream, reply: Reply) -> u64 {
    match reply {
        Reply::Whole { head, body } => {
            if stream.write_all(head.as_bytes()).is_err() || stream.write_all(&body).is_err() {
                return 0;
            }
            u64::try_from(body.len()).unwrap()
        }
        Reply::Held { head, body, wait } => {
            if stream.write_all(head.as_bytes()).is_err() {
                return 0;
            }
            stream.set_read_timeout(Some(wait)).unwrap();
            // A read that ends at once is the client closing the connection; one that times out is
            // the client still waiting.
            if matches!(stream.read(&mut [0_u8; 1]), Ok(0)) {
                return 0;
            }
            if stream.write_all(&body).is_err() {
                return 0;
            }
            u64::try_from(body.len()).unwrap()
        }
        Reply::Paused { head, first, rest, pause } => {
            if stream.write_all(head.as_bytes()).is_err() || stream.write_all(&first).is_err() || stream.flush().is_err() {
                return 0;
            }
            thread::sleep(pause);
            if stream.write_all(&rest).is_err() {
                return u64::try_from(first.len()).unwrap();
            }
            u64::try_from(first.len() + rest.len()).unwrap()
        }
        Reply::Endless { head, chunk } => {
            if stream.write_all(head.as_bytes()).is_err() {
                return 0;
            }
            let frame = [format!("{:x}\r\n", chunk.len()).into_bytes(), chunk, b"\r\n".to_vec()].concat();
            let mut sent = 0;
            while sent < ENDLESS_CAP && stream.write_all(&frame).is_ok() {
                sent += u64::try_from(frame.len()).unwrap();
            }
            sent
        }
    }
}
