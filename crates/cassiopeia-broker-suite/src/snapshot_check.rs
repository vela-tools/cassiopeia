//! A scenario's snapshots: where they are kept, the comparisons with them, and reading one back.

use crate::harness_error::HarnessError;
use derive_more::{AsRef, Display};
use insta::{Settings, Snapshot, assert_json_snapshot, assert_snapshot};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// The name of a snapshot of a scenario, such as `files`: a lowercase letter, then lowercase
/// letters, digits and `-`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
#[as_ref(str)]
pub(crate) struct SnapshotName(String);

impl TryFrom<String> for SnapshotName {
    type Error = SnapshotNameError;

    fn try_from(text: String) -> Result<SnapshotName, SnapshotNameError> {
        let legal = text.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase())
            && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if legal { Ok(SnapshotName(text)) } else { Err(SnapshotNameError { text }) }
    }
}

/// A text that is no snapshot name.
#[derive(Debug, Error)]
#[error("`{text}` is no snapshot name, which starts with a lowercase letter and holds lowercase letters, digits and `-`")]
pub(crate) struct SnapshotNameError {
    /// The text read.
    text: String,
}

/// Where a scenario keeps its snapshots for one stack: its `snapshots` folder, and the suffix the
/// values of the traits it keeps its snapshots apart by give on that stack.
#[derive(Debug, Clone)]
pub(crate) struct SnapshotPlace {
    folder: PathBuf,
    suffix: Option<String>,
}

impl SnapshotPlace {
    /// The place of the scenario in `scenario_folder`, with `suffix`.
    pub(crate) fn new(scenario_folder: &Path, suffix: Option<String>) -> SnapshotPlace {
        SnapshotPlace {
            folder: scenario_folder.join("snapshots"),
            suffix,
        }
    }

    /// The file of the snapshot `name`: `<name>.snap`, or `<name>@<suffix>.snap`.
    pub(crate) fn file(&self, name: &SnapshotName) -> PathBuf {
        let stem = match &self.suffix {
            Some(suffix) => format!("{name}@{suffix}"),
            None => name.to_string(),
        };
        self.folder.join(format!("{stem}.snap"))
    }

    /// Compares `value` with the snapshot `name`, as `insta` does: a difference fails the trial and
    /// leaves a `.snap.new` beside the snapshot for review.
    pub(crate) fn assert_json(&self, name: &SnapshotName, value: &Value) {
        self.settings().bind(|| assert_json_snapshot!(name.to_string(), value));
    }

    /// Compares `text` with the snapshot `name`, as [`SnapshotPlace::assert_json`] compares a value.
    pub(crate) fn assert_text(&self, name: &SnapshotName, text: &str) {
        self.settings().bind(|| assert_snapshot!(name.to_string(), text));
    }

    /// The value the JSON snapshot `name` holds, or `None` when there is no such snapshot yet.
    pub(crate) fn stored_json(&self, name: &SnapshotName) -> Result<Option<Value>, HarnessError> {
        let path = self.file(name);
        if !path.exists() {
            return Ok(None);
        }
        let snapshot = Snapshot::from_file(&path).map_err(|reason| HarnessError::Snapshot {
            // The failure owns the path, which the parse below still names.
            path: path.clone(),
            reason: reason.to_string(),
        })?;
        let text = snapshot.as_text().map(ToString::to_string).unwrap_or_default();
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|source| HarnessError::SnapshotJson { path, source })
    }

    /// The settings every comparison of the place runs under.
    fn settings(&self) -> Settings {
        let mut settings = Settings::clone_current();
        settings.set_snapshot_path(&self.folder);
        settings.set_prepend_module_to_snapshot(false);
        settings.set_omit_expression(true);
        if let Some(suffix) = &self.suffix {
            settings.set_snapshot_suffix(suffix);
        }
        settings
    }
}

#[cfg(test)]
mod tests {
    use crate::snapshot_check::{SnapshotName, SnapshotPlace};
    use pretty_assertions::assert_eq;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_snapshot_kept_apart_by_traits_carries_their_suffix() {
        let name = SnapshotName::try_from("files".to_owned()).unwrap();
        let folder = Path::new("/scenarios/B/B01-madrid-air");

        assert_eq!(
            SnapshotPlace::new(folder, None).file(&name),
            PathBuf::from("/scenarios/B/B01-madrid-air/snapshots/files.snap")
        );
        assert_eq!(
            SnapshotPlace::new(folder, Some("servicePath-false".to_owned())).file(&name),
            PathBuf::from("/scenarios/B/B01-madrid-air/snapshots/files@servicePath-false.snap")
        );
    }

    #[test]
    fn a_snapshot_name_is_lowercase() {
        assert!(SnapshotName::try_from("Files".to_owned()).is_err());
        assert!(SnapshotName::try_from("files-2".to_owned()).is_ok());
    }
}
