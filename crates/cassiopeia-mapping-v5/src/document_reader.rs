use crate::{entity_reader::read_entity, reader::Reader};
use cassiopeia_mapping::{
    document::{entity_label::EntityLabel, mapping_document::MappingDocument},
    error::Result,
    mapping_version::MappingVersion,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::template_namespaces::TemplateNamespaces,
};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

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
    let version = top.shift_remove("version");
    match MappingVersion::declared(version.as_ref(), reader.origin())? {
        MappingVersion::V5 => {}
        MappingVersion::V4 => return Err(MappingVersion::unsupported(version.as_ref(), reader.origin())),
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
    let labels = entities
        .keys()
        .map(|key| EntityLabel::new(key.as_str()).map_err(|source| reader.refuse(&entities_path.key(key), RefusalReason::Label(source))))
        .collect::<Result<Vec<EntityLabel>>>()?;
    let reader = reader.with_labels(&labels);
    let mut templates = IndexMap::with_capacity(entities.len());
    for (label, entity) in labels.iter().zip(entities.into_values()) {
        let template = read_entity(&reader, &root.label(label), entity)?;
        // The document owns its labels, held apart from the list the reader checks reads against.
        templates.insert(label.clone(), template);
    }
    Ok(MappingDocument::new(TemplateNamespaces::Entities, templates))
}
