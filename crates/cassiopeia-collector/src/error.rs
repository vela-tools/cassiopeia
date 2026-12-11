use crate::{
    oversize::{Oversize, RaiseMaximum},
    redirect::refusal::RedirectRefusal,
};
use cassiopeia_common::{
    captured_body::CapturedBody,
    http_retry::backoff::RetryAfterTooLong,
    masked_url::MaskedUrl,
    max_body_size::MaxBodySize,
    request_header::RequestHeaderError,
};
use cassiopeia_json_lines::write_error::WriteError;
use cassiopeia_ngsi_v2::{
    paging::entity_page::PageDefect,
    request::registrations_answer::RegistrationsDefect,
    tenancy::tenancy_header::TenancyHeader,
    types_listing::types_page::TypesDefect,
};
use cassiopeia_sensorthings::paging::{next_link::NextLinkError, page::PageError};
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

    /// A server answered with a body larger than the most an input may read, so the read stopped
    /// there and nothing of the body is handed on.
    ///
    /// The body is not asked for again, since asking again meets the same body.
    #[error("'{url}' is larger than the {maximum} an input may read: {oversize}")]
    BodyTooLarge {
        /// The URL the request targeted, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
        /// The most bytes the body could hold.
        maximum: MaxBodySize,
        /// What showed the body to be larger.
        oversize: Oversize,
        /// What raises the maximum, the failure's second line.
        #[source]
        advice: RaiseMaximum,
    },

    /// A success's body could not be stored where it was written as it arrived, such as the
    /// temporary file of a download, so the read stopped there and nothing of the body is handed on.
    ///
    /// The body is not asked for again, since asking again cannot mend the store.
    #[error("'{url}' served a body that could not be stored")]
    BodyUnstored {
        /// The URL the request targeted, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
        /// The failure of the store.
        #[source]
        source: io::Error,
    },

    /// The server answered a `429` or a `5xx` and asked for a longer wait before the next request
    /// than Cassiopeia waits out, so its answer is final.
    #[error("'{url}' answered {status} and asked for too long a wait to be asked again")]
    RetryAfterTooLong {
        /// The URL the request targeted, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
        /// The status the server answered with.
        status: StatusCode,
        /// The server's explanation, as far as it was captured. Boxed so a captured body does not
        /// enlarge every `Result` in the collector and every pipeline error that wraps one.
        body: Box<CapturedBody>,
        /// The wait the server asked for.
        #[source]
        source: RetryAfterTooLong,
    },

    /// A redirect led where a request does not follow: to another server while the request carries
    /// headers, from `https` to `http`, to an address that is not public, or past the most redirects
    /// a request follows.
    #[error("'{url}' redirected to '{to}', which is not followed")]
    RedirectRefused {
        /// The URL the request targeted, masked. Boxed so a URL does not enlarge every `Result` in the
        /// collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
        /// The URL the redirect led to, masked as the request's own. Boxed for the same reason.
        to: Box<MaskedUrl>,
        /// Why the redirect is not followed.
        #[source]
        reason: RedirectRefusal,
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
    #[error("The incremental read of '{url}' was started without the positions of its cursor")]
    CursorWithheld {
        /// The source of the read: a SensorThings service root or an NGSI-v2 API root. Boxed so a URL
        /// does not enlarge every `Result` in the collector and every pipeline error that wraps one.
        url: Box<MaskedUrl>,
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

    /// A broker that does not know `options=skipForwarding`, which keeps a read to its own entities,
    /// holds a registration of a context provider, so every query of a read would be forwarded.
    #[error(
        "'{url}' lists a registration of a context provider, and the broker is older than Orion 3.1.0, as it does not know `options=skipForwarding`, so its queries are forwarded to the providers and a read cannot be kept to the broker's own entities"
    )]
    BrokerForwards {
        /// The URL of the registrations request. Boxed so a URL does not enlarge every `Result` in
        /// the collector.
        url: Box<Url>,
    },

    /// A broker that does not know `options=skipForwarding` could not list its registrations before
    /// a read's first page, so the read cannot tell whether its queries would be forwarded.
    #[error(
        "the broker is older than Orion 3.1.0, as it does not know `options=skipForwarding`, and '{url}' did not list its registrations of context providers, so a read cannot tell whether its queries are forwarded to them: a broker older than Orion 1.13.0, the oldest Cassiopeia reads, cannot list them, and neither can one behind a proxy that does not let the request through"
    )]
    RegistrationsUnlisted {
        /// The URL of the registrations request. Boxed so a URL does not enlarge every `Result` in
        /// the collector.
        url: Box<Url>,
        /// How the registrations request failed: the status or the transport failure it ended
        /// with, or the body it was answered with that is no list of registrations. Boxed, since it
        /// is an error of this kind.
        #[source]
        reason: Box<CollectorError>,
    },

    /// A broker answered the request for its registrations with a body that is no list of
    /// registrations.
    #[error("'{url}' answered with no list of registrations")]
    RegistrationsUnreadable {
        /// The URL of the registrations request. Boxed so a URL does not enlarge every `Result` in
        /// the collector.
        url: Box<Url>,
        /// What the body is not.
        #[source]
        defect: RegistrationsDefect,
    },

    /// A broker answered a request for the entity types it holds with a body that is no list of
    /// entity types.
    #[error("'{url}' answered with no list of entity types")]
    NgsiV2TypesUnreadable {
        /// The URL of the types request. Boxed so a URL does not enlarge every `Result` in the
        /// collector.
        url: Box<Url>,
        /// What the body is not.
        #[source]
        defect: TypesDefect,
    },

    /// A broker answered a request for a page of the entity types it holds with the page before it:
    /// it, or a proxy before it, ignores the `offset`, so the listing would never end.
    #[error("'{url}' answered with the entity types of the page before it, so the broker does not page its list of entity types by `offset`")]
    NgsiV2TypesUnpaged {
        /// The URL of the types request. Boxed so a URL does not enlarge every `Result` in the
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
