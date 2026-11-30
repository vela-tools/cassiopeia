use crate::{
    attribute_reader::Partition,
    empty_literal::EmptyLiteral,
    geometry_reader::read_geometry,
    key_class::value_member,
    language_reader::read_language_map,
    qualifier_reader::{ReadMembers, read_members},
    reader::Reader,
    reading_reader::read_reading,
    relationship_reader::{read_object, read_object_list},
    template_text::TemplateRole,
    time_value_type::{holds_time, time_value_type},
    types_reader::read_types,
    value_reader::read_value,
    vocab_reader::read_vocab,
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_mapping::{
    conversion::{
        json_conversion::JsonConversion,
        list_conversion::ListConversion,
        property_conversion::PropertyConversion,
        reading_name::ReadingName,
        value_reading::IdentifierReading,
    },
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        coordinate_reading::CoordinateReading,
        geo_property_declaration::{GeoPropertyDeclaration, GeoPropertyValue},
        json_property_declaration::{JsonPropertyDeclaration, JsonPropertyValue},
        language_map_reading::LanguageMapReading,
        language_property_declaration::LanguagePropertyDeclaration,
        list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
        list_relationship_declaration::ListRelationshipDeclaration,
        property_declaration::{PropertyDeclaration, PropertyValue},
        relationship_declaration::RelationshipDeclaration,
        template_form::Written,
        vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
    },
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::{
    entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes},
    value::types::TemporalValueType,
};
use serde_json::{Map, Value as JsonValue};

/// What every declaration read besides its value member: the members and directives the builder
/// of its type takes.
struct Declared {
    /// The value member, as written.
    value: JsonValue,
    /// The path of the value member.
    value_path: DeclarationPath,
    /// The reading `as` names.
    reading: Option<ReadingName>,
    /// The time a time `valueType` names.
    time: Option<TemporalValueType>,
    /// The `geometry` directive, as written.
    geometry: Option<JsonValue>,
    /// The other members of the type, by key.
    members: Map<String, JsonValue>,
    /// The qualifiers, `valueType` and `unitCode`.
    read: ReadMembers,
    /// The sub-attributes.
    sub_attributes: SubAttributes<Written>,
}

/// Builds the declaration at `path` of the type `partition` sorted its keys for, holding only the
/// members that type's ETSI GS CIM 009 v1.9.1 table lists.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) naming the
/// member or directive that cannot load.
pub(crate) fn read_typed(reader: &Reader<'_>, path: &DeclarationPath, mut partition: Partition) -> Result<AttributeDeclaration<Written>> {
    let read = read_members(reader, path, &mut partition)?;
    let kind = partition.kind;
    let reading = partition
        .reading
        .take()
        .map(|reading| read_reading(reader, &path.key("as"), reading, kind))
        .transpose()?;
    let time = read.value_type.as_ref().and_then(time_value_type);
    if reading.is_some() && time.is_some() {
        return Err(reader.refuse(&path.key("as"), RefusalReason::ReadingWithTimeValueType));
    }
    if let Some(time) = time.filter(|_| !holds_time(kind)) {
        return Err(reader.refuse(&path.key("valueType"), RefusalReason::TimeValueTypeNotHeld { time, kind }));
    }
    let declared = Declared {
        value: partition.value,
        value_path: path.key(value_member(kind)),
        reading,
        time,
        geometry: partition.geometry,
        members: partition.members,
        read,
        sub_attributes: partition.sub_attributes,
    };
    match kind {
        NgsiLdAttributeKind::Property => property(reader, path, declared),
        NgsiLdAttributeKind::GeoProperty => geo_property(reader, path, declared),
        NgsiLdAttributeKind::LanguageProperty => language_property(reader, declared),
        NgsiLdAttributeKind::VocabProperty => vocab_property(reader, declared),
        NgsiLdAttributeKind::ListProperty => list_property(reader, path, declared),
        NgsiLdAttributeKind::JsonProperty => json_property(reader, declared),
        NgsiLdAttributeKind::Relationship => relationship(reader, path, declared),
        NgsiLdAttributeKind::ListRelationship => list_relationship(reader, path, declared),
    }
}

