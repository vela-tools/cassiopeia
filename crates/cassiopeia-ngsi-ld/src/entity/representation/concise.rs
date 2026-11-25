use crate::entity::{
    attribute::{
        geo_property::NgsiLdGeoProperty,
        json_property::NgsiLdJsonProperty,
        language_property::NgsiLdLanguageProperty,
        list_property::NgsiLdListProperty,
        list_relationship::NgsiLdListRelationship,
        property::NgsiLdProperty,
        relationship::NgsiLdRelationship,
        vocab_property::NgsiLdVocabProperty,
    },
    one_or_more::OneOrMore,
    representation::{
        DisplaySeq,
        qualifiers::{
            serialize_dataset_id,
            serialize_expires_at,
            serialize_instance_id,
            serialize_nested,
            serialize_object_type,
            serialize_observed_at,
            serialize_unit_code,
            serialize_value_type,
        },
    },
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use serde::{Serialize, Serializer, ser::SerializeMap};

/// The representation these serializers emit; every nested attribute is emitted the same way.
const MODE: NgsiLdRepresentation = NgsiLdRepresentation::Concise;

/// Serializes a Property in the concise representation, collapsing to the bare value when it carries
/// no metadata.
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_property<S: Serializer>(prop: &NgsiLdProperty, serializer: S) -> Result<S::Ok, S::Error> {
    // A `valueType` has no place in a bare value, so a value carrying one, declared or implied by a
    // time value, keeps the object form to stay lossless (clause 4.5.2.3).
    let has_metadata = prop.value_type.is_some()
        || prop.value.temporal_type().is_some()
        || prop.observed_at.is_some()
        || prop.expires_at.is_some()
        || prop.unit_code.is_some()
        || prop.dataset_id.is_some()
        || prop.instance_id.is_some()
        || !prop.attributes.is_empty();
    if !has_metadata {
        return prop.value.serialize(serializer);
    }

    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("value", &prop.value)?;
    serialize_value_type(&mut map, prop.value_type.as_ref(), prop.value.temporal_type())?;
    serialize_observed_at(&mut map, prop.observed_at.as_ref())?;
    serialize_expires_at(&mut map, prop.expires_at.as_ref())?;
    serialize_unit_code(&mut map, prop.unit_code.as_ref())?;
    serialize_dataset_id(&mut map, prop.dataset_id.as_ref())?;
    serialize_instance_id(&mut map, prop.instance_id.as_ref())?;
    serialize_nested(&mut map, &prop.attributes, MODE)?;
    map.end()
}

/// Serializes a Relationship in the concise representation, collapsing to the bare object URI when
/// it carries one object and no metadata. Several objects keep the object form, since a bare array
/// would read as the instances of a multi-attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_relationship<S: Serializer>(rel: &NgsiLdRelationship, serializer: S) -> Result<S::Ok, S::Error> {
    let has_metadata = rel.object.len() > 1
        || rel.object_type.is_some()
        || rel.observed_at.is_some()
        || rel.expires_at.is_some()
        || rel.dataset_id.is_some()
        || rel.instance_id.is_some()
        || !rel.attributes.is_empty();
    if !has_metadata {
        return serializer.collect_str(rel.object.first());
    }

    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("object", &OneOrMore(&rel.object))?;
    serialize_object_type(&mut map, rel.object_type.as_ref())?;
    serialize_observed_at(&mut map, rel.observed_at.as_ref())?;
    serialize_expires_at(&mut map, rel.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, rel.dataset_id.as_ref())?;
    serialize_instance_id(&mut map, rel.instance_id.as_ref())?;
    serialize_nested(&mut map, &rel.attributes, MODE)?;
    map.end()
}

/// Serializes a `GeoProperty` in the concise representation.
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_geo_property<S: Serializer>(geo: &NgsiLdGeoProperty, serializer: S) -> Result<S::Ok, S::Error> {
    if geo.value_type.is_none() && geo.observed_at.is_none() && geo.expires_at.is_none() && geo.dataset_id.is_none() && geo.instance_id.is_none() {
        return geo.value.serialize(serializer);
    }

    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("value", &geo.value)?;
    serialize_value_type(&mut map, geo.value_type.as_ref(), None)?;
    serialize_observed_at(&mut map, geo.observed_at.as_ref())?;
    serialize_expires_at(&mut map, geo.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, geo.dataset_id.as_ref())?;
    serialize_instance_id(&mut map, geo.instance_id.as_ref())?;
    map.end()
}

