use cassiopeia_common::error::io::{IoAction, IoError};
use cassiopeia_mapping::{compiled::compiled_mapping::CompiledMapping, error::Result, mapping_finding::MappingFinding, template::runner::TemplateRunner};
use cassiopeia_mapping_v4::read::compile;
use std::{fs::read_to_string, path::Path};

/// Reads the mapping document at `path` and compiles every entity template it declares into
/// `runner`, with what reading it found.
///
/// Every document is read as mapping format v4.
///
/// # Errors
/// Returns [`MappingError::Io`](cassiopeia_mapping::error::MappingError::Io) when the file cannot
/// be read, and the [`MappingError`](cassiopeia_mapping::error::MappingError) reading or compiling
/// it gives otherwise.
pub(crate) fn load_mapping(path: &Path, runner: &mut TemplateRunner) -> Result<(CompiledMapping, Vec<MappingFinding>)> {
    let content = read_to_string(path).map_err(|source| IoError::FileOperation {
        source,
        path: path.to_path_buf(),
        action: IoAction::Read,
    })?;
    compile(&content, path, runner)
}
