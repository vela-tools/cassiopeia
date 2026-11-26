use crate::{
    reader::Reader,
    template_text::{TemplateRole, template, uri_template},
};
use cassiopeia_mapping::{
    document::{item_source::ItemSource, object_list_declaration::ObjectListDeclaration, relationship_objects::RelationshipObjects, template_form::Written},
    error::Result,
    refusal::{declaration_path::DeclarationPath, json_shape::JsonShape, refusal_reason::RefusalReason},
    template::uri::uri_template::UriTemplate,
};
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// Reads a Relationship's `object` at `path`: one URI template, or an array of them (ETSI GS CIM
/// 009 v1.9.1 Table 5.2.6-1).
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a value
/// that is no URI template and an empty array.
pub(crate) fn read_object(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<RelationshipObjects<Written>> {
    match value {
        JsonValue::Array(items) => uri_templates(reader, path, items).map(RelationshipObjects::List),
        single @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
            let text = reader.text(path, single)?;
            Ok(RelationshipObjects::One(uri_template(reader, path, text, TemplateRole::Member)?))
        }
    }
}

/// Reads a `ListRelationship`'s `objectList` at `path`: a template resolving to a list of URIs, an
/// array of URI templates, or an element `{ each, object }` giving one object per item of a list
/// (ETSI GS CIM 009 v1.9.1 Table 5.2.37-1).
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a value
/// of another shape, an element with a key it does not hold or without one it needs, and an empty
/// array.
pub(crate) fn read_object_list(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<ObjectListDeclaration<Written>> {
    match value {
        JsonValue::String(text) => Ok(ObjectListDeclaration::Template(uri_template(reader, path, text, TemplateRole::Member)?)),
        JsonValue::Array(items) => uri_templates(reader, path, items).map(ObjectListDeclaration::Elements),
        JsonValue::Object(mut element) => {
            let each = element
                .shift_remove("each")
                .ok_or_else(|| reader.refuse(path, RefusalReason::MissingElementMember { member: "each" }))?;
            let object = element
                .shift_remove("object")
                .ok_or_else(|| reader.refuse(path, RefusalReason::MissingElementMember { member: "object" }))?;
            if let Some(key) = element.keys().next() {
                return Err(reader.refuse(&path.key(key), RefusalReason::ObjectListElementKey));
            }
            let each_path = path.key("each");
            let items = template(reader, &each_path, reader.text(&each_path, each)?, TemplateRole::Member)?;
            let object_path = path.key("object");
            let object = uri_template(reader, &object_path, reader.text(&object_path, object)?, TemplateRole::EachObject)?;
            Ok(ObjectListDeclaration::Each {
                items: ItemSource::Template(items),
                object,
            })
        }
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_)) => Err(reader.refuse(
            path,
            RefusalReason::NotText {
                found: JsonShape::from(&other),
            },
        )),
    }
}

/// The URI templates of the array at `path`, at least one.
fn uri_templates(reader: &Reader<'_>, path: &DeclarationPath, items: Vec<JsonValue>) -> Result<Vec1<UriTemplate>> {
    let templates = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let item_path = path.element(index);
            let text = reader.text(&item_path, item)?;
            uri_template(reader, &item_path, text, TemplateRole::Member)
        })
        .collect::<Result<Vec<UriTemplate>>>()?;
    Vec1::try_from_vec(templates).map_err(|_| reader.refuse(path, RefusalReason::EmptyObjects))
}
