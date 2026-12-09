//! Manifests a trial writes into its folder: one of the shared manifests, with the members a scenario
//! sets, and optionally the list of mappings a scaffold wrote.

use crate::{
    format_error::Document,
    harness_error::{HarnessError, IoAction},
    placeholders::Placeholders,
    suite_folders::SuiteFolders,
};
use derive_more::{AsRef, Display};
use serde::Deserialize;
use serde_json::{Value, to_string_pretty};
use std::{
    collections::BTreeMap,
    fs::{create_dir_all, read_to_string, write},
    path::{Component, Path, PathBuf},
};
use thiserror::Error;

/// A relative path inside a trial's folder, without `..`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[display("{}", _0.display())]
#[as_ref(Path)]
pub(crate) struct TrialPath(PathBuf);

impl TryFrom<String> for TrialPath {
    type Error = TrialPathError;

    fn try_from(text: String) -> Result<TrialPath, TrialPathError> {
        let path = PathBuf::from(&text);
        let inside = !text.is_empty() && path.components().all(|component| matches!(component, Component::Normal(_)));
        if inside { Ok(TrialPath(path)) } else { Err(TrialPathError { text }) }
    }
}

/// A text that is no path inside a trial's folder.
#[derive(Debug, Error)]
#[error("`{text}` is no relative path inside the trial's folder")]
pub(crate) struct TrialPathError {
    /// The text read.
    text: String,
}

/// The name of a shared manifest, the stem of its file in `scenarios/manifests/`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct ManifestBase(String);

impl ManifestBase {
    /// The shared manifest's file.
    pub(crate) fn file(&self, folders: &SuiteFolders) -> PathBuf {
        folders.manifests().join(format!("{}.json5", self.0))
    }
}

impl TryFrom<String> for ManifestBase {
    type Error = ManifestTextError;

    fn try_from(text: String) -> Result<ManifestBase, ManifestTextError> {
        let legal = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if legal {
            Ok(ManifestBase(text))
        } else {
            Err(ManifestTextError {
                what: "shared manifest's name, which holds lowercase letters, digits and `-`",
                text,
            })
        }
    }
}

/// A text that is no name of a shared manifest, or no pointer to a member of one.
#[derive(Debug, Error)]
#[error("`{text}` is no {what}")]
pub(crate) struct ManifestTextError {
    /// What the text should be.
    what: &'static str,
    /// The text read.
    text: String,
}

/// A JSON pointer to a member of a manifest, such as `/inputs/0/ngsiV2/pageSize`, or to the end of an
/// array, such as `/inputs/-`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct ManifestPointer(String);

impl TryFrom<String> for ManifestPointer {
    type Error = ManifestTextError;

    fn try_from(text: String) -> Result<ManifestPointer, ManifestTextError> {
        if text.starts_with('/') && text.len() > 1 {
            Ok(ManifestPointer(text))
        } else {
            Err(ManifestTextError {
                what: "JSON pointer to a member, which starts with `/`",
                text,
            })
        }
    }
}

/// A manifest written into a trial's folder.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ManifestSpec {
    /// The shared manifest it starts from.
    pub(crate) base: ManifestBase,
    /// Members set, each by its pointer, a member that is missing added to its object.
    #[serde(default)]
    pub(crate) set: BTreeMap<ManifestPointer, Value>,
    /// A folder of the trial a scaffold wrote into, whose `mappings.json5` becomes the first input's
    /// `mappings`, each mapping by its path.
    #[serde(default)]
    pub(crate) mappings_from: Option<TrialPath>,
}

