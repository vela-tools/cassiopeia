use derive_more::Display;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The most levels a service path holds, a final `#` counted among them.
const MAX_LEVELS: usize = 10;

/// The most characters one level of a service path holds.
const MAX_LEVEL_LENGTH: usize = 50;

/// The level that, as the last of a service path, takes in every path below the ones before it.
const BELOW: &str = "#";

/// A service path of an NGSI-v2 broker, one scope of the hierarchy inside a tenant: `/`, or one to
/// ten levels of 1 to 50 ASCII letters, digits and underscores, each after a `/`.
///
/// A path whose last level is `#`, such as `/Madrid/#`, takes in the path before it and every path
/// below that one. `#` is a level only as the whole last level, and is counted among the ten.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ServicePath(Box<str>);

/// Why a text is no service path: the text, and the rule it breaks.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("the service path '{path}' {fault}")]
pub struct ServicePathError {
    /// The text.
    path: Box<str>,
    /// The rule it breaks.
    fault: ServicePathFault,
}

/// The rule of service paths a text breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
pub enum ServicePathFault {
    /// The text does not start with `/`.
    #[strum(serialize = "does not start with `/`, though a service path is absolute")]
    NotAbsolute,
    /// A level is empty, as in `/Madrid/` or `/Madrid//Gardens`.
    #[strum(serialize = "has an empty level")]
    EmptyLevel,
    /// A level holds a character other than an ASCII letter, a digit or `_`.
    #[strum(serialize = "has a level with a character other than an ASCII letter, a digit or `_`")]
    Character,
    /// `#` appears other than as the whole last level.
    #[strum(serialize = "holds `#` other than as its whole last level")]
    MisplacedHash,
    /// The text has more than ten levels.
    #[strum(serialize = "has more than ten levels")]
    TooManyLevels,
    /// A level has more than 50 characters.
    #[strum(serialize = "has a level of more than 50 characters")]
    LevelTooLong,
}

impl ServicePath {
    /// The path's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the path's last level is `#`, so it takes in every path below the ones before it.
    #[must_use]
    pub fn ends_in_hash(&self) -> bool {
        self.0.ends_with(BELOW)
    }
}

impl ServicePathError {
    /// The rule the text breaks.
    #[must_use]
    pub const fn fault(&self) -> ServicePathFault {
        self.fault
    }
}

impl TryFrom<String> for ServicePath {
    type Error = ServicePathError;

    fn try_from(path: String) -> Result<ServicePath, ServicePathError> {
        match fault_of(&path) {
            Some(fault) => Err(ServicePathError {
                path: path.into_boxed_str(),
                fault,
            }),
            None => Ok(ServicePath(path.into_boxed_str())),
        }
    }
}

/// The first rule of service paths `path` breaks, or `None` for a service path.
fn fault_of(path: &str) -> Option<ServicePathFault> {
    let Some(levels) = path.strip_prefix('/') else {
        return Some(ServicePathFault::NotAbsolute);
    };
    if levels.is_empty() {
        return None;
    }
    let count = levels.split('/').count();
    if count > MAX_LEVELS {
        return Some(ServicePathFault::TooManyLevels);
    }
    levels.split('/').enumerate().find_map(|(index, level)| level_fault(level, index + 1 == count))
}

/// The rule of service paths a level breaks, or `None` for a level that may stand where it is.
fn level_fault(level: &str, last: bool) -> Option<ServicePathFault> {
    if level.is_empty() {
        Some(ServicePathFault::EmptyLevel)
    } else if level == BELOW {
        (!last).then_some(ServicePathFault::MisplacedHash)
    } else if level.contains('#') {
        Some(ServicePathFault::MisplacedHash)
    } else if level.chars().count() > MAX_LEVEL_LENGTH {
        Some(ServicePathFault::LevelTooLong)
    } else if level.chars().all(|character| character.is_ascii_alphanumeric() || character == '_') {
        None
    } else {
        Some(ServicePathFault::Character)
    }
}

#[cfg(test)]
mod tests {
    use crate::tenancy::service_path::{ServicePath, ServicePathError, ServicePathFault};
    use pretty_assertions::assert_eq;

    fn path(text: &str) -> Result<ServicePath, ServicePathError> {
        ServicePath::try_from(text.to_owned())
    }

    fn levels(count: usize) -> String {
        "/Level".repeat(count)
    }

    #[test]
    fn a_service_path_is_absolute_levels() {
        for text in ["/", "/Madrid", "/Madrid/Gardens_1", &levels(10)] {
            let path = path(text).unwrap();

            assert_eq!(path.as_str(), text);
            assert!(!path.ends_in_hash(), "{text}");
        }
    }

    #[test]
    fn a_final_hash_includes_the_paths_below() {
        for text in ["/#", "/Madrid/#"] {
            assert!(path(text).unwrap().ends_in_hash(), "{text}");
        }
    }

    #[test]
    fn other_service_paths_are_refused() {
        let cases = [
            ("Madrid".to_owned(), ServicePathFault::NotAbsolute),
            ("/Madrid/".to_owned(), ServicePathFault::EmptyLevel),
            ("/Madrid//Gardens".to_owned(), ServicePathFault::EmptyLevel),
            ("/Mad-rid".to_owned(), ServicePathFault::Character),
            ("/Madrid/Gardens#".to_owned(), ServicePathFault::MisplacedHash),
            ("/#/Madrid".to_owned(), ServicePathFault::MisplacedHash),
            (levels(11), ServicePathFault::TooManyLevels),
            (format!("{}/#", levels(10)), ServicePathFault::TooManyLevels),
            (format!("/{}", "a".repeat(51)), ServicePathFault::LevelTooLong),
        ];

        for (text, fault) in cases {
            let error = path(&text).unwrap_err();

            assert_eq!(error.fault(), fault, "{text}");
            assert!(error.to_string().contains(&format!("'{text}'")), "{error}");
        }
    }

    #[test]
    fn a_refusal_names_the_path_and_the_rule() {
        assert_eq!(path("/Madrid/").unwrap_err().to_string(), "the service path '/Madrid/' has an empty level");
    }

    #[test]
    fn a_service_path_serializes_as_its_text_and_is_checked_when_read() {
        assert_eq!(serde_json::to_string(&path("/Madrid/#").unwrap()).unwrap(), r#""/Madrid/#""#);
        assert_eq!(serde_json::from_str::<ServicePath>(r#""/Madrid""#).unwrap(), path("/Madrid").unwrap());
        assert!(serde_json::from_str::<ServicePath>(r#""Madrid""#).is_err());
    }
}
