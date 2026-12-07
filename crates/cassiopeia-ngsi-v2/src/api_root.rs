use derive_more::{Display, Into};
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use thiserror::Error;
use url::{ParseError, Url};

/// The last path segment of every API root: the version of the API a broker serves under it.
const API_VERSION_SEGMENT: &str = "v2";

/// The API root of an NGSI-v2 context broker: the URL its resources are addressed under, such as
/// `https://orion.example.org/v2`, whose last path segment is `v2`.
///
/// An API root is an `http` or `https` URL without user info, query or fragment, so it can be written
/// into a snapshot, a report or a log without carrying a credential. It is stored without a trailing
/// slash, so `https://orion.example.org/v2/` and `https://orion.example.org/v2` are one root.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Into, Serialize, Deserialize)]
#[display("{url}")]
#[serde(try_from = "Url", into = "Url")]
pub struct ApiRoot {
    /// The root URL, without a trailing slash.
    url: Url,
}

/// Why a URL is no NGSI-v2 API root.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ApiRootError {
    /// The text is no absolute URL.
    #[error("an NGSI-v2 API root is an absolute `http` or `https` URL: {0}")]
    NotAUrl(ParseError),

    /// The URL's scheme is neither `http` nor `https`.
    #[error("an NGSI-v2 API root is an `http` or `https` URL, not a `{scheme}` one")]
    Scheme {
        /// The scheme the URL names.
        scheme: Box<str>,
    },

    /// The URL carries a user name or a password.
    #[error("an NGSI-v2 API root carries no user name or password")]
    Credentials,

    /// The URL carries a query.
    #[error("an NGSI-v2 API root carries no query")]
    Query,

    /// The URL carries a fragment.
    #[error("an NGSI-v2 API root carries no fragment")]
    Fragment,

    /// The URL's last path segment is not `v2`.
    #[error("an NGSI-v2 API root ends in `/v2`, such as `https://orion.example.org/v2`")]
    NotV2,
}

impl ApiRoot {
    /// The root URL, without a trailing slash.
    #[must_use]
    pub const fn url(&self) -> &Url {
        &self.url
    }

    /// The root's host, without its port.
    #[must_use]
    pub fn host(&self) -> Option<&str> {
        self.url.host_str()
    }
}

impl TryFrom<Url> for ApiRoot {
    type Error = ApiRootError;

    fn try_from(mut url: Url) -> Result<ApiRoot, ApiRootError> {
        match url.scheme() {
            "http" | "https" => {}
            other => return Err(ApiRootError::Scheme { scheme: other.into() }),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ApiRootError::Credentials);
        }
        if url.query().is_some() {
            return Err(ApiRootError::Query);
        }
        if url.fragment().is_some() {
            return Err(ApiRootError::Fragment);
        }
        // The trimmed path outlives the URL's borrow, since the URL is rewritten with it below.
        let path = url.path().trim_end_matches('/').to_owned();
        let segment = path.rsplit_once('/').map_or(path.as_str(), |(_, last)| last);
        if segment != API_VERSION_SEGMENT {
            return Err(ApiRootError::NotV2);
        }
        url.set_path(&path);
        Ok(ApiRoot { url })
    }
}

// A root is parsed as a URL and then checked as one, which no derive expresses.
impl FromStr for ApiRoot {
    type Err = ApiRootError;

    /// Reads an API root written as text, such as on the command line.
    fn from_str(text: &str) -> Result<ApiRoot, ApiRootError> {
        ApiRoot::try_from(Url::parse(text).map_err(ApiRootError::NotAUrl)?)
    }
}

#[cfg(test)]
mod tests {
    use crate::api_root::{ApiRoot, ApiRootError};
    use pretty_assertions::assert_eq;
    use url::{ParseError, Url};

    fn root(text: &str) -> Result<ApiRoot, ApiRootError> {
        ApiRoot::try_from(Url::parse(text).unwrap())
    }

    #[test]
    fn an_api_root_ends_in_v2() {
        for text in ["https://orion.example.org/v2", "https://city.example.org/orion/v2"] {
            assert_eq!(root(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn a_trailing_slash_is_removed() {
        assert_eq!(root("https://orion.example.org/v2/").unwrap().to_string(), "https://orion.example.org/v2");
    }

    #[test]
    fn a_url_that_does_not_end_in_v2_is_refused() {
        for text in [
            "https://orion.example.org",
            "https://orion.example.org/v2/entities",
            "https://orion.example.org/v1",
        ] {
            assert_eq!(root(text), Err(ApiRootError::NotV2), "{text}");
        }
    }

    #[test]
    fn a_query_user_info_fragment_or_other_scheme_is_refused() {
        assert_eq!(root("https://h.example/v2?a=1"), Err(ApiRootError::Query));
        assert_eq!(root("https://u:p@h.example/v2"), Err(ApiRootError::Credentials));
        assert_eq!(root("https://h.example/v2#x"), Err(ApiRootError::Fragment));
        assert_eq!(root("ftp://h.example/v2"), Err(ApiRootError::Scheme { scheme: "ftp".into() }));
    }

    #[test]
    fn the_host_is_named_without_its_port() {
        let root = root("https://h.example:1026/v2").unwrap();

        assert_eq!(root.host(), Some("h.example"));
        assert_eq!(root.to_string(), "https://h.example:1026/v2");
    }

    #[test]
    fn an_api_root_serializes_as_its_url_and_is_checked_when_read() {
        let root = root("https://h.example/v2/").unwrap();

        assert_eq!(serde_json::to_string(&root).unwrap(), r#""https://h.example/v2""#);
        assert_eq!(serde_json::from_str::<ApiRoot>(r#""https://h.example/v2""#).unwrap(), root);
        assert!(serde_json::from_str::<ApiRoot>(r#""https://h.example/v1""#).is_err());
    }

    #[test]
    fn an_api_root_written_as_text_is_parsed_and_checked() {
        assert_eq!("https://h.example/v2/".parse::<ApiRoot>().unwrap(), root("https://h.example/v2").unwrap());
        assert_eq!(
            "h.example/v2".parse::<ApiRoot>(),
            Err(ApiRootError::NotAUrl(ParseError::RelativeUrlWithoutBase))
        );
        assert_eq!("https://h.example/orion".parse::<ApiRoot>(), Err(ApiRootError::NotV2));
        assert_eq!(
            ApiRootError::NotAUrl(ParseError::RelativeUrlWithoutBase).to_string(),
            "an NGSI-v2 API root is an absolute `http` or `https` URL: relative URL without a base"
        );
    }
}
