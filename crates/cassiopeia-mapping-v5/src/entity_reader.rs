use crate::{
    attribute_reader::{DeclarationRole, read_instances},
    reader::Reader,
    template_text::{ItemScope, template, uri_template},
    types_reader::read_types,
};
use cassiopeia_mapping::{
    document::{entity_template::EntityTemplate, scope_declaration::ScopeDeclaration},
    error::Result,
    refusal::{declaration_path::DeclarationPath, json_shape::JsonShape, refusal_reason::RefusalReason},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf, reserved_member::ReservedName};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// The directives of an entity template, which no attribute of an entity takes the name of.
const DIRECTIVES: [&str; 2] = ["each", "dataModel"];

/// The attributes ETSI GS CIM 009 v1.9.1 Table 5.2.4-1 names for an entity, each a `GeoProperty`.
const GEO_PROPERTIES: [&str; 3] = ["location", "observationSpace", "operationSpace"];

/// Reads the entity template at `path`: its `id`, `type`, `scope` and `expiresAt`, and every other
/// key as an attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) naming the
/// declaration that cannot load.
pub(crate) fn read_entity(reader: &Reader<'_>, path: &DeclarationPath, entity: JsonValue) -> Result<EntityTemplate> {
    let mut members = reader.object(path, entity)?;
    let id = members
        .shift_remove("id")
        .ok_or_else(|| reader.refuse(path, RefusalReason::MissingEntityMember { member: "id" }))?;
    let id_path = path.key("id");
    let id = uri_template(reader, &id_path, reader.text(&id_path, id)?, ItemScope::Outside)?;
    let entity_type = members
        .shift_remove("type")
        .ok_or_else(|| reader.refuse(path, RefusalReason::MissingEntityMember { member: "type" }))?;
    let entity_type = read_types(reader, &path.key("type"), entity_type)?;
    let scope = members
        .shift_remove("scope")
        .map(|scope| read_scope(reader, &path.key("scope"), scope))
        .transpose()?;
    let expires_at = members
        .shift_remove("expiresAt")
        .map(|expires_at| entity_template(reader, &path.key("expiresAt"), expires_at))
        .transpose()?;

    let mut attributes = IndexMap::with_capacity(members.len());
    for (key, declaration) in members {
        let attribute_path = path.key(&key);
        let name = attribute_name(reader, &attribute_path, &key)?;
        let instances = read_instances(reader, &attribute_path, declaration, DeclarationRole::Attribute)?;
        if GEO_PROPERTIES.contains(&key.as_str()) && instances.first().kind() != NgsiLdAttributeKind::GeoProperty {
            return Err(reader.refuse(&attribute_path, RefusalReason::GeoPropertyOnly));
        }
        attributes.insert(name, instances);
    }

    Ok(EntityTemplate::builder()
        .id(id)
        .entity_type(entity_type)
        .scope(scope)
        .expires_at(expires_at)
        .attributes(attributes)
        .build())
}

/// The name `key` gives an attribute of an entity, refusing a name that is no NGSI-LD name, one
/// NGSI-LD reserves, and one of a directive of the entity template.
fn attribute_name(reader: &Reader<'_>, path: &DeclarationPath, key: &str) -> Result<NameBuf> {
    if DIRECTIVES.contains(&key) {
        return Err(reader.refuse(path, RefusalReason::EntityDirectiveName));
    }
    let name = NameBuf::new(key).map_err(|source| reader.refuse(path, RefusalReason::InvalidName(source)))?;
    match ReservedName::of(&name) {
        Some(reason) => Err(reader.refuse(path, RefusalReason::ReservedName { reason })),
        None => Ok(name),
    }
}

/// The `scope` at `path`: one template, or an array of them (ETSI GS CIM 009 v1.9.1 clause 4.18).
fn read_scope(reader: &Reader<'_>, path: &DeclarationPath, scope: JsonValue) -> Result<ScopeDeclaration> {
    let templates = match scope {
        JsonValue::Array(items) => items
            .into_iter()
            .enumerate()
            .map(|(index, item)| entity_template(reader, &path.element(index), item))
            .collect::<Result<Vec<TemplateSource>>>()?,
        single @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
            vec![entity_template(reader, path, single)?]
        }
    };
    Vec1::try_from_vec(templates)
        .map(ScopeDeclaration::new)
        .map_err(|_| reader.refuse(path, RefusalReason::NotText { found: JsonShape::Array }))
}

/// The template a member of the entity at `path` holds, refusing an attribute declaration in its
/// place.
fn entity_template(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<TemplateSource> {
    match value {
        JsonValue::String(text) => template(reader, path, text, ItemScope::Outside),
        JsonValue::Object(_) => Err(reader.refuse(path, RefusalReason::EntityMemberShape)),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_)) => Err(reader.refuse(
            path,
            RefusalReason::NotText {
                found: JsonShape::from(&other),
            },
        )),
    }
}
