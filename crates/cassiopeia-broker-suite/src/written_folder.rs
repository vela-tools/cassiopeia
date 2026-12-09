//! What a command wrote into a folder of the trial other than its output, such as the mappings a
//! scaffold writes, or into one file of it, such as a generated manifest or a validation report, as
//! one value a scenario compares with a snapshot.

use crate::{
    harness_error::{HarnessError, IoAction},
    manifest_spec::TrialPath,
    snapshot_check::SnapshotName,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    fs::{read_dir, read_to_string},
    path::Path,
};

/// The files of a folder of the trial, or one file of it, compared with a snapshot of the scenario.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct FolderSnapshot {
    /// The folder or the file, inside the trial's.
    pub(crate) path: TrialPath,
    /// The snapshot every file of it equals.
    pub(crate) snapshot: SnapshotName,
}

/// Every file of `folder`, by name in the order of the names, each read as one JSON5 document; or the
/// file `folder` names, by its name. A path that does not exist holds nothing.
pub(crate) fn folder_documents(folder: &Path) -> Result<Map<String, Value>, HarnessError> {
    if !folder.exists() {
        return Ok(Map::new());
    }
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| HarnessError::Io {
            action: IoAction::Read,
            path,
            source,
        }
    };
    let mut paths = Vec::new();
    if folder.is_file() {
        paths.push(folder.to_path_buf());
    } else {
        for entry in read_dir(folder).map_err(io(folder))? {
            let path = entry.map_err(io(folder))?.path();
            if path.is_file() {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let text = read_to_string(path).map_err(io(path))?;
            serde_json5::from_str(&text)
                .map(|document| (name, document))
                .map_err(|source| HarnessError::WrittenDocument {
                    // The failure owns the path, which the list of paths keeps too.
                    path: path.clone(),
                    source,
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::written_folder::folder_documents;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{
        env::temp_dir,
        fs::{create_dir_all, remove_dir_all, write},
    };

    #[test]
    fn each_file_of_a_folder_or_the_one_file_named_is_read_as_json5_by_its_name() {
        let folder = temp_dir().join("cassiopeia-broker-suite-written-folder");
        let _ = remove_dir_all(&folder);
        create_dir_all(&folder).unwrap();
        write(folder.join("mappings.json5"), r#"[{ collection: "Device", mapping: "Device.json5" }]"#).unwrap();
        write(folder.join("Device.json5"), r#"{ version: "v5", entities: {} }"#).unwrap();

        let documents = folder_documents(&folder).unwrap();

        assert_eq!(
            Value::Object(documents),
            json!({
                "Device.json5": { "version": "v5", "entities": {} },
                "mappings.json5": [{ "collection": "Device", "mapping": "Device.json5" }],
            })
        );
        assert_eq!(
            Value::Object(folder_documents(&folder.join("Device.json5")).unwrap()),
            json!({ "Device.json5": { "version": "v5", "entities": {} } })
        );
        remove_dir_all(&folder).unwrap();
    }
}
