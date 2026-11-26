use crate::{
    editor::{
        EditorAttribute,
        conversion_error::ConversionError,
        declaration_building::declaration,
        mapped_tree::filter_mapped,
        printed_mapping::PrintedMapping,
    },
    screen::wizard::editor_key::EditorKey,
};
use cassiopeia_mapping::{
    document::{attribute_instances::AttributeInstances, entity_label::EntityLabel, entity_template::EntityTemplate, mapping_document::MappingDocument},
    template::template_namespaces::TemplateNamespaces,
};
use cassiopeia_mapping_v5::{entity_id::read_entity_id, print::print, read::read};
use cassiopeia_ngsi_ld::{
    data_model::DataModel,
    data_models::DataModels,
    entity::{entity_types::EntityTypes, name::NameBuf},
};
use indexmap::IndexMap;
use std::path::PathBuf;
use vec1::vec1;

/// The mapping the wizard built for `model`, printed as mapping format v5 text: one entity template,
/// labelled after the model's type, whose `id` is `id` and whose attributes are the mapped ones of
/// `attributes`.
///
/// The text is read back by the loader, which must load it as the document printed, as reading
/// every file the wizard writes will.
///
/// # Errors
/// Returns the [`ConversionError`] of an attribute that cannot be declared, of an `id` that cannot
/// be read, of a document that cannot be printed, [`ConversionError::Mapping`] when the printed text
/// does not load, and [`ConversionError::ReadBackDiffers`] when it loads as another document.
pub fn printed_mapping(model: &DataModel, id: &str, attributes: &IndexMap<EditorKey, EditorAttribute>) -> Result<PrintedMapping, ConversionError> {
    let document = document(model, id, attributes)?;
    let text = print(&document)?;
    let file_name = PathBuf::from(format!("{}.json5", model.entity_type()));
    if read(&text, &file_name)? == document {
        Ok(PrintedMapping::new(file_name, text))
    } else {
        Err(ConversionError::ReadBackDiffers)
    }
}

/// The mapping document of one entity template for `model`.
fn document(model: &DataModel, id: &str, attributes: &IndexMap<EditorKey, EditorAttribute>) -> Result<MappingDocument, ConversionError> {
    let declared = filter_mapped(attributes)
        .iter()
        .map(|(key, mapped)| {
            let text = key.to_string();
            let name = NameBuf::new(text.as_str()).map_err(|source| ConversionError::AttributeName { name: text, source })?;
            let declaration = declaration(&name, mapped)?;
            Ok((name, AttributeInstances::Single(Box::new(declaration))))
        })
        .collect::<Result<IndexMap<NameBuf, AttributeInstances<_>>, ConversionError>>()?;
    let template = EntityTemplate::builder()
        .id(read_entity_id(id).map_err(ConversionError::EntityId)?)
        // The template owns its type and models, apart from the model the wizard targets.
        .entity_type(EntityTypes::from(model.entity_type().clone()))
        .data_models(data_models(model))
        .attributes(declared)
        .build();
    let mut entities = IndexMap::with_capacity(1);
    entities.insert(EntityLabel::of_type(model.entity_type()), template);
    Ok(MappingDocument::new(TemplateNamespaces::Entities, entities))
}

/// The Smart Data Models an entity of `model` follows: the model, when a repository qualifies it,
/// and none for a model named alone, whose entities are of a custom type.
fn data_models(model: &DataModel) -> DataModels {
    match model {
        // The template owns its models, apart from the model the wizard targets.
        DataModel::Qualified(qualified) => DataModels::from(vec1![qualified.clone()]),
        DataModel::Unqualified { .. } => DataModels::default(),
    }
}
