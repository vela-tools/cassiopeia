use crate::{
    attribute_printer::print_instances,
    entity_keys::{ENTITY_MEMBERS, GEO_PROPERTIES},
    one_or_more::one_or_more,
    print_error::{PrintError, UnprintableConstruct},
    types_printer::print_types,
    uri_printer::uri_text,
};
use cassiopeia_mapping::{
    document::{
        each_declaration::EachDeclaration,
        entity_template::EntityTemplate,
        item_binding::ItemBinding,
        item_source::ItemSource,
        template_form::Written,
    },
    refusal::declaration_path::DeclarationPath,
};
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use serde_json::{Map, Value as JsonValue};

/// The text of the entity template at `path`, its keys in the order `each`, `id`, `type`,
/// `dataModel`, `scope`, `expiresAt`, then its attributes in declaration order.
///
/// The `type` is left out when it is the type of every data model the template follows, in order,
/// which v5 reads it as when none is declared.
///
/// # Errors
/// Returns [`PrintError`] for a mapping format v4 synthetic entity, an `each` no v5 text declares, a
/// type that does not name every data model, an attribute named as a member of the template, and
/// any declaration that cannot be printed.
pub(crate) fn print_entity(path: &DeclarationPath, template: &EntityTemplate) -> Result<JsonValue, PrintError> {
    if template.declarer().is_some() {
        return Err(PrintError::new(path.clone(), UnprintableConstruct::V4Declarer));
    }
    let mut members = Map::new();
    if let Some(each) = template.each() {
        members.insert("each".to_owned(), print_each(&path.key("each"), each)?);
    }
    members.insert("id".to_owned(), JsonValue::String(uri_text(&path.key("id"), template.id())?));
    let models = template.data_models();
    if models.entity_types().as_ref() != Some(template.entity_type()) {
        let types = template.entity_type().types();
        if models.iter().any(|model| !types.iter().any(|type_name| model.names(type_name))) {
            return Err(PrintError::new(path.key("type"), UnprintableConstruct::TypeOmitsDataModel));
        }
        members.insert("type".to_owned(), print_types(template.entity_type()));
    }
    if !models.is_empty() {
        members.insert(
            "dataModel".to_owned(),
            one_or_more(models.iter().map(|model| JsonValue::String(model.to_string())).collect()),
        );
    }
    if let Some(scope) = template.scope() {
        members.insert(
            "scope".to_owned(),
            one_or_more(
                scope
                    .templates()
                    .iter()
                    .map(|template| JsonValue::String(template.as_str().to_owned()))
                    .collect(),
            ),
        );
    }
    if let Some(expires_at) = template.expires_at() {
        members.insert("expiresAt".to_owned(), JsonValue::String(expires_at.as_str().to_owned()));
    }
    for (name, instances) in template.attributes() {
        let attribute_path = path.key(name.as_str());
        if ENTITY_MEMBERS.contains(&name.as_str()) {
            return Err(PrintError::new(attribute_path, UnprintableConstruct::AttributeName));
        }
        if GEO_PROPERTIES.contains(&name.as_str()) && instances.first().kind() != NgsiLdAttributeKind::GeoProperty {
            return Err(PrintError::new(attribute_path, UnprintableConstruct::GeoPropertyName));
        }
        members.insert(name.to_string(), print_instances(&attribute_path, instances)?);
    }
    Ok(JsonValue::Object(members))
}

/// The text of the `each` at `path`: the one template whose value is the list, each item bound as
/// `item`.
fn print_each(path: &DeclarationPath, each: &EachDeclaration<Written>) -> Result<JsonValue, PrintError> {
    match (each.items(), each.binding()) {
        (ItemSource::Template(items), ItemBinding::Namespace) => Ok(JsonValue::String(items.as_str().to_owned())),
        (ItemSource::Template(_) | ItemSource::V4Tokens(_), ItemBinding::PositionalRecord) => {
            Err(PrintError::new(path.clone(), UnprintableConstruct::PositionalRecord))
        }
        (ItemSource::V4Tokens(_), ItemBinding::Namespace) => Err(PrintError::new(path.clone(), UnprintableConstruct::V4Tokens)),
    }
}
