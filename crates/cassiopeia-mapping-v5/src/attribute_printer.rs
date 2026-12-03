use crate::{
    key_class::{KeyClass, classify, value_member},
    print_error::{PrintError, UnprintableConstruct},
    qualifier_printer::{print_dataset_id, print_qualifier},
    reading_printer::{ReadingDirectives, geo_directives, identifier_reading, json_reading, list_directives, property_directives},
    time_value_type::time_value_type,
    types_printer::print_types,
    uri_printer::uri_text,
    value_printer::{print_language_map, print_value, print_vocab},
};
use cassiopeia_mapping::{
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        attribute_instances::AttributeInstances,
        item_source::ItemSource,
        language_map_reading::LanguageMapReading,
        object_list_declaration::ObjectListDeclaration,
        qualifiers::{QualifierDeclaration, Qualifiers},
        relationship_objects::RelationshipObjects,
        template_form::Written,
    },
    refusal::declaration_path::DeclarationPath,
    template::uri::uri_template::UriTemplate,
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, value_type::ValueType};
use serde_json::{Map, Value as JsonValue};

/// What one declaration is written with besides its type, its qualifiers and its sub-attributes.
struct Printed<'d> {
    /// The value member's text.
    value: JsonValue,
    /// The `as` and `geometry` directives.
    directives: ReadingDirectives,
    /// The `valueType`.
    value_type: Option<&'d ValueType>,
    /// The `objectType` of a relationship.
    object_type: Option<&'d EntityTypes>,
    /// The `unitCode` of a `Property`.
    unit_code: Option<&'d QualifierDeclaration<Written>>,
}

/// The text of the attribute, or sub-attribute, at `path`: one declaration, or an array of the
/// instances of a multi-attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
///
/// # Errors
/// Returns [`PrintError`] naming the first value of the declarations that cannot be printed.
pub(crate) fn print_instances(path: &DeclarationPath, instances: &AttributeInstances<Written>) -> Result<JsonValue, PrintError> {
    match instances {
        AttributeInstances::Single(declaration) => print_declaration(path, declaration),
        AttributeInstances::Multiple(declarations) => declarations
            .iter()
            .enumerate()
            .map(|(index, declaration)| print_declaration(&path.element(index), declaration))
            .collect::<Result<Vec<JsonValue>, PrintError>>()
            .map(JsonValue::Array),
    }
}

/// The text of one declaration at `path`, its keys in the order `each`, `type`, the value member,
/// `as`, `geometry`, `valueType`, `objectType`, `datasetId`, `observedAt`, `expiresAt`, `unitCode`,
/// then its sub-attributes. A `Property` writes no `type`, which v5 reads as `Property`.
fn print_declaration(path: &DeclarationPath, declaration: &AttributeDeclaration<Written>) -> Result<JsonValue, PrintError> {
    let kind = declaration.kind();
    let printed = printed(path, declaration)?;
    let mut members = Map::new();
    if let Some(items) = declaration.each() {
        members.insert("each".to_owned(), JsonValue::String(each_text(&path.key("each"), items)?.to_owned()));
    }
    if kind != NgsiLdAttributeKind::Property {
        members.insert("type".to_owned(), JsonValue::String(kind.to_string()));
    }
    members.insert(value_member(kind).to_owned(), printed.value);
    if let Some(reading) = printed.directives.reading {
        members.insert("as".to_owned(), JsonValue::String(reading.to_string()));
    }
    if let Some(geometry) = printed.directives.geometry {
        members.insert("geometry".to_owned(), geometry);
    }
    if let Some(value_type) = printed.value_type {
        members.insert("valueType".to_owned(), JsonValue::String(value_type.as_str().to_owned()));
    }
    if let Some(object_type) = printed.object_type {
        members.insert("objectType".to_owned(), print_types(object_type));
    }
    print_qualifiers(path, declaration.qualifiers(), &mut members)?;
    if let Some(unit_code) = printed.unit_code {
        members.insert("unitCode".to_owned(), print_qualifier(&path.key("unitCode"), unit_code)?);
    }
    print_sub_attributes(path, kind, declaration.sub_attributes(), &mut members)?;
    Ok(JsonValue::Object(members))
}

/// What the declaration at `path` is written with, by its type.
fn printed<'d>(path: &DeclarationPath, declaration: &'d AttributeDeclaration<Written>) -> Result<Printed<'d>, PrintError> {
    let value_path = path.key(value_member(declaration.kind()));
    let unread = || ReadingDirectives { reading: None, geometry: None };
    Ok(match declaration {
        AttributeDeclaration::Property(property) => Printed {
            value: print_value(&value_path, property.value().value())?,
            directives: property_directives(path, property.value(), property.value_type().as_ref())?,
            value_type: property.value_type().as_ref(),
            object_type: None,
            unit_code: property.unit_code().as_ref(),
        },
        AttributeDeclaration::GeoProperty(geo) => Printed {
            value: print_value(&value_path, geo.value().value())?,
            directives: geo_directives(path, geo.value())?,
            value_type: holding_no_time(path, geo.value_type().as_ref())?,
            object_type: None,
            unit_code: None,
        },
        AttributeDeclaration::LanguageProperty(language) => {
            match language.reading() {
                LanguageMapReading::Localized => {}
                LanguageMapReading::V4 => return Err(PrintError::new(value_path, UnprintableConstruct::V4LanguageMap)),
            }
            Printed {
                value: print_language_map(&value_path, language.value())?,
                directives: unread(),
                value_type: holding_no_time(path, language.value_type().as_ref())?,
                object_type: None,
                unit_code: None,
            }
        }
        AttributeDeclaration::VocabProperty(vocab) => {
            let (value, reading) = print_vocab(&value_path, vocab.value())?;
            Printed {
                value,
                directives: ReadingDirectives {
                    reading: identifier_reading(reading),
                    geometry: None,
                },
                value_type: holding_no_time(path, vocab.value_type().as_ref())?,
                object_type: None,
                unit_code: None,
            }
        }
        AttributeDeclaration::ListProperty(list) => Printed {
            value: print_value(&value_path, list.value().value())?,
            directives: list_directives(path, list.value(), list.value_type().as_ref())?,
            value_type: list.value_type().as_ref(),
            object_type: None,
            unit_code: None,
        },
        AttributeDeclaration::JsonProperty(json) => Printed {
            value: print_value(&value_path, json.value().value())?,
            directives: ReadingDirectives {
                reading: json_reading(json.value().reading()),
                geometry: None,
            },
            value_type: holding_no_time(path, json.value_type().as_ref())?,
            object_type: None,
            unit_code: None,
        },
        AttributeDeclaration::Relationship(relationship) => Printed {
            value: print_object(&value_path, relationship.object())?,
            directives: unread(),
            value_type: None,
            object_type: relationship.object_type().as_ref(),
            unit_code: None,
        },
        AttributeDeclaration::ListRelationship(relationship) => Printed {
            value: print_object_list(&value_path, relationship.object_list())?,
            directives: unread(),
            value_type: None,
            object_type: relationship.object_type().as_ref(),
            unit_code: None,
        },
    })
}

