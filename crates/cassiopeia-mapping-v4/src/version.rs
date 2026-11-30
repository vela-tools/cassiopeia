use serde::{Deserialize, Serialize};
use strum::Display;

/// The mapping document format version a v4 document declares in its `version` field.
///
/// Only `v4` is accepted here. A document declaring any other version fails to deserialize rather
/// than being read on a best-effort basis, so a mapping can never be silently interpreted under
/// semantics it did not declare. Later versions are read by their own crates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Version {
    /// Version 4: entity identity is declared as `entityName`, with an optional mapping-level `scope`.
    V4,
}

#[cfg(test)]
mod tests {
    use crate::version::Version;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_v4_version_deserializes_from_its_lowercase_token() {
        assert_eq!(serde_json::from_str::<Version>(r#""v4""#).unwrap(), Version::V4);
    }

    #[test]
    fn the_v4_version_serializes_to_its_lowercase_token() {
        assert_eq!(serde_json::to_string(&Version::V4).unwrap(), r#""v4""#);
    }

    #[test]
    fn displays_as_its_wire_token() {
        assert_eq!(Version::V4.to_string(), "v4");
    }

    #[test]
    fn a_version_other_than_v4_is_rejected() {
        assert!(serde_json::from_str::<Version>(r#""v3""#).is_err());
    }
}
