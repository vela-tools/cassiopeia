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
use std::{
    fs::read_to_string,
    path::{Path, PathBuf},
    sync::Arc,
};

/// A mapping file compiled for the run, with the format it is written in and what reading it found.
pub(crate) struct LoadedMapping {
    /// The path the document was loaded from, as the run names it.
    pub(crate) path: PathBuf,
    /// Every entity template the document declares, compiled.
    pub(crate) mapping: Arc<CompiledMapping>,
    /// The mapping format the document declares by its `version`.
    pub(crate) format: MappingVersion,
    /// What reading the document found, reported once per run.
    pub(crate) findings: Vec<MappingFinding>,
}

/// Reads the mapping document at `path` and compiles every entity template it declares into
/// `runner`, with the format it is written in and what reading it found.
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
pub(crate) fn load_mapping(path: &Path, runner: &mut TemplateRunner) -> Result<LoadedMapping> {
    let content = read_to_string(path).map_err(|source| IoError::FileOperation {
        source,
        path: path.to_path_buf(),
        action: IoAction::Read,
    })?;
    let format = MappingVersion::of(&content, path)?;
    let (mapping, findings) = match format {
        MappingVersion::V4 => v4::compile(&content, path, runner),
        MappingVersion::V5 => v5::compile(&content, path, runner),
    }?;
    Ok(LoadedMapping {
        path: path.to_path_buf(),
        mapping: Arc::new(mapping),
        format,
        findings,
    })
}

#[cfg(test)]
mod tests {
    use crate::mapping_loading::load_mapping;
    use cassiopeia_mapping::{mapping_version::MappingVersion, template::runner::TemplateRunner};
    use pretty_assertions::assert_eq;
    use std::fs;
    use temp_dir::TempDir;

    /// The format the mapping document `document` loads as, written to a file of its own.
    fn loaded_format(document: &str) -> MappingVersion {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.json5");
        fs::write(&path, document).unwrap();
        load_mapping(&path, &mut TemplateRunner::new()).unwrap().format
    }

    #[test]
    fn a_v4_document_loads_as_format_v4() {
        assert_eq!(
            loaded_format(r#"{ version: "v4", dataModel: "Station", identity: { entityName: "{{ id }}" }, attributes: { name: { source: "{{ name }}" } } }"#),
            MappingVersion::V4
        );
    }

    #[test]
    fn a_v5_document_loads_as_format_v5() {
        assert_eq!(
            loaded_format(
                r#"{ version: "v5", entities: { station: { id: "urn:ngsi-ld:Station:{{ id }}", type: "Station", name: { value: "{{ name }}" } } } }"#
            ),
            MappingVersion::V5
        );
    }
}
