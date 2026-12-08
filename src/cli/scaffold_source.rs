use cassiopeia_common::{error::input::InputError, input::Input};
use cassiopeia_ngsi_v2::api_root::{ApiRoot, ApiRootError};
use std::{path::PathBuf, str::FromStr};
use thiserror::Error;

/// The scheme of an API root served over plain HTTP.
const HTTP: &str = "http";

/// The scheme of an API root served over TLS.
const HTTPS: &str = "https";

/// What `ngsi-v2 scaffold` reads: a broker, by its API root, or a snapshot file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaffoldSource {
    /// A broker, by its API root.
    Broker(ApiRoot),
    /// A snapshot, as an `ngsi-v2` input's run writes one.
    Snapshot(PathBuf),
}

/// Why a command-line argument is no source `ngsi-v2 scaffold` reads.
#[derive(Debug, Error)]
pub enum ScaffoldSourceError {
    /// The argument is a `file:` URL this platform cannot open.
    #[error(transparent)]
    Input(#[from] InputError),
    /// The argument is an `http` or `https` URL, and no API root.
    #[error(transparent)]
    ApiRoot(#[from] ApiRootError),
}

// The argument is read as a manifest's `source` is, then as an API root, which no derive expresses.
impl FromStr for ScaffoldSource {
    type Err = ScaffoldSourceError;

    /// Reads the source as a manifest's `source` is read, keeping as a broker's API root only an
    /// `http` or `https` URL, the only schemes an API root has. Anything else, a `file:` URL among
    /// them, is a snapshot's path, so a path a URL parser also reads, such as `C:\snapshots\a.jsonl`,
    /// whose drive letter it takes for a scheme, or `run:1.jsonl`, stays a path.
    fn from_str(text: &str) -> Result<ScaffoldSource, ScaffoldSourceError> {
        Ok(match Input::from_str(text)? {
            Input::Remote(url) if matches!(url.url().scheme(), HTTP | HTTPS) => ScaffoldSource::Broker(ApiRoot::try_from(url.into_url())?),
            Input::Remote(_) => ScaffoldSource::Snapshot(PathBuf::from(text)),
            Input::Local(path) => ScaffoldSource::Snapshot(path),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::scaffold_source::{ScaffoldSource, ScaffoldSourceError};
    use cassiopeia_ngsi_v2::api_root::ApiRootError;
    use pretty_assertions::assert_eq;
    use std::{path::PathBuf, str::FromStr};

    #[test]
    fn a_url_is_a_broker_s_api_root() {
        let ScaffoldSource::Broker(root) = ScaffoldSource::from_str("https://orion.example.org/v2/").unwrap() else {
            panic!("expected a broker");
        };

        assert_eq!(root.to_string(), "https://orion.example.org/v2");
    }

    #[test]
    fn a_path_or_a_file_url_is_a_snapshot() {
        assert_eq!(
            ScaffoldSource::from_str("madrid-air-current.jsonl").unwrap(),
            ScaffoldSource::Snapshot(PathBuf::from("madrid-air-current.jsonl"))
        );
        assert_eq!(
            ScaffoldSource::from_str("file:///data/madrid-air-current.jsonl").unwrap(),
            ScaffoldSource::Snapshot(PathBuf::from("/data/madrid-air-current.jsonl"))
        );
    }

    #[test]
    fn a_path_a_url_parser_takes_for_a_url_of_another_scheme_is_a_snapshot() {
        for text in [r"C:\snapshots\madrid-air-current.jsonl", "run:1.jsonl"] {
            assert_eq!(ScaffoldSource::from_str(text).unwrap(), ScaffoldSource::Snapshot(PathBuf::from(text)), "{text}");
        }
    }

    #[test]
    fn an_http_url_that_is_no_api_root_is_refused_as_one() {
        let error = ScaffoldSource::from_str("https://h.example/orion").unwrap_err();

        assert!(matches!(error, ScaffoldSourceError::ApiRoot(ApiRootError::NotV2)), "{error:?}");
    }
}
