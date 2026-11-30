use crate::error::{CliError, IoAction, Result};
use serde_json::Value;
use std::{
    fs::{File, metadata, read_to_string},
    io::Write,
    path::{Path, PathBuf},
};

/// Converts a JSON5 mapping document to a plain-JSON one, refusing to overwrite an existing output,
/// and returns the path written.
///
/// # Errors
///
/// Returns [`CliError`] when the input is missing, the output already
/// exists, or the document cannot be parsed or written.
pub fn convert_mapping(mapping: &Path, output: &Path) -> Result<PathBuf> {
    if metadata(mapping).is_err() {
        return Err(CliError::MappingNotFound { path: mapping.to_path_buf() });
    }

    if metadata(output).is_ok() {
        return Err(CliError::FileAlreadyExists { path: output.to_path_buf() });
    }

    let content = read_to_string(mapping).map_err(|source| CliError::FileOperation {
        source,
        path: mapping.to_path_buf(),
        action: IoAction::Read,
    })?;

    let json = plain_json(&content, mapping, output)?;

    let mut file = File::create(output).map_err(|source| CliError::FileOperation {
        source,
        path: output.to_path_buf(),
        action: IoAction::Create,
    })?;

    file.write_all(json.as_bytes()).map_err(|source| CliError::FileOperation {
        source,
        path: output.to_path_buf(),
        action: IoAction::Write,
    })?;

    Ok(output.to_path_buf())
}

/// The JSON5 mapping document `content`, read from `source`, as the plain JSON written to `output`,
/// its keys in the order the document gives them.
///
/// # Errors
///
/// Returns [`CliError::DeserializeMappingJson5`] when `content` is no JSON5 document, and
/// [`CliError::SerializeMappingJson`] when it cannot be written as JSON.
pub(crate) fn plain_json(content: &str, source: &Path, output: &Path) -> Result<String> {
    let document: Value = serde_json5::from_str(content).map_err(|error| CliError::DeserializeMappingJson5 {
        source: error,
        path: source.to_path_buf(),
    })?;

    serde_json::to_string_pretty(&document).map_err(|error| CliError::SerializeMappingJson {
        source: error,
        path: output.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        convert::{convert_mapping, plain_json},
        error::CliError,
    };
    use pretty_assertions::assert_eq;
    use std::{
        fs::{read_to_string, write},
        path::Path,
    };
    use tempfile::TempDir;

    #[test]
    fn a_json5_document_becomes_plain_json_keeping_the_order_of_its_keys() {
        let json5 = "// The stations.\n{ version: \"v5\", entities: { zeta: { id: 'urn:ngsi-ld:T:1' }, alpha: { id: \"urn:ngsi-ld:T:2\", }, }, }";

        let json = plain_json(json5, Path::new("m.json5"), Path::new("m.json")).unwrap();

        assert_eq!(
            json,
            "{\n  \"version\": \"v5\",\n  \"entities\": {\n    \"zeta\": {\n      \"id\": \"urn:ngsi-ld:T:1\"\n    },\n    \"alpha\": {\n      \"id\": \"urn:ngsi-ld:T:2\"\n    }\n  }\n}"
        );
    }

    #[test]
    fn text_that_is_no_json5_is_refused_naming_the_file_it_was_read_from() {
        let refused = plain_json("{ version: ", Path::new("m.json5"), Path::new("m.json")).unwrap_err();

        assert!(
            matches!(&refused, CliError::DeserializeMappingJson5 { path, .. } if path == Path::new("m.json5")),
            "{refused:?}"
        );
    }

    #[test]
    fn a_mapping_is_converted_into_a_new_file_and_an_existing_one_is_refused() {
        let directory = TempDir::new().unwrap();
        let mapping = directory.path().join("m.json5");
        let output = directory.path().join("m.json");
        write(&mapping, "{ version: \"v5\", }").unwrap();

        assert_eq!(convert_mapping(&mapping, &output).unwrap(), output);
        assert_eq!(read_to_string(&output).unwrap(), "{\n  \"version\": \"v5\"\n}");

        let refused = convert_mapping(&mapping, &output).unwrap_err();
        assert!(matches!(&refused, CliError::FileAlreadyExists { path } if *path == output), "{refused:?}");
    }
}
