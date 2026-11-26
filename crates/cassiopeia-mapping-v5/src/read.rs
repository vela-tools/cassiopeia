use crate::{document_reader::read_document, reader::Reader, unique_keys::UniqueKeys};
use cassiopeia_mapping::{
    compiled::compiled_mapping::CompiledMapping,
    document::mapping_document::MappingDocument,
    error::{MappingError, Result},
    mapping_finding::MappingFinding,
    template::runner::TemplateRunner,
};
use std::path::Path;

/// Reads a mapping format v5 document held in memory into a mapping document of the model.
/// `origin` names the document in error messages.
///
/// # Errors
/// Returns [`MappingError::Parse`] when the content is no JSON5, and [`MappingError::Refused`]
/// naming the declaration that cannot load and why.
pub fn read(content: &str, origin: &Path) -> Result<MappingDocument> {
    let UniqueKeys(document) = serde_json5::from_str::<UniqueKeys>(content).map_err(|source| MappingError::Parse {
        path: origin.to_path_buf(),
        source,
    })?;
    read_document(&Reader::new(origin), document)
}

/// Reads a mapping format v5 document held in memory (see [`read`]) and compiles every template of
/// it against `runner`. A v5 document loads with nothing to report, so it gives no finding.
///
/// # Errors
/// Returns the [`MappingError`] of [`read`], or of the first template that cannot be compiled.
pub fn compile(content: &str, origin: &Path, runner: &mut TemplateRunner) -> Result<(CompiledMapping, Vec<MappingFinding>)> {
    let document = read(content, origin)?;
    Ok((CompiledMapping::compile(&document, origin, runner)?, Vec::new()))
}
