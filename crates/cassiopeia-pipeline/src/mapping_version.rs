use cassiopeia_mapping::error::{MappingError, Result};
use serde_json::Value as JsonValue;
use std::path::Path;

/// The mapping document format a document declares by its `version`, which decides the reader it
/// is read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MappingVersion {
    /// `version: "v4"`.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4,
    /// `version: "v5"`.
    V5,
}

impl MappingVersion {
    /// The version the document `content`, read from `origin`, declares.
    ///
    /// # Errors
    /// Returns [`MappingError::Parse`] when the content is no JSON5, and
    /// [`MappingError::UnsupportedVersion`] when it declares another version, or none.
    pub(crate) fn of(content: &str, origin: &Path) -> Result<MappingVersion> {
        let document = serde_json5::from_str::<JsonValue>(content).map_err(|source| MappingError::Parse {
            path: origin.to_path_buf(),
            source,
        })?;
        match document.get("version") {
            Some(JsonValue::String(version)) if version == "v4" => Ok(MappingVersion::V4),
            Some(JsonValue::String(version)) if version == "v5" => Ok(MappingVersion::V5),
            other => Err(MappingError::UnsupportedVersion {
                path: origin.to_path_buf(),
                version: other.map(|version| version.to_string().into_boxed_str()),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::mapping_version::MappingVersion;
    use cassiopeia_mapping::error::MappingError;
    use pretty_assertions::assert_eq;
    use std::path::Path;

    fn version_of(content: &str) -> Result<MappingVersion, MappingError> {
        MappingVersion::of(content, Path::new("m.json5"))
    }

    #[test]
    fn v4_and_v5_select_their_readers() {
        assert_eq!(version_of(r#"{ version: "v4" }"#).unwrap(), MappingVersion::V4);
        assert_eq!(version_of(r#"{ version: "v5", entities: {} }"#).unwrap(), MappingVersion::V5);
    }

    #[test]
    fn another_version_or_none_is_refused_listing_v4_and_v5() {
        assert_eq!(
            version_of(r#"{ version: "v6" }"#).unwrap_err().to_string(),
            r#"The mapping document at 'm.json5' declares `version: "v6"`, but Cassiopeia reads `version: "v4"` and `version: "v5"`"#
        );
        assert_eq!(
            version_of("{ entities: {} }").unwrap_err().to_string(),
            r#"The mapping document at 'm.json5' declares no `version`, but Cassiopeia reads `version: "v4"` and `version: "v5"`"#
        );
        assert!(matches!(version_of("{ version: 4 }"), Err(MappingError::UnsupportedVersion { .. })));
    }

    #[test]
    fn content_that_is_no_json5_is_refused_as_unparsable() {
        assert!(matches!(version_of("{ version: "), Err(MappingError::Parse { .. })));
    }
}