/// `value_type`, which a declaration of a type that reads no time declares at `path`, refusing one
/// naming a time.
fn holding_no_time<'v>(path: &DeclarationPath, value_type: Option<&'v ValueType>) -> Result<Option<&'v ValueType>, PrintError> {
    match value_type.and_then(time_value_type) {
        Some(_) => Err(PrintError::new(path.key("valueType"), UnprintableConstruct::TimeValueTypeNotHeld)),
        None => Ok(value_type),
    }
}

/// Writes the `datasetId`, `observedAt` and `expiresAt` of the declaration at `path` into
/// `members`, each when declared.
fn print_qualifiers(path: &DeclarationPath, qualifiers: &Qualifiers<Written>, members: &mut Map<String, JsonValue>) -> Result<(), PrintError> {
    if let Some(dataset_id) = qualifiers.dataset_id() {
        members.insert("datasetId".to_owned(), print_dataset_id(&path.key("datasetId"), dataset_id)?);
    }
    if let Some(observed_at) = qualifiers.observed_at() {
        members.insert("observedAt".to_owned(), print_qualifier(&path.key("observedAt"), observed_at)?);
    }
    if let Some(expires_at) = qualifiers.expires_at() {
        members.insert("expiresAt".to_owned(), print_qualifier(&path.key("expiresAt"), expires_at)?);
    }
    Ok(())
}

/// Writes the sub-attributes of the declaration of `kind` at `path` into `members`, refusing one
/// whose name the declaration reads as a member or a directive.
fn print_sub_attributes(
    path: &DeclarationPath,
    kind: NgsiLdAttributeKind,
    sub_attributes: &SubAttributes<Written>,
    members: &mut Map<String, JsonValue>,
) -> Result<(), PrintError> {
    for (name, instances) in sub_attributes {
        let sub_path = path.key(name.as_str());
        if classify(kind, name.as_str()) != KeyClass::SubAttribute {
            return Err(PrintError::new(sub_path, UnprintableConstruct::SubAttributeName));
        }
        members.insert(name.to_string(), print_instances(&sub_path, instances)?);
    }
    Ok(())
}

/// The text of a `Relationship`'s `object` at `path`: one URI template, or an array of them.
fn print_object(path: &DeclarationPath, object: &RelationshipObjects<Written>) -> Result<JsonValue, PrintError> {
    match object {
        RelationshipObjects::One(template) => uri_text(path, template).map(JsonValue::String),
        RelationshipObjects::List(templates) => print_uri_templates(path, templates.as_slice()),
    }
}

/// The text of a `ListRelationship`'s `objectList` at `path`: a template, an array of templates, or
/// an element `{ each, object }`.
fn print_object_list(path: &DeclarationPath, object_list: &ObjectListDeclaration<Written>) -> Result<JsonValue, PrintError> {
    match object_list {
        ObjectListDeclaration::Template(template) => uri_text(path, template).map(JsonValue::String),
        ObjectListDeclaration::Elements(templates) => print_uri_templates(path, templates.as_slice()),
        ObjectListDeclaration::Each { items, object } => {
            let mut element = Map::new();
            element.insert("each".to_owned(), JsonValue::String(each_text(&path.key("each"), items)?.to_owned()));
            element.insert("object".to_owned(), JsonValue::String(uri_text(&path.key("object"), object)?));
            Ok(JsonValue::Object(element))
        }
    }
}

/// The text of the `each` at `path`, which gives its items from `items`: its one template, refusing
/// the identifier tokens of a mapping format v4 list, which v5 writes no `each` for.
fn each_text<'i>(path: &DeclarationPath, items: &'i ItemSource<Written>) -> Result<&'i str, PrintError> {
    match items {
        ItemSource::Template(items) => Ok(items.as_str()),
        ItemSource::V4Tokens(_) => Err(PrintError::new(path.clone(), UnprintableConstruct::V4Tokens)),
    }
}

/// The array of the texts of `templates`, the elements of the array at `path`.
fn print_uri_templates(path: &DeclarationPath, templates: &[UriTemplate]) -> Result<JsonValue, PrintError> {
    templates
        .iter()
        .enumerate()
        .map(|(index, template)| uri_text(&path.element(index), template).map(JsonValue::String))
        .collect::<Result<Vec<JsonValue>, PrintError>>()
        .map(JsonValue::Array)
}
