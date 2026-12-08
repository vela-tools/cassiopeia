//! What a run wrote into its output folder, as one value a scenario compares.

use crate::harness_error::{HarnessError, IoAction};
use serde_json::{Map, Value};
use std::{
    fs::{read_dir, read_to_string},
    path::Path,
};

/// Every file of `out`, by name in the order of the names, each the list of the entities it holds
/// sorted by id: a JSON array file is read whole, any other file as one entity per line. A folder that
/// does not exist holds nothing.
pub(crate) fn written_files(out: &Path) -> Result<Map<String, Value>, HarnessError> {
    if !out.exists() {
        return Ok(Map::new());
    }
    let io = |source| HarnessError::Io {
        action: IoAction::Read,
        path: out.to_path_buf(),
        source,
    };
    let mut paths = Vec::new();
    for entry in read_dir(out).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            entities(path).map(|entities| (name, Value::Array(entities)))
        })
        .collect()
}

/// The entities of one file, sorted by id.
fn entities(path: &Path) -> Result<Vec<Value>, HarnessError> {
    let text = read_to_string(path).map_err(|source| HarnessError::Io {
        action: IoAction::Read,
        path: path.to_path_buf(),
        source,
    })?;
    let unreadable = |source| HarnessError::OutputJson {
        path: path.to_path_buf(),
        source,
    };
    let mut entities = match serde_json::from_str::<Value>(&text) {
        Ok(Value::Array(entities)) => entities,
        Ok(other) => vec![other],
        Err(_) => text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).map_err(unreadable))
            .collect::<Result<_, _>>()?,
    };
    entities.sort_by(|left, right| id_of(left).cmp(id_of(right)));
    Ok(entities)
}

/// An entity's id, or nothing to sort by when it has none.
fn id_of(entity: &Value) -> &str {
    entity.get("id").and_then(Value::as_str).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use crate::written_files::written_files;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{
        env::temp_dir,
        fs::{create_dir_all, remove_dir_all, write},
    };

    #[test]
    fn each_file_is_read_whole_or_by_line_and_its_entities_sorted_by_id() {
        let out = temp_dir().join("cassiopeia-broker-suite-written-files");
        let _ = remove_dir_all(&out);
        create_dir_all(&out).unwrap();
        write(out.join("Device.json"), r#"[{"id": "urn:b"}, {"id": "urn:a"}]"#).unwrap();
        write(out.join("Alert.jsonl"), "{\"id\": \"urn:z\"}\n{\"id\": \"urn:y\"}\n").unwrap();

        let files = written_files(&out).unwrap();

        assert_eq!(
            Value::Object(files),
            json!({ "Alert.jsonl": [{"id": "urn:y"}, {"id": "urn:z"}], "Device.json": [{"id": "urn:a"}, {"id": "urn:b"}] })
        );
        remove_dir_all(&out).unwrap();
    }

    #[test]
    fn a_folder_never_written_holds_nothing() {
        assert!(written_files(&temp_dir().join("cassiopeia-broker-suite-never-written")).unwrap().is_empty());
    }
}
