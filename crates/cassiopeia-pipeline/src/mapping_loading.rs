use cassiopeia_common::error::io::{IoAction, IoError};
use cassiopeia_mapping::{
    compiled::compiled_mapping::CompiledMapping,
    error::Result,
    mapping_finding::MappingFinding,
    mapping_version::MappingVersion,
    template::runner::TemplateRunner,
};
use cassiopeia_mapping_v4::read as v4;
use cassiopeia_mapping_v5::read as v5;
use std::{fs::read_to_string, path::Path};

/// Reads the mapping document at `path` and compiles every entity template it declares into
/// `runner`, with what reading it found.
///
/// The document is read with the reader of the mapping format its `version` declares, so v4 and v5
/// documents load side by side in one run.
///
/// # Errors
/// Returns [`MappingError::Io`](cassiopeia_mapping::error::MappingError::Io) when the file cannot
/// be read, [`MappingError::UnsupportedVersion`](cassiopeia_mapping::error::MappingError::UnsupportedVersion)
/// when it declares a version Cassiopeia does not read, and the
/// [`MappingError`](cassiopeia_mapping::error::MappingError) reading or compiling it gives
/// otherwise.
pub(crate) fn load_mapping(path: &Path, runner: &mut TemplateRunner) -> Result<(CompiledMapping, Vec<MappingFinding>)> {
    let content = read_to_string(path).map_err(|source| IoError::FileOperation {
        source,
        path: path.to_path_buf(),
        action: IoAction::Read,
    })?;
    match MappingVersion::of(&content, path)? {
        MappingVersion::V4 => v4::compile(&content, path, runner),
        MappingVersion::V5 => v5::compile(&content, path, runner),
    }
}
