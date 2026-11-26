use crate::editor::conversion_error::ConversionError;
use cassiopeia_mapping::{
    document::{
        item_source::ItemSource,
        list_relationship_declaration::ListRelationshipDeclaration,
        object_list_declaration::ObjectListDeclaration,
        relationship_declaration::RelationshipDeclaration,
        relationship_objects::RelationshipObjects,
        template_form::Written,
    },
    template::{TemplateSource, template_namespaces::TemplateNamespaces, uri::uri_template::UriTemplate},
};
use cassiopeia_ngsi_ld::{
    data_model::DataModel,
    entity::{entity_types::EntityTypes, name::NameBuf},
};
use vec1::Vec1;

/// The template every object of a `ListRelationship` read from one list is rendered from, once per
/// item, after the prefix its target model gives.
const ITEM: &str = "{{ item }}";

/// The `Relationship` named `attribute` linking to the objects `parts` give (ETSI GS CIM 009 v1.9.1
/// Table 5.2.6-1): with a target model, each part is the identifying part of an entity of the
/// model's type, `urn:ngsi-ld:<Type>:<part>`, and `objectType` names that type; without one, each
/// part is the object as written. Several parts give several objects.
///
/// # Errors
/// Returns [`ConversionError::Object`] for an object that can never render a URI.
pub fn relationship(
    attribute: &NameBuf,
    parts: &Vec1<&TemplateSource>,
    target: Option<&DataModel>,
) -> Result<RelationshipDeclaration<Written>, ConversionError> {
    let objects = parts.try_mapped_ref(|part| object(attribute, target, part.as_str()))?;
    let (first, rest) = objects.split_off_first();
    let object = if rest.is_empty() {
        RelationshipObjects::One(first)
    } else {
        let mut objects = Vec1::new(first);
        objects.extend(rest);
        RelationshipObjects::List(objects)
    };
    Ok(RelationshipDeclaration::builder().object(object).object_type(object_type(target)).build())
}

/// The `ListRelationship` named `attribute` linking to the objects `parts` give (ETSI GS CIM 009
/// v1.9.1 Table 5.2.37-1): with a target model, one part is the list of identifying parts of
/// entities of the model's type, each object `urn:ngsi-ld:<Type>:{{ item }}`, several parts each one
/// such object, and `objectType` names that type; without one, one part is the list of objects as
/// written, and several parts each one object.
///
/// # Errors
/// Returns [`ConversionError::Object`] for an object that can never render a URI.
pub fn list_relationship(
    attribute: &NameBuf,
    parts: &Vec1<&TemplateSource>,
    target: Option<&DataModel>,
) -> Result<ListRelationshipDeclaration<Written>, ConversionError> {
    let object_list = match (parts.as_slice(), target) {
        ([items], Some(_)) => ObjectListDeclaration::Each {
            // The model owns its templates, apart from the editing tree they are typed in.
            items: ItemSource::Template((*items).clone()),
            object: object(attribute, target, ITEM)?,
        },
        ([list], None) => ObjectListDeclaration::Template(object(attribute, None, list.as_str())?),
        (_, Some(_) | None) => ObjectListDeclaration::Elements(parts.try_mapped_ref(|part| object(attribute, target, part.as_str()))?),
    };
    Ok(ListRelationshipDeclaration::builder()
        .object_list(object_list)
        .object_type(object_type(target))
        .build())
}

/// The URI template of one object read from `part`, under the prefix of `target`'s type when the
/// relationship targets a model.
fn object(attribute: &NameBuf, target: Option<&DataModel>, part: &str) -> Result<UriTemplate, ConversionError> {
    let text = match target {
        Some(model) => format!("urn:ngsi-ld:{}:{part}", model.entity_type()),
        None => part.to_owned(),
    };
    UriTemplate::classify(&TemplateSource::new(text), TemplateNamespaces::Entities).map_err(|source| ConversionError::Object {
        // The refusal outlives the tree the name is read from.
        attribute: attribute.clone(),
        source,
    })
}

/// The `objectType` a relationship targeting `target` declares: the type of the model's entities.
fn object_type(target: Option<&DataModel>) -> Option<EntityTypes> {
    // The model owns its types, apart from the editing tree the target is typed in.
    target.map(|model| EntityTypes::from(model.entity_type().clone()))
}
