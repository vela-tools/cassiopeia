use crate::tenancy::service_path::ServicePath;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;

/// The most service paths one request names.
const MAX_PATHS: usize = 10;

/// The service paths a read names: one to ten [`ServicePath`]s, none repeated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<ServicePath>")]
pub struct ServicePaths(Vec<ServicePath>);

/// Why a list of service paths cannot be named by one read.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServicePathsError {
    /// The list holds no path, or more than ten.
    #[error("a read names one to ten service paths, not {count}")]
    Count {
        /// How many paths the list holds.
        count: usize,
    },

    /// The list holds one path twice.
    #[error("the service path '{path}' is named twice")]
    Repeated {
        /// The path named twice.
        path: ServicePath,
    },
}

impl ServicePaths {
    /// The paths, in the order they were named.
    #[must_use]
    pub fn as_slice(&self) -> &[ServicePath] {
        &self.0
    }

    /// Whether the paths take in more than one path, so two entities that differ only in their path
    /// can be read together: more than one path is named, or one ends in `#`.
    #[must_use]
    pub fn span_several(&self) -> bool {
        self.0.len() > 1 || self.0.iter().any(ServicePath::ends_in_hash)
    }

    /// The paths as the value of the `Fiware-ServicePath` header: in the order they were named,
    /// joined by commas without spaces.
    #[must_use]
    pub fn header_value(&self) -> String {
        self.0.iter().map(ServicePath::as_str).collect::<Vec<_>>().join(",")
    }
}

impl TryFrom<Vec<ServicePath>> for ServicePaths {
    type Error = ServicePathsError;

    fn try_from(paths: Vec<ServicePath>) -> Result<ServicePaths, ServicePathsError> {
        if paths.is_empty() || paths.len() > MAX_PATHS {
            return Err(ServicePathsError::Count { count: paths.len() });
        }
        let mut named = HashSet::new();
        if let Some(repeated) = paths.iter().find(|path| !named.insert(*path)) {
            // The repeated path outlives the list it was found in, which is dropped with the refusal.
            return Err(ServicePathsError::Repeated { path: repeated.clone() });
        }
        Ok(ServicePaths(paths))
    }
}

#[cfg(test)]
mod tests {
    use crate::tenancy::{
        service_path::ServicePath,
        service_paths::{ServicePaths, ServicePathsError},
    };
    use pretty_assertions::assert_eq;

    fn paths(texts: &[&str]) -> Result<ServicePaths, ServicePathsError> {
        ServicePaths::try_from(texts.iter().map(|text| ServicePath::try_from((*text).to_owned()).unwrap()).collect::<Vec<_>>())
    }

    #[test]
    fn service_paths_hold_one_to_ten_without_repeats() {
        let eleven: Vec<String> = (0..11).map(|level| format!("/P{level}")).collect();
        let eleven: Vec<&str> = eleven.iter().map(String::as_str).collect();

        assert_eq!(paths(&[]), Err(ServicePathsError::Count { count: 0 }));
        assert_eq!(paths(&eleven), Err(ServicePathsError::Count { count: 11 }));
        assert!(matches!(paths(&["/A", "/A"]), Err(ServicePathsError::Repeated { path }) if path.as_str() == "/A"));
        assert_eq!(paths(&eleven[..10]).unwrap().as_slice().len(), 10);
    }

    #[test]
    fn one_plain_path_spans_one_path() {
        assert!(!paths(&["/Madrid/Stations"]).unwrap().span_several());
    }

    #[test]
    fn several_paths_or_a_hash_span_several() {
        assert!(paths(&["/A", "/B"]).unwrap().span_several());
        assert!(paths(&["/A/#"]).unwrap().span_several());
    }

    #[test]
    fn service_paths_are_sent_joined_by_commas() {
        assert_eq!(paths(&["/A", "/B/#"]).unwrap().header_value(), "/A,/B/#");
        assert_eq!(paths(&["/Madrid/#"]).unwrap().header_value(), "/Madrid/#");
    }

    #[test]
    fn service_paths_serialize_as_an_array_and_are_checked_when_read() {
        let named = paths(&["/A", "/B/#"]).unwrap();

        assert_eq!(serde_json::to_string(&named).unwrap(), r#"["/A","/B/#"]"#);
        assert_eq!(serde_json::from_str::<ServicePaths>(r#"["/A","/B/#"]"#).unwrap(), named);
        assert!(serde_json::from_str::<ServicePaths>("[]").is_err());
        assert!(serde_json::from_str::<ServicePaths>(r#"["A"]"#).is_err());
    }
}
