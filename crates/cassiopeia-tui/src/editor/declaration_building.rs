use crate::editor::{
    EditorAttribute,
    conversion_error::ConversionError,
    mapped_tree::{MappedAttribute, MappedValue},
    relationship_building::{list_relationship, relationship},
    value_building::{attribute_value, geometry_value},
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_mapping::{
    conversion::{json_conversion::JsonConversion, list_conversion::ListConversion, property_conversion::PropertyConversion, value_reading::IdentifierReading},
    document::{
        attribute_declaration::AttributeDeclaration,
        coordinate_reading::CoordinateReading,
        geo_property_declaration::{GeoPropertyDeclaration, GeoPropertyValue},
        json_property_declaration::{JsonPropertyDeclaration, JsonPropertyValue},
        language_map_reading::LanguageMapReading,
        language_property_declaration::{LanguagePropertyDeclaration, LanguageValue},
        list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
        property_declaration::{PropertyDeclaration, PropertyValue},
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
        vocab_template::VocabTemplate,
    },
    reading::vocab_value::read_vocab_value,
    refusal::refusal_reason::RefusalReason,
    template::{TemplateSource, template_namespaces::TemplateNamespaces, template_shape::TemplateShape, uri::uri_template::UriTemplate},
};
use cassiopeia_ngsi_ld::{
    data_model::DataModel,
    entity::{
        attribute::{NgsiLdAttributeKind, vocab_term::VocabTerm},
        name::NameBuf,
        value_type::ValueType,
    },
};
use std::str::FromStr;
use vec1::Vec1;

/// The declaration of the attribute `name` that `mapped` writes, of its type, read as its reading
/// names.
///
/// # Errors
/// Returns the [`ConversionError`] of a value that cannot be declared: a target model that is no
/// model identifier, a relationship object or vocab value that is refused, a `GeoProperty` or a
/// `LanguageProperty` with templates that are no geometry or map, a member whose reading cannot
/// apply, and a type written from templates assembled from members.
pub fn declaration(name: &NameBuf, mapped: &MappedAttribute<'_>) -> Result<AttributeDeclaration<Written>, ConversionError> {
    let attribute = mapped.attribute;
    let kind = attribute.attribute_type;
    Ok(match kind {
        NgsiLdAttributeKind::Property => AttributeDeclaration::Property(property(attribute, &mapped.value)?),
        NgsiLdAttributeKind::GeoProperty => AttributeDeclaration::GeoProperty(geo_property(name, attribute, &mapped.value)?),
        NgsiLdAttributeKind::LanguageProperty => AttributeDeclaration::LanguageProperty(language_property(name, parts(name, kind, &mapped.value)?)?),
        NgsiLdAttributeKind::VocabProperty => AttributeDeclaration::VocabProperty(vocab_property(name, attribute, parts(name, kind, &mapped.value)?)?),
        NgsiLdAttributeKind::ListProperty => AttributeDeclaration::ListProperty(list_property(attribute, &mapped.value)?),
        NgsiLdAttributeKind::JsonProperty => AttributeDeclaration::JsonProperty(json_property(attribute, &mapped.value)?),
        NgsiLdAttributeKind::Relationship => {
            AttributeDeclaration::Relationship(relationship(name, parts(name, kind, &mapped.value)?, target(attribute)?.as_ref())?)
        }
        NgsiLdAttributeKind::ListRelationship => {
            AttributeDeclaration::ListRelationship(list_relationship(name, parts(name, kind, &mapped.value)?, target(attribute)?.as_ref())?)
        }
    })
}

/// A `Property` (ETSI GS CIM 009 v1.9.1 Table 5.2.5-1), whose time reading writes the time as its
/// `valueType`.
fn property(attribute: &EditorAttribute, value: &MappedValue<'_>) -> Result<PropertyDeclaration<Written>, ConversionError> {
    let reading = attribute.reading;
    Ok(PropertyDeclaration::builder()
        .value(PropertyValue::new(
            attribute_value(value)?,
            PropertyConversion::named(reading.named(), reading.time(), geometry_target(attribute)),
            GeometryPolicy::default(),
        ))
        .value_type(reading.time().map(ValueType::from))
        .build())
}

/// A `GeoProperty` (Table 5.2.7-1), whose coordinates rendered from templates are read as numbers.
fn geo_property(name: &NameBuf, attribute: &EditorAttribute, value: &MappedValue<'_>) -> Result<GeoPropertyDeclaration<Written>, ConversionError> {
    Ok(GeoPropertyDeclaration::builder()
        .value(GeoPropertyValue::new(
            geometry_value(name, value)?,
            geometry_target(attribute),
            GeometryPolicy::default(),
            CoordinateReading::FromText,
        ))
        .build())
}

/// A `LanguageProperty` (Table 5.2.32-1), whose `languageMap` is read whole from one template.
fn language_property(name: &NameBuf, parts: &Vec1<&TemplateSource>) -> Result<LanguagePropertyDeclaration<Written>, ConversionError> {
    let [whole] = parts.as_slice() else {
        return Err(ConversionError::LanguageParts {
            // The refusal outlives the tree the name is read from.
            attribute: name.clone(),
        });
    };
    Ok(LanguagePropertyDeclaration::builder()
        // The model owns its templates, apart from the editing tree they are typed in.
        .value(LanguageValue::Whole(ValueDeclaration::Structured(StructuredValue::Template((*whole).clone()))))
        .reading(LanguageMapReading::Localized)
        .build())
}

/// A `VocabProperty` (Table 5.2.35-1), one vocab value per template.
fn vocab_property(name: &NameBuf, attribute: &EditorAttribute, parts: &Vec1<&TemplateSource>) -> Result<VocabPropertyDeclaration<Written>, ConversionError> {
    let reading = IdentifierReading::named(attribute.reading.named());
    Ok(VocabPropertyDeclaration::builder()
        .value(VocabPropertyValue::Terms {
            terms: parts.try_mapped_ref(|part| vocab_term(name, part, reading))?,
            reading,
        })
        .build())
}

/// A `ListProperty` (Table 5.2.36-1), whose reading applies to each item.
fn list_property(attribute: &EditorAttribute, value: &MappedValue<'_>) -> Result<ListPropertyDeclaration<Written>, ConversionError> {
    let reading = attribute.reading;
    Ok(ListPropertyDeclaration::builder()
        .value(ListPropertyValue::new(
            attribute_value(value)?,
            ListConversion::named(reading.named(), reading.time(), geometry_target(attribute)),
            GeometryPolicy::default(),
        ))
        .value_type(reading.time().map(ValueType::from))
        .build())
}

/// A `JsonProperty` (Table 5.2.38-1).
fn json_property(attribute: &EditorAttribute, value: &MappedValue<'_>) -> Result<JsonPropertyDeclaration<Written>, ConversionError> {
    Ok(JsonPropertyDeclaration::builder()
        .value(JsonPropertyValue::new(
            attribute_value(value)?,
            JsonConversion::named(attribute.reading.named()),
        ))
        .build())
}

/// One vocab value read from `part`: text with no template syntax is a literal, held in the normal
/// form `reading` reads it in, as the loader holds it; any other text is a URI template.
fn vocab_term(name: &NameBuf, part: &TemplateSource, reading: Option<IdentifierReading>) -> Result<VocabTemplate<Written>, ConversionError> {
    let TemplateShape::Literal(text) = TemplateShape::of(part, TemplateNamespaces::Entities) else {
        return UriTemplate::classify(part, TemplateNamespaces::Entities)
            .map(VocabTemplate::Template)
            .map_err(|source| ConversionError::VocabTemplate {
                // The refusal outlives the tree the name is read from.
                attribute: name.clone(),
                source,
            });
    };
    let literal = match reading {
        None => VocabTerm::new(text).map_err(RefusalReason::VocabLiteral),
        Some(reading) => read_vocab_value(text, Some(reading)).map_err(|required| RefusalReason::VocabLiteralUnread { required }),
    };
    literal.map(VocabTemplate::Literal).map_err(|reason| ConversionError::VocabLiteral {
        // The refusal outlives the tree the name is read from.
        attribute: name.clone(),
        reason,
    })
}

/// The templates an attribute of `kind` written from templates is read from.
fn parts<'v, 'e>(name: &NameBuf, kind: NgsiLdAttributeKind, value: &'v MappedValue<'e>) -> Result<&'v Vec1<&'e TemplateSource>, ConversionError> {
    match value {
        MappedValue::Parts(parts) => Ok(parts),
        MappedValue::Members(_) => Err(ConversionError::AssembledKind {
            // The refusal outlives the tree the name is read from.
            attribute: name.clone(),
            kind,
        }),
    }
}

/// What a value read as a geometry is built as: the geometry type chosen, or the geometry's own.
fn geometry_target(attribute: &EditorAttribute) -> GeometryTarget {
    attribute.geometry.map_or(GeometryTarget::Preserve, GeometryTarget::Coerce)
}

/// The model a relationship targets, read from the text the user typed, or `None` when none is
/// typed.
fn target(attribute: &EditorAttribute) -> Result<Option<DataModel>, ConversionError> {
    attribute
        .target_entity
        .as_deref()
        .map(str::trim)
        .filter(|entity| !entity.is_empty())
        .map(|entity| {
            DataModel::from_str(entity).map_err(|source| ConversionError::TargetEntity {
                entity: entity.to_owned(),
                source,
            })
        })
        .transpose()
}
