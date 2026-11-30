use crate::{
    error::{MappingError, Result},
    refusal::json_shape::JsonShape,
};
use serde_json::Value as JsonValue;
use std::path::Path;
use strum::{Display, EnumString};

/// The mapping document format a document declares by its `version`, which decides the reader it
/// is read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumString)]
pub enum MappingVersion {
    /// `version: "v4"`.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    #[strum(serialize = "v4")]
    V4,
    /// `version: "v5"`.
    #[strum(serialize = "v5")]
    V5,
}

impl MappingVersion {
    /// The version the document `content`, read from `origin`, declares.
    ///
    /// The document is read whole, so a document that is no object, such as an array, is refused as
    /// what it is rather than read for a `version` it cannot declare.
    ///
    /// # Errors
    /// Returns [`MappingError::Parse`] when the content is no JSON5,
    /// [`MappingError::DocumentNotAnObject`] when it is no object, and
    /// [`MappingError::UnsupportedVersion`] when it declares another version, or none.
    pub fn of(content: &str, origin: &Path) -> Result<MappingVersion> {
        let document = serde_json5::from_str::<JsonValue>(content).map_err(|source| MappingError::Parse {
            path: origin.to_path_buf(),
            source,
        })?;
        match document {
            JsonValue::Object(members) => MappingVersion::declared(members.get("version"), origin),
            other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_)) => {
                Err(MappingError::DocumentNotAnObject {
                    path: origin.to_path_buf(),
                    found: JsonShape::from(&other),
                })
            }
        }
    }

    /// The version `version`, the `version` member of the document at `origin`, names.
    ///
    /// # Errors
    /// Returns [`MappingError::UnsupportedVersion`] when it names another version, or the document
    /// declares none.
    pub fn declared(version: Option<&JsonValue>, origin: &Path) -> Result<MappingVersion> {
        match version {
            Some(JsonValue::String(text)) => text.parse().map_err(|_| MappingVersion::unsupported(version, origin)),
            Some(JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) | None => {
                Err(MappingVersion::unsupported(version, origin))
            }
        }
    }

    /// The refusal of the document at `origin` declaring `version`, or none, as a version Cassiopeia
    /// does not read.
    #[must_use]
    pub fn unsupported(version: Option<&JsonValue>, origin: &Path) -> MappingError {
        MappingError::UnsupportedVersion {
            path: origin.to_path_buf(),
            version: version.map(|version| version.to_string().into_boxed_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{error::MappingError, mapping_version::MappingVersion};
    use pretty_assertions::assert_eq;
    use std::path::Path;

    fn version_of(content: &str) -> Result<MappingVersion, MappingError> {
        MappingVersion::of(content, Path::new("m.json5"))
    }

    #[test]
    fn v4_and_v5_select_their_readers() {
        assert_eq!(version_of(r#"{ version: "v4", dataModel: "Sensor" }"#).unwrap(), MappingVersion::V4);
        assert_eq!(
            version_of(r#"{ version: "v5", entities: { s: { a: [1, { b: 2 }] } } }"#).unwrap(),
            MappingVersion::V5
        );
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
    fn a_document_that_is_no_object_is_refused_naming_what_it_is_rather_than_a_version() {
        assert_eq!(
            version_of("[ 1 ]").unwrap_err().to_string(),
            "The mapping document at 'm.json5' is an array, but a mapping document is an object that declares its `version`"
        );
        assert!(matches!(version_of("7"), Err(MappingError::DocumentNotAnObject { .. })));
    }

    #[test]
    fn content_that_is_no_json5_is_refused_as_unparsable() {
        assert!(matches!(version_of("{ version: "), Err(MappingError::Parse { .. })));
    }
}