/// Serializes a `ListRelationship` in the concise representation.
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_list_relationship<S: Serializer>(rel: &NgsiLdListRelationship, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("objectList", &DisplaySeq(&rel.object_list))?;
    serialize_object_type(&mut map, rel.object_type.as_ref())?;
    serialize_observed_at(&mut map, rel.observed_at.as_ref())?;
    serialize_expires_at(&mut map, rel.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, rel.dataset_id.as_ref())?;
    serialize_nested(&mut map, &rel.attributes, MODE)?;
    map.end()
}

/// Serializes a `LanguageProperty` in the concise representation.
///
/// The `languageMap` member is written even when the attribute carries nothing else. Clause
/// 4.5.18.3 of ETSI GS CIM 009 v1.9.1 makes it mandatory, and a bare map would read as a plain
/// Property whose value is an object (clause 4.5.2.3).
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_language_property<S: Serializer>(prop: &NgsiLdLanguageProperty, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("languageMap", &prop.language_map)?;
    serialize_value_type(&mut map, prop.value_type.as_ref(), None)?;
    serialize_observed_at(&mut map, prop.observed_at.as_ref())?;
    serialize_expires_at(&mut map, prop.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, prop.dataset_id.as_ref())?;
    serialize_nested(&mut map, &prop.attributes, MODE)?;
    map.end()
}

/// Serializes a `VocabProperty` in the concise representation.
///
/// The `vocab` member is written even when the attribute carries nothing else. Clause 4.5.20.3 of
/// ETSI GS CIM 009 v1.9.1 makes it mandatory, and a bare string would read as a plain Property
/// whose value is text (clause 4.5.2.3).
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_vocab_property<S: Serializer>(prop: &NgsiLdVocabProperty, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("vocab", &OneOrMore(&prop.vocab))?;
    serialize_value_type(&mut map, prop.value_type.as_ref(), None)?;
    serialize_observed_at(&mut map, prop.observed_at.as_ref())?;
    serialize_expires_at(&mut map, prop.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, prop.dataset_id.as_ref())?;
    serialize_nested(&mut map, &prop.attributes, MODE)?;
    map.end()
}

/// Serializes a `ListProperty` in the concise representation.
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_list_property<S: Serializer>(prop: &NgsiLdListProperty, serializer: S) -> Result<S::Ok, S::Error> {
    if prop.value_type.is_none() && prop.observed_at.is_none() && prop.expires_at.is_none() && prop.dataset_id.is_none() && prop.attributes.is_empty() {
        return prop.has_value_list.serialize(serializer);
    }

    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("valueList", &prop.has_value_list)?;
    serialize_value_type(&mut map, prop.value_type.as_ref(), None)?;
    serialize_observed_at(&mut map, prop.observed_at.as_ref())?;
    serialize_expires_at(&mut map, prop.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, prop.dataset_id.as_ref())?;
    serialize_nested(&mut map, &prop.attributes, MODE)?;
    map.end()
}

/// Serializes a `JsonProperty` in the concise representation.
///
/// The `json` member is mandatory in the concise form too (ETSI GS CIM 009 v1.9.1 clause 4.5.24.3),
/// and only its presence marks the attribute as a `JsonProperty`: a bare object would read as a
/// Property's value, which JSON-LD expansion does interpret, stripping any null inside it (clause
/// 4.5.0). So the attribute never collapses to its payload, and the optional `type` is left out.
///
/// # Errors
/// Returns the serializer's error if serialization fails.
pub fn serialize_json_property<S: Serializer>(prop: &NgsiLdJsonProperty, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("json", &prop.has_json)?;
    serialize_value_type(&mut map, prop.value_type.as_ref(), None)?;
    serialize_observed_at(&mut map, prop.observed_at.as_ref())?;
    serialize_expires_at(&mut map, prop.expires_at.as_ref())?;
    serialize_dataset_id(&mut map, prop.dataset_id.as_ref())?;
    serialize_nested(&mut map, &prop.attributes, MODE)?;
    map.end()
}
