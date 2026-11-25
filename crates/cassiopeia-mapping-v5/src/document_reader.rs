use crate::{entity_reader::read_entity, reader::Reader};
use cassiopeia_mapping::{
    document::{entity_label::EntityLabel, mapping_document::MappingDocument},
    error::{MappingError, Result},
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::template_namespaces::TemplateNamespaces,
};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// The `version` a mapping format v5 document declares.
const VERSION: &str = "v5";

/// Reads a mapping format v5 document, already parsed, into a mapping document of the model.
///
/// The top level holds `version`, which is `"v5"`, and `entities`, a map of at least one label to
/// an entity template, in the order the entity templates are applied to every record.
///
/// # Errors
/// Returns [`MappingError::UnsupportedVersion`] for another `version`, and
/// [`MappingError::Refused`] naming the declaration that cannot load.
pub(crate) fn read_document(reader: &Reader<'_>, document: JsonValue) -> Result<MappingDocument> {
    let root = DeclarationPath::document();
    let mut top = reader.object(&root, document)?;
    match top.shift_remove("version") {
        Some(JsonValue::String(version)) if version == VERSION => {}
        other => return Err(reader.unsupported_version(other.as_ref())),
    }
    let entities_path = root.key("entities");
    let entities = top
        .shift_remove("entities")
        .ok_or_else(|| reader.refuse(&root, RefusalReason::NoEntityTemplate))?;
    if let Some(key) = top.keys().next() {
        return Err(reader.refuse(&root.key(key), RefusalReason::TopLevelKey));
    }
    let entities = reader.object(&entities_path, entities)?;
    if entities.is_empty() {
        return Err(reader.refuse(&entities_path, RefusalReason::NoEntityTemplate));
    }
    let mut templates = IndexMap::with_capacity(entities.len());
    for (key, entity) in entities {
        let label = EntityLabel::new(key.as_str()).map_err(|source| reader.refuse(&entities_path.key(&key), RefusalReason::Label(source)))?;
        let template = read_entity(reader, &root.label(&label), entity)?;
        templates.insert(label, template);
    }
    Ok(MappingDocument::new(TemplateNamespaces::Entities, templates))
}

impl Reader<'_> {
    /// The refusal of a document declaring `version`, or none, as a version this reader does not
    /// read.
    pub(crate) fn unsupported_version(&self, version: Option<&JsonValue>) -> MappingError {
        MappingError::UnsupportedVersion {
            path: self.origin().to_path_buf(),
            version: version.map(|version| version.to_string().into_boxed_str()),
        }
    }
}
