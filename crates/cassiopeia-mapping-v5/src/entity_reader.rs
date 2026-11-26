use crate::{
    attribute_reader::{DeclarationRole, read_instances},
    data_models_reader::read_data_models,
    reader::{EntityItems, Reader},
    template_text::{TemplateRole, template, uri_template},
    types_reader::read_types,
};
use cassiopeia_mapping::{
    document::{
        each_declaration::EachDeclaration,
        entity_template::EntityTemplate,
        item_binding::ItemBinding,
        item_source::ItemSource,
        scope_declaration::ScopeDeclaration,
        template_form::Written,
    },
    error::Result,
    refusal::{declaration_path::DeclarationPath, json_shape::JsonShape, refusal_reason::RefusalReason},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::{
    data_models::DataModels,
    entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, name::NameBuf, reserved_member::ReservedName},
};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// The attributes ETSI GS CIM 009 v1.9.1 Table 5.2.4-1 names for an entity, each a `GeoProperty`.
const GEO_PROPERTIES: [&str; 3] = ["location", "observationSpace", "operationSpace"];

/// Reads the entity template at `path`: its `each`, `id`, `dataModel`, `type`, `scope` and
/// `expiresAt`, and every other key as an attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) naming the
/// declaration that cannot load.
pub(crate) fn read_entity(reader: &Reader<'_>, path: &DeclarationPath, entity: JsonValue) -> Result<EntityTemplate> {
    let mut members = reader.object(path, entity)?;
    let each = members
        .shift_remove("each")
        .map(|each| read_each(reader, &path.key("each"), each))
        .transpose()?;
    let reader = &reader.in_entity(if each.is_some() { EntityItems::PerItem } else { EntityItems::None });
    let id = members
        .shift_remove("id")
        .ok_or_else(|| reader.refuse(path, RefusalReason::MissingEntityMember { member: "id" }))?;
    let id_path = path.key("id");
    let id = uri_template(reader, &id_path, reader.text(&id_path, id)?, TemplateRole::Id)?;
    let data_models = members
        .shift_remove("dataModel")
        .map(|data_models| read_data_models(reader, &path.key("dataModel"), data_models))
        .transpose()?
        .unwrap_or_default();
    let entity_type = read_entity_type(reader, path, members.shift_remove("type"), &data_models)?;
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
        .data_models(data_models)
        .scope(scope)
        .expires_at(expires_at)
        .each(each)
        .attributes(attributes)
        .build())
}

/// The type of the entity template at `path`: the `type` it declares, which includes the type of
/// every data model it follows, or, when it declares none, the types those models describe.
///
/// A model's `@context` maps the model's name to the model's IRI, so only a type written as either
/// means what the model describes (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
fn read_entity_type(reader: &Reader<'_>, path: &DeclarationPath, declared: Option<JsonValue>, data_models: &DataModels) -> Result<EntityTypes> {
    let Some(declared) = declared else {
        return data_models
            .entity_types()
            .ok_or_else(|| reader.refuse(path, RefusalReason::MissingEntityMember { member: "type" }));
    };
    let type_path = path.key("type");
    let declared = read_types(reader, &type_path, declared)?;
    match data_models
        .iter()
        .find(|model| !declared.types().iter().any(|type_name| model.names(type_name)))
    {
        // The refusal outlives the models it is read from.
        Some(model) => Err(reader.refuse(&type_path, RefusalReason::TypeOmitsDataModel { model: model.clone() })),
        None => Ok(declared),
    }
}

/// The `each` at `path`: one template whose value is the list of items the entity template
/// produces one entity per item of, each bound as `item`. An attribute declaration in its place is
/// refused, since no attribute takes the name of a directive.
fn read_each(reader: &Reader<'_>, path: &DeclarationPath, each: JsonValue) -> Result<EachDeclaration<Written>> {
    if each.is_object() {
        return Err(reader.refuse(path, RefusalReason::EntityDirectiveName));
    }
    let items = template(reader, path, reader.text(path, each)?, TemplateRole::Each)?;
    Ok(EachDeclaration::new(ItemSource::Template(items), ItemBinding::Namespace))
}

/// The name `key` gives an attribute of an entity, refusing a name that is no NGSI-LD name and one
/// NGSI-LD reserves. The directives of the entity template, `each` and `dataModel`, are read before
/// any attribute, so no key names one.
fn attribute_name(reader: &Reader<'_>, path: &DeclarationPath, key: &str) -> Result<NameBuf> {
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
        JsonValue::String(text) => template(reader, path, text, TemplateRole::Member),
        JsonValue::Object(_) => Err(reader.refuse(path, RefusalReason::EntityMemberShape)),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_)) => Err(reader.refuse(
            path,
            RefusalReason::NotText {
                found: JsonShape::from(&other),
            },
        )),
    }
}