impl ManifestSpec {
    /// Writes the manifest as `name` into `trial_folder`, its placeholders expanded.
    pub(crate) fn write(&self, name: &TrialPath, trial_folder: &Path, placeholders: &Placeholders, folders: &SuiteFolders) -> Result<(), HarnessError> {
        let base = self.base.file(folders);
        let mut manifest = read_json5(&base, placeholders, Document::Manifest)?;
        let target = trial_folder.join(&name.0);
        for (pointer, value) in &self.set {
            set_member(&mut manifest, pointer.as_ref(), placeholders.expand_value(value)).ok_or_else(|| HarnessError::Pointer {
                // The failure outlives the manifest it names.
                path: target.clone(),
                pointer: pointer.to_string(),
            })?;
        }
        if let Some(folder) = &self.mappings_from {
            let scaffold = trial_folder.join(&folder.0);
            let list = read_json5(&scaffold.join("mappings.json5"), placeholders, Document::MappingsList)?;
            let mappings = rooted_mappings(list, &scaffold);
            set_member(&mut manifest, "/inputs/0/mappings", mappings).ok_or_else(|| HarnessError::Pointer {
                // The failure outlives the manifest it names.
                path: target.clone(),
                pointer: "/inputs/0/mappings".to_owned(),
            })?;
        }
        if let Some(parent) = target.parent() {
            create_dir_all(parent).map_err(|source| HarnessError::Io {
                action: IoAction::Create,
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let text = to_string_pretty(&manifest).map_err(|source| HarnessError::JsonWrite {
            // The failure outlives the manifest it names.
            path: target.clone(),
            source,
        })?;
        write(&target, text).map_err(|source| HarnessError::Io {
            action: IoAction::Write,
            path: target,
            source,
        })
    }
}

/// The JSON5 document `path` holds, once its placeholders are expanded.
fn read_json5(path: &Path, placeholders: &Placeholders, document: Document) -> Result<Value, HarnessError> {
    let text = read_to_string(path).map_err(|source| HarnessError::Io {
        action: IoAction::Read,
        path: path.to_path_buf(),
        source,
    })?;
    serde_json5::from_str(&placeholders.expand(&text)).map_err(|source| HarnessError::Json5 {
        path: path.to_path_buf(),
        document,
        source,
    })
}

/// A scaffold's list of mappings, each `mapping` made the absolute path of its file in `scaffold`.
fn rooted_mappings(list: Value, scaffold: &Path) -> Value {
    match list {
        Value::Array(entries) => Value::Array(
            entries
                .into_iter()
                .map(|mut entry| {
                    if let Some(Value::String(mapping)) = entry.get_mut("mapping") {
                        *mapping = scaffold.join(&*mapping).display().to_string();
                    }
                    entry
                })
                .collect(),
        ),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => other,
    }
}

/// Sets the member `pointer` names to `value`, adding it to its object when it is missing, or to the
/// end of its array when its last segment is `-`, as RFC 6902 adds one; `None` when the member's
/// parent is no object or array, or an array has no such index.
fn set_member(document: &mut Value, pointer: &str, value: Value) -> Option<()> {
    let (parent, last) = pointer.rsplit_once('/')?;
    let key = last.replace("~1", "/").replace("~0", "~");
    match document.pointer_mut(parent)? {
        Value::Object(members) => {
            members.insert(key, value);
            Some(())
        }
        Value::Array(items) if key == "-" => {
            items.push(value);
            Some(())
        }
        Value::Array(items) => {
            *items.get_mut(key.parse::<usize>().ok()?)? = value;
            Some(())
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::manifest_spec::{TrialPath, rooted_mappings, set_member};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn a_member_is_set_or_added_and_a_missing_parent_refused() {
        let mut manifest = json!({ "inputs": [{ "ngsiV2": { "tenant": "bsa02" } }] });

        assert_eq!(set_member(&mut manifest, "/inputs/0/ngsiV2/pageSize", json!(7)), Some(()));
        assert_eq!(set_member(&mut manifest, "/inputs/0/ngsiV2/tenant", json!("bsa02x")), Some(()));
        assert_eq!(set_member(&mut manifest, "/inputs/1/ngsiV2", json!({})), None);
        assert_eq!(manifest, json!({ "inputs": [{ "ngsiV2": { "tenant": "bsa02x", "pageSize": 7 } }] }));
    }

    #[test]
    fn a_member_named_by_a_dash_is_added_to_the_end_of_its_array() {
        let mut manifest = json!({ "inputs": [{ "source": "a" }] });

        assert_eq!(set_member(&mut manifest, "/inputs/-", json!({ "source": "b" })), Some(()));
        assert_eq!(manifest, json!({ "inputs": [{ "source": "a" }, { "source": "b" }] }));
    }

    #[test]
    fn a_scaffold_s_mappings_are_named_by_their_paths_in_its_folder() {
        let list = json!([{ "collection": "Building", "mapping": "Building.json5" }]);

        assert_eq!(
            rooted_mappings(list, Path::new("/trial/m")),
            json!([{ "collection": "Building", "mapping": "/trial/m/Building.json5" }])
        );
    }

    #[test]
    fn a_path_outside_the_trial_s_folder_is_refused() {
        assert!(TrialPath::try_from("../current.json5".to_owned()).is_err());
        assert!(TrialPath::try_from("/current.json5".to_owned()).is_err());
        assert!(TrialPath::try_from("m/run.json5".to_owned()).is_ok());
    }
}
