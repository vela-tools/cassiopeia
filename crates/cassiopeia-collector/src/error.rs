use cassiopeia_common::{captured_body::CapturedBody, masked_url::MaskedUrl, request_header::RequestHeaderError};
use cassiopeia_json_lines::write_error::WriteError;
use cassiopeia_ngsi_v2::{paging::entity_page::PageDefect, tenancy::tenancy_header::TenancyHeader};
use cassiopeia_sensorthings::{
    paging::{next_link::NextLinkError, page::PageError},
    service_root::ServiceRoot,
};
use http::StatusCode;
use std::{io, path::PathBuf};
use url::Url;

/// The cap on a captured error-response body, which exists to be read by a person.
pub const ERROR_BODY_CAP: usize = 2 * 1024;

/// Errors that can occur during data collection.
#[derive(Debug, thiserror::Error)]
pub enum CollectorError {
    /// The HTTP client could not be built.
    #[error("HTTP client could not be created")]
    ClientInit {
        /// The failure reported by the HTTP layer.
        #[source]
        source: reqwest::Error,
    },

    /// An HTTP request never completed.
    #[error("HTTP request to '{url}' failed")]
    Http {
        /// The transport failure reported by the HTTP layer, stripped of the URL it would quote.
        #[source]
        source: reqwest::Error,
        /// The URL the request targeted, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
    },

    /// The server answered with a non-success status.
    ///
    /// The body is kept rather than discarded: a 4xx or 5xx answers with the server's own
    /// explanation, and throwing it away leaves a failed download with nothing to act on.
    #[error("'{url}' answered {status}")]
    HttpStatus {
        /// The URL the request targeted, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
        /// The status the server answered with.
        status: StatusCode,
        /// The server's explanation, as far as it was captured. Boxed so a captured body does not
        /// enlarge every `Result` in the collector and every pipeline error that wraps one.
        body: Box<CapturedBody>,
    },

    /// An I/O error occurred while accessing a file.
    #[error("I/O error at '{}'", path.display())]
    Io {
        /// The underlying operating-system error.
        #[source]
        source: io::Error,
        /// The path the operation targeted.
        path: PathBuf,
    },

    /// The header line of the snapshot at `path` is longer than a reader that tells a snapshot from
    /// other JSON by its first line looks into a file, so the snapshot could not be read back.
    #[error("the header line of the snapshot at '{}' is too long to be read back", path.display())]
    SnapshotHeaderTooLong {
        /// Why the header line was refused.
        #[source]
        source: WriteError,
        /// The path of the snapshot.
        path: PathBuf,
    },

    /// The downstream channel was closed before a payload could be sent, which means the pipeline is
    /// shutting down.
    #[error("downstream channel closed")]
    ChannelClosed,

    /// The run was being stopped, so collection from `url` ended before its next request: before the
    /// next page of a paged read, or before a download asked again after a `429` or a `5xx`.
    ///
    /// A read unwinds through this error once the run is being stopped. A
    /// [`Collector`](crate::collector::Collector) ends such a read with
    /// [`CollectionEnd::Stopped`](crate::collection_end::CollectionEnd::Stopped) rather than with
    /// this error, so only a command that reads a server outside a run fails with it.
    #[error("Collection from '{url}' stopped because the run is being stopped")]
    Interrupted {
        /// The URL collection read from: the source of a paged read, or the URL a download asked
        /// for, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
    },

    /// An incremental read was started without the positions its cursor committed, so it could not
    /// tell where to resume or keep what it read.
    #[error("The incremental read of '{root}' was started without the positions of its cursor")]
    CursorWithheld {
        /// The service root of the read. Boxed so a root does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        root: Box<ServiceRoot>,
    },

    /// A page linked back to a page its traversal had already read, so following it would never end.
    #[error("'{link}' links back to a page already read, so it is not followed")]
    LinkLoop {
        /// The link, resolved. Boxed so a URL does not enlarge every `Result` in the collector.
        link: Box<Url>,
    },

    /// A page's `@iot.nextLink` is not followed.
    #[error("The next link of '{page}' is not followed")]
    NextLink {
        /// The page that carries the link. Boxed so a URL does not enlarge every `Result` in the
        /// collector.
        page: Box<Url>,
        /// Why it is not followed.
        source: NextLinkError,
    },

    /// A server answered a request with a body that is no page of a collection.
    #[error("'{url}' answered with no page of a collection")]
    PageUnreadable {
        /// The URL the page was requested from. Boxed so a URL does not enlarge every `Result` in the
        /// collector.
        url: Box<Url>,
        /// What the body is not.
        source: PageError,
    },

    /// A broker answered a request of a read with a body that is no page of entities.
    #[error("'{url}' answered with no page of entities")]
    NgsiV2Page {
        /// The URL the page was requested from. Boxed so a URL does not enlarge every `Result` in the
        /// collector.
        url: Box<Url>,
        /// What the body is not.
        #[source]
        defect: PageDefect,
    },

    /// A broker refused `options=skipForwarding`, which keeps a read to its own entities, as an
    /// option it does not know: it is older than Orion 3.1.0, which introduced the option.
    #[error(
        "'{url}' answered that the broker does not know `options=skipForwarding`, so it is older than Orion 3.1.0, and reading a broker needs Orion 3.1.0 or newer"
    )]
    SkipForwardingUnknown {
        /// The URL the broker refused. Boxed so a URL does not enlarge every `Result` in the
        /// collector.
        url: Box<Url>,
    },

    /// A header that names where in a broker a read reads could not be written into its requests.
    #[error("the `{header}` header of a read of a broker could not be written")]
    TenancyHeader {
        /// The header.
        header: TenancyHeader,
        /// Why it could not be written.
        #[source]
        source: RequestHeaderError,
    },

    /// A file extension carried path structure and could not name a downloaded source.
    #[error("invalid file extension: '{value}'")]
    InvalidFileExtension {
        /// The rejected extension value.
        value: String,
    },
}

#[cfg(test)]
mod tests {
    use crate::error::CollectorError;
    use cassiopeia_common::{captured_body::CapturedBody, masked_url::MaskedUrl};
    use cassiopeia_json_lines::write_error::WriteError;
    use http::StatusCode;
    use std::{error::Error, path::PathBuf};
    use url::Url;

    #[test]
    fn a_status_failure_names_the_url_and_the_status() {
        let error = CollectorError::HttpStatus {
            url: Box::new(MaskedUrl::plain(Url::parse("https://schemas.example.org/Sensor.json").unwrap())),
            status: StatusCode::NOT_FOUND,
            body: Box::new(CapturedBody::capped(b"no such schema".to_vec(), 2048)),
        };
        let message = error.to_string();

        assert!(message.contains("Sensor.json"));
        assert!(message.contains("404"));
    }

    #[test]
    fn a_header_too_long_names_the_snapshot_and_the_lengths() {
        let error = CollectorError::SnapshotHeaderTooLong {
            source: WriteError::HeaderTooLong { length: 5000, limit: 4096 },
            path: PathBuf::from("/tmp/snapshot.jsonl"),
        };

        assert_eq!(
            error.to_string(),
            "the header line of the snapshot at '/tmp/snapshot.jsonl' is too long to be read back"
        );
        assert!(error.source().unwrap().to_string().contains("5000"));
    }
}
