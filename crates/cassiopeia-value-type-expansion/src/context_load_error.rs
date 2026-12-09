use thiserror::Error;

/// Why a remote `@context` document could not be loaded.
#[derive(Debug, Error)]
pub enum ContextLoadError {
    /// The HTTP client could not be built.
    #[error("The HTTP client could not be built")]
    Client(#[source] reqwest::Error),

    /// The request did not complete: a connection, TLS or timeout failure.
    #[error("The request failed")]
    Request(#[source] reqwest::Error),

    /// The server answered with a status other than success.
    #[error("The server answered {status}")]
    Status {
        /// The status the server answered with.
        status: reqwest::StatusCode,
    },

    /// The response body is not JSON.
    #[error("The document is not JSON")]
    Body(#[source] reqwest::Error),

    /// A redirect led to a URL that is no IRI, such as one with a `|` in its path, which a URL admits
    /// and an IRI does not, so the document has no base to resolve its references against.
    #[error("The request was redirected to {url}, which is no IRI")]
    FinalUrl {
        /// The URL the redirect led to, boxed because a URL would enlarge every `Result` of a load.
        url: Box<reqwest::Url>,
    },
}
