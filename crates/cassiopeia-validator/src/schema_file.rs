use cassiopeia_common::error::io::{IoAction, IoError};
use serde_json::{Value, json};
use simd_json::{Error as SimdJsonError, serde::from_slice};
use std::{
    fs::{self, File},
    io::{Error as StdIoError, Read},
    path::{Path, PathBuf},
};
use thiserror::Error;

/// The most a schema file may hold, in mebibytes.
///
/// The largest published Smart Data Models schema (`dataModel.Hl7/Claim.json`) holds about 6 MiB.
/// The limit leaves room for it to grow while keeping a `$ref` from reading without end.
const MAX_SCHEMA_FILE_MIB: u64 = 32;

/// The most a schema file may hold, in bytes.
const MAX_SCHEMA_FILE_BYTES: u64 = MAX_SCHEMA_FILE_MIB * 1024 * 1024;

/// Failures raised while loading one schema file.
#[derive(Debug, Error)]
pub enum SchemaFileError {
    /// The schema file could not be inspected, opened, or read.
    #[error(transparent)]
    Io(#[from] IoError),

    /// The path names something other than a regular file, such as a folder or a device.
    #[error("Schema path is not a regular file: {}", path.display())]
    NotAFile {
        /// The path that was looked up.
        path: PathBuf,
    },

    /// The schema file holds more than a schema file may.
    #[error("Schema file is larger than {} MiB: {}", MAX_SCHEMA_FILE_MIB, path.display())]
    TooLarge {
        /// The oversized schema file.
        path: PathBuf,
    },

    /// The schema file could not be parsed as JSON.
    #[error("Failed to parse the schema file at '{}'", path.display())]
    Parse {
        /// The parse failure reported by the JSON reader.
        #[source]
        source: SimdJsonError,
        /// The schema file that could not be parsed.
        path: PathBuf,
    },

    /// The schema file contained JSON `null`, which no validator can compile.
    #[error("Schema file contains null: {}", path.display())]
    Null {
        /// The offending schema file.
        path: PathBuf,
    },
}

/// Reads, parses, and sanitizes the schema file at `path`.
///
/// Both the schema an entity is checked against and every local file a `$ref` in it resolves to are
/// loaded here, so each is read under the same size limit.
///
/// # Errors
/// Returns a [`SchemaFileError`] when the path is not a regular file, cannot be read, holds more than
/// the size limit, is not JSON, or is JSON `null`.
pub fn load_schema(path: &Path) -> Result<Value, SchemaFileError> {
    let mut content = read_bounded(path)?;

    let mut schema: Value = from_slice(&mut content).map_err(|source| SchemaFileError::Parse {
        source,
        path: path.to_path_buf(),
    })?;

    if schema.is_null() {
        return Err(SchemaFileError::Null { path: path.to_path_buf() });
    }

    sanitize_schema(&mut schema);
    Ok(schema)
}

/// Reads the regular file at `path`, refusing one that holds more than [`MAX_SCHEMA_FILE_BYTES`].
///
/// The file type is checked before opening, because opening a FIFO blocks until something writes to
/// it. The read itself stops one byte past the limit, so a file that grows after the check, or a
/// device swapped in after it, still cannot be read without end.
fn read_bounded(path: &Path) -> Result<Vec<u8>, SchemaFileError> {
    let io_error = |source: StdIoError, action: IoAction| IoError::FileOperation {
        source,
        path: path.to_path_buf(),
        action,
    };

    let metadata = fs::metadata(path).map_err(|source| io_error(source, IoAction::Open))?;
    if !metadata.is_file() {
        return Err(SchemaFileError::NotAFile { path: path.to_path_buf() });
    }

    let mut limited = File::open(path)
        .map_err(|source| io_error(source, IoAction::Open))?
        .take(MAX_SCHEMA_FILE_BYTES + 1);
    let mut content = Vec::new();
    limited.read_to_end(&mut content).map_err(|source| io_error(source, IoAction::Read))?;

    if limited.limit() == 0 {
        return Err(SchemaFileError::TooLarge { path: path.to_path_buf() });
    }

    Ok(content)
}

/// Iteratively repairs two invalid schema patterns found in real-world schemas.
///
/// `"items": null` becomes `"items": {}` (a null crashes validators), and a null `"required"` is
/// removed (`required` must be an array). An explicit stack avoids recursion so a deeply nested
/// schema cannot overflow the call stack.
fn sanitize_schema(root: &mut Value) {
    let mut stack = vec![root];

    while let Some(current) = stack.pop() {
        match current {
            Value::Object(map) => {
                if let Some(items) = map.get_mut("items")
                    && items.is_null()
                {
                    *items = json!({});
                }
                if let Some(required) = map.get("required")
                    && required.is_null()
                {
                    map.remove("required");
                }

                stack.extend(map.values_mut());
            }
            Value::Array(array) => stack.extend(array.iter_mut()),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::schema_file::{MAX_SCHEMA_FILE_BYTES, SchemaFileError, load_schema, sanitize_schema};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::fs::{self, File};
    use tempfile::TempDir;

    #[test]
    fn a_well_formed_schema_file_loads() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("Sensor.json");
        fs::write(&path, r#"{"type": "object"}"#).unwrap();

        assert!(load_schema(&path).unwrap().is_object());
    }

    #[test]
    fn a_null_schema_file_is_an_error() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("Sensor.json");
        fs::write(&path, "null").unwrap();

        assert!(matches!(load_schema(&path), Err(SchemaFileError::Null { .. })));
    }

    #[test]
    fn an_unparseable_schema_file_is_an_error() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("Sensor.json");
        fs::write(&path, "{ not json").unwrap();

        assert!(matches!(load_schema(&path), Err(SchemaFileError::Parse { .. })));
    }

    #[test]
    fn a_missing_schema_file_surfaces_the_io_failure() {
        let directory = TempDir::new().unwrap();

        assert!(matches!(load_schema(&directory.path().join("absent.json")), Err(SchemaFileError::Io(_))));
    }

    #[test]
    fn a_schema_file_exactly_at_the_size_limit_loads() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("Sensor.json");
        let padding = " ".repeat(usize::try_from(MAX_SCHEMA_FILE_BYTES).unwrap() - 2);
        fs::write(&path, format!("{{}}{padding}")).unwrap();

        assert_eq!(load_schema(&path).unwrap(), json!({}));
    }

    #[test]
    fn a_schema_file_one_byte_past_the_size_limit_is_refused() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("Sensor.json");
        fs::write(&path, "{}").unwrap();
        File::options().write(true).open(&path).unwrap().set_len(MAX_SCHEMA_FILE_BYTES + 1).unwrap();

        assert!(matches!(load_schema(&path), Err(SchemaFileError::TooLarge { .. })));
    }

    #[test]
    fn a_folder_is_not_a_schema_file() {
        let directory = TempDir::new().unwrap();

        assert!(matches!(load_schema(directory.path()), Err(SchemaFileError::NotAFile { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn an_endless_device_is_refused_without_being_read() {
        assert!(matches!(load_schema("/dev/zero".as_ref()), Err(SchemaFileError::NotAFile { .. })));
    }

    #[test]
    fn sanitize_repairs_null_items_and_removes_null_required() {
        let mut schema = json!({
            "type": "array",
            "items": null,
            "required": null,
            "nested": { "items": null }
        });

        sanitize_schema(&mut schema);

        assert_eq!(schema["items"], json!({}));
        assert!(schema.get("required").is_none());
        assert_eq!(schema["nested"]["items"], json!({}));
    }
}
