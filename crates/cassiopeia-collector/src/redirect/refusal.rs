use crate::redirect::step::MAX_REDIRECTS;

/// Why a redirect is not followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RedirectRefusal {
    /// The redirect leads to another scheme, host or port, and the request carries headers, which
    /// are meant for the server they were configured for alone.
    #[error("the request carries headers, which go to no other scheme, host or port than the one they were configured for")]
    LeavesOrigin,
    /// The redirect leads from `https` to plain `http`, where anything on the path could read the
    /// request and answer in the server's place.
    #[error("it leads from https to plain http")]
    Downgrade,
    /// The redirect leads to an address that is not public, such as a loopback, private or
    /// link-local one, or to a host name that resolves to no other.
    #[error("it leads to no public address")]
    NotPublic,
    /// The redirect leads to a URL whose scheme is neither `http` nor `https`.
    #[error("it leads to a URL that is neither http nor https")]
    UnsupportedScheme,
    /// The redirect is one more than a request follows.
    #[error("a request follows at most {} redirects", MAX_REDIRECTS)]
    TooMany,
}