/// A `Property` (Table 5.2.5-1).
fn property(reader: &Reader<'_>, path: &DeclarationPath, declared: Declared) -> Result<AttributeDeclaration<Written>> {
    let (target, policy) = value_geometry(reader, path, declared.geometry, declared.reading)?;
    Ok(AttributeDeclaration::Property(
        PropertyDeclaration::builder()
            .value(PropertyValue::new(
                read_value(reader, &declared.value_path, declared.value, TemplateRole::Member, EmptyLiteral::Refused)?,
                PropertyConversion::named(declared.reading, declared.time, target),
                policy,
            ))
            .value_type(declared.read.value_type)
            .unit_code(declared.read.unit_code)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `GeoProperty` (Table 5.2.7-1), whose coordinates rendered from templates are read as numbers.
fn geo_property(reader: &Reader<'_>, path: &DeclarationPath, declared: Declared) -> Result<AttributeDeclaration<Written>> {
    let (target, policy) = match declared.geometry {
        Some(geometry) => read_geometry(reader, &path.key("geometry"), geometry)?,
        None => (GeometryTarget::Preserve, GeometryPolicy::default()),
    };
    Ok(AttributeDeclaration::GeoProperty(
        GeoPropertyDeclaration::builder()
            .value(GeoPropertyValue::new(
                read_value(reader, &declared.value_path, declared.value, TemplateRole::Member, EmptyLiteral::Refused)?,
                target,
                policy,
                CoordinateReading::FromText,
            ))
            .value_type(declared.read.value_type)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `LanguageProperty` (Table 5.2.32-1).
fn language_property(reader: &Reader<'_>, declared: Declared) -> Result<AttributeDeclaration<Written>> {
    Ok(AttributeDeclaration::LanguageProperty(
        LanguagePropertyDeclaration::builder()
            .value(read_language_map(reader, &declared.value_path, declared.value)?)
            .reading(LanguageMapReading::Localized)
            .value_type(declared.read.value_type)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `VocabProperty` (Table 5.2.35-1).
fn vocab_property(reader: &Reader<'_>, declared: Declared) -> Result<AttributeDeclaration<Written>> {
    let reading = IdentifierReading::named(declared.reading);
    Ok(AttributeDeclaration::VocabProperty(
        VocabPropertyDeclaration::builder()
            .value(VocabPropertyValue::Terms {
                terms: read_vocab(reader, &declared.value_path, declared.value, reading)?,
                reading,
            })
            .value_type(declared.read.value_type)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `ListProperty` (Table 5.2.36-1), whose reading applies to each item.
fn list_property(reader: &Reader<'_>, path: &DeclarationPath, declared: Declared) -> Result<AttributeDeclaration<Written>> {
    let (target, policy) = value_geometry(reader, path, declared.geometry, declared.reading)?;
    Ok(AttributeDeclaration::ListProperty(
        ListPropertyDeclaration::builder()
            .value(ListPropertyValue::new(
                read_value(reader, &declared.value_path, declared.value, TemplateRole::Member, EmptyLiteral::Refused)?,
                ListConversion::named(declared.reading, declared.time, target),
                policy,
            ))
            .value_type(declared.read.value_type)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `JsonProperty` (Table 5.2.38-1), which decodes JSON text unless it reads another way.
fn json_property(reader: &Reader<'_>, declared: Declared) -> Result<AttributeDeclaration<Written>> {
    Ok(AttributeDeclaration::JsonProperty(
        JsonPropertyDeclaration::builder()
            .value(JsonPropertyValue::new(
                read_value(reader, &declared.value_path, declared.value, TemplateRole::Member, EmptyLiteral::Kept)?,
                JsonConversion::named(declared.reading),
            ))
            .value_type(declared.read.value_type)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `Relationship` (Table 5.2.6-1).
fn relationship(reader: &Reader<'_>, path: &DeclarationPath, mut declared: Declared) -> Result<AttributeDeclaration<Written>> {
    Ok(AttributeDeclaration::Relationship(
        RelationshipDeclaration::builder()
            .object(read_object(reader, &declared.value_path, declared.value)?)
            .object_type(object_type(reader, path, &mut declared.members)?)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// A `ListRelationship` (Table 5.2.37-1).
fn list_relationship(reader: &Reader<'_>, path: &DeclarationPath, mut declared: Declared) -> Result<AttributeDeclaration<Written>> {
    Ok(AttributeDeclaration::ListRelationship(
        ListRelationshipDeclaration::builder()
            .object_list(read_object_list(reader, &declared.value_path, declared.value)?)
            .object_type(object_type(reader, path, &mut declared.members)?)
            .qualifiers(declared.read.qualifiers)
            .sub_attributes(declared.sub_attributes)
            .build(),
    ))
}

/// What a `Property` or a `ListProperty` builds a geometry its reading reads as: the `geometry`
/// directive's type and policy, which only the geometry reading takes, or the geometry as read.
fn value_geometry(
    reader: &Reader<'_>,
    path: &DeclarationPath,
    geometry: Option<JsonValue>,
    reading: Option<ReadingName>,
) -> Result<(GeometryTarget, GeometryPolicy)> {
    match geometry {
        None => Ok((GeometryTarget::Preserve, GeometryPolicy::default())),
        Some(geometry) if reading == Some(ReadingName::Geometry) => read_geometry(reader, &path.key("geometry"), geometry),
        Some(_) => Err(reader.refuse(&path.key("geometry"), RefusalReason::GeometryWithoutGeometryReading)),
    }
}

/// The `objectType` of the relationship at `path`, when it declares one.
fn object_type(reader: &Reader<'_>, path: &DeclarationPath, members: &mut Map<String, JsonValue>) -> Result<Option<EntityTypes>> {
    members
        .shift_remove("objectType")
        .map(|value| read_types(reader, &path.key("objectType"), value))
        .transpose()
}
