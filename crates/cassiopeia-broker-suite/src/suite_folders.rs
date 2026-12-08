//! Where the suite keeps its scenarios, stacks and shared files.

use std::path::{Path, PathBuf};

/// The folders of the suite's crate, found from the crate's own directory, which the build names.
#[derive(Debug, Clone)]
pub(crate) struct SuiteFolders {
    root: PathBuf,
}

impl SuiteFolders {
    /// The folders of this crate's checkout.
    pub(crate) fn of_crate() -> SuiteFolders {
        SuiteFolders {
            root: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        }
    }

    /// The folder of the scenarios: one folder per family, one folder per scenario in it.
    pub(crate) fn scenarios(&self) -> PathBuf {
        self.root.join("scenarios")
    }

    /// The folder of the compose files and the descriptors of the stacks.
    pub(crate) fn stacks(&self) -> PathBuf {
        self.root.join("stacks")
    }

    /// The folder of the datasets the scenarios share.
    pub(crate) fn datasets(&self) -> PathBuf {
        self.scenarios().join("datasets")
    }

    /// The folder of the manifests the scenarios start from.
    pub(crate) fn manifests(&self) -> PathBuf {
        self.scenarios().join("manifests")
    }

    /// The NGSI-v2 fixtures of the pipeline, whose mappings the scenarios read by path.
    pub(crate) fn fixtures(&self) -> PathBuf {
        self.root.join(Path::new("../cassiopeia-pipeline/tests/fixtures/ngsi-v2"))
    }
}
