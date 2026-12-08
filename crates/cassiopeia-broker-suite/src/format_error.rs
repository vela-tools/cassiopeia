//! Why a file of the suite cannot be read as what it should be.

use crate::{scenario_id::ScenarioIdError, stack::StackNameError};
use std::{io, path::PathBuf};
use thiserror::Error;

/// What a file of the suite should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
pub(crate) enum Document {
    /// A `scenario.json5`.
    #[strum(serialize = "scenario")]
    Scenario,
    /// A dataset of `scenarios/datasets/`.
    #[strum(serialize = "dataset")]
    Dataset,
    /// The descriptor beside a stack's compose file.
    #[strum(serialize = "stack descriptor")]
    StackDescriptor,
    /// A manifest of `scenarios/manifests/`.
    #[strum(serialize = "manifest")]
    Manifest,
    /// The `mappings.json5` a scaffold writes.
    #[strum(serialize = "list of mappings")]
    MappingsList,
}

/// Why a file of the suite cannot be read.
#[derive(Debug, Error)]
pub(crate) enum FormatError {
    /// The file or folder cannot be read at all.
    #[error("`{}` cannot be read", path.display())]
    Unreadable {
        /// The file or folder.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The file is no JSON5 document of the kind it should be.
    #[error("`{}` is no {document}", path.display())]
    Unparsable {
        /// The file.
        path: PathBuf,
        /// What it should be.
        document: Document,
        /// Why it is not.
        #[source]
        source: serde_json5::Error,
    },
    /// A scenario folder's name does not start with a scenario id.
    #[error("the folder `{}` does not start with a scenario id followed by `-`", path.display())]
    FolderName {
        /// The folder.
        path: PathBuf,
        /// Why its name holds no id.
        #[source]
        source: ScenarioIdError,
    },
    /// A descriptor's name is no stack name.
    #[error("`{}` is not named after a stack", path.display())]
    StackName {
        /// The descriptor.
        path: PathBuf,
        /// Why its name is no stack name.
        #[source]
        source: StackNameError,
    },
}
