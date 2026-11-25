use crate::metadata::MetadataSummary;
use cassiopeia_geometry::geometry::NgsiLdGeometry;
use cassiopeia_ir::attribute_content::AttributeContent;
use cassiopeia_ngsi_ld::{
    entity::{
        attribute::{
            NgsiLdAttribute,
            NgsiLdAttributeKind,
            NgsiLdAttributeWrapper,
            geo_property::NgsiLdGeoProperty,
            json_property::NgsiLdJsonProperty,
            language_property::{LanguageMap, NgsiLdLanguageProperty},
            list_property::NgsiLdListProperty,
            list_relationship::NgsiLdListRelationship,
            property::NgsiLdProperty,
            relationship::NgsiLdRelationship,
            vocab_property::NgsiLdVocabProperty,
            vocab_term::VocabTerm,
        },
        entity_types::EntityTypes,
        ngsi_ld_uri::NgsiLdUri,
    },
    value::{json_payload::JsonPayload, types::Value},
};
use vec1::Vec1;

/// Builds a Property carrying the value and every qualifier its metadata declared.
#[must_use]
pub fn build_property(value: Value, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    let property = NgsiLdProperty::builder()
        .value(value)
        .value_type(meta.value_type)
        .observed_at(meta.observed_at)
        .expires_at(meta.expires_at)
        .unit_code(meta.unit_code)
        .dataset_id(meta.dataset_id)
        .attributes(meta.custom_attributes)
        .build();

    NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(property))
}

/// Builds a Relationship pointing at the entities `objects` names.
#[must_use]
pub fn build_relationship(objects: Vec1<NgsiLdUri>, object_type: Option<EntityTypes>, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    NgsiLdAttributeWrapper::single(relationship_instance(objects, object_type, meta))
}

/// One Relationship instance pointing at the entities `objects` names, carrying every qualifier its metadata
/// declared: the single instance of a plain Relationship, or one instance of a multi-attribute
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
#[must_use]
pub(crate) fn relationship_instance(objects: Vec1<NgsiLdUri>, object_type: Option<EntityTypes>, meta: MetadataSummary) -> NgsiLdAttribute {
    NgsiLdAttribute::Relationship(
        NgsiLdRelationship::builder()
            .object(objects)
            .object_type(object_type)
            .observed_at(meta.observed_at)
            .expires_at(meta.expires_at)
            .dataset_id(meta.dataset_id)
            .attributes(meta.custom_attributes)
            .build(),
    )
}

/// Builds a `GeoProperty` around one of the six geometry types ETSI GS CIM 009 v1.9.1 clause 4.7
/// admits.
///
/// A `GeoProperty` carries no nested attributes, so custom metadata is dropped.
///
/// The geometry is the one the extraction stage typed, already converted and normalised under the
/// declaration's own `geometry` policy, with any refusal already recorded there. It is taken exactly
/// as it is: parsing or normalising it again here would rewind the rings a `winding: keep` policy
/// left alone, and taking a typed geometry rather than a value means a `GeoProperty` can never be
/// built around something that is not one.
#[must_use]
pub fn build_geo_property(geometry: NgsiLdGeometry, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    let geo = NgsiLdGeoProperty::builder()
        .value(geometry)
        .value_type(meta.value_type)
        .observed_at(meta.observed_at)
        .expires_at(meta.expires_at)
        .dataset_id(meta.dataset_id)
        .build();

    NgsiLdAttributeWrapper::single(NgsiLdAttribute::GeoProperty(geo))
}

/// Builds a `LanguageProperty` around the `languageMap` extraction typed (ETSI GS CIM 009 v1.9.1
/// clause 4.5.18).
///
/// Extraction refuses, and records, a value that is no map of text keyed by language tag, so the map
/// is taken exactly as it is.
#[must_use]
pub fn build_language_property(language_map: LanguageMap, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    let property = NgsiLdLanguageProperty::builder()
        .language_map(language_map)
        .value_type(meta.value_type)
        .observed_at(meta.observed_at)
        .expires_at(meta.expires_at)
        .dataset_id(meta.dataset_id)
        .attributes(meta.custom_attributes)
        .build();

    NgsiLdAttributeWrapper::single(NgsiLdAttribute::LanguageProperty(property))
}

/// Builds a `VocabProperty` around the vocabulary values extraction typed (ETSI GS CIM 009 v1.9.1
/// clause 4.5.20).
///
/// Extraction refuses, and records, a value that is no vocabulary value, so each is taken exactly
/// as it is.
#[must_use]
pub fn build_vocab_property(vocab: Vec1<VocabTerm>, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    let property = NgsiLdVocabProperty::builder()
        .vocab(vocab)
        .value_type(meta.value_type)
        .observed_at(meta.observed_at)
        .expires_at(meta.expires_at)
        .dataset_id(meta.dataset_id)
        .attributes(meta.custom_attributes)
        .build();

    NgsiLdAttributeWrapper::single(NgsiLdAttribute::VocabProperty(property))
}

/// Builds a `ListProperty`, splitting an array value into its list and wrapping a scalar as a
/// single-element list.
#[must_use]
pub fn build_list_property(value: Value, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    let has_value_list = match value {
        Value::Array(values) => values,
        Value::Boolean(_) | Value::Number(_) | Value::String(_) | Value::Temporal(_) | Value::Geospatial(_) | Value::Object(_) => vec![value],
    };

    let property = NgsiLdListProperty::builder()
        .has_value_list(has_value_list)
        .value_type(meta.value_type)
        .observed_at(meta.observed_at)
        .expires_at(meta.expires_at)
        .dataset_id(meta.dataset_id)
        .attributes(meta.custom_attributes)
        .build();

    NgsiLdAttributeWrapper::single(NgsiLdAttribute::ListProperty(property))
}

/// Builds a `JsonProperty` carrying its raw JSON verbatim.
#[must_use]
pub fn build_json_property(payload: JsonPayload, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    let property = NgsiLdJsonProperty::builder()
        .has_json(payload)
        .value_type(meta.value_type)
        .observed_at(meta.observed_at)
        .expires_at(meta.expires_at)
        .dataset_id(meta.dataset_id)
        .attributes(meta.custom_attributes)
        .build();

    NgsiLdAttributeWrapper::single(NgsiLdAttribute::JsonProperty(property))
}

/// Builds a `ListRelationship` pointing at every object URI, carrying its shared qualifiers and any
/// sub-attributes qualifying the list as a whole (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).
#[must_use]
pub fn build_list_relationship(objects: Vec<NgsiLdUri>, object_type: Option<EntityTypes>, meta: MetadataSummary) -> NgsiLdAttributeWrapper {
    NgsiLdAttributeWrapper::single(list_relationship_instance(objects, object_type, meta))
}

/// One `ListRelationship` instance pointing at every object URI, carrying every qualifier its
/// metadata declared: the single instance of a plain `ListRelationship`, or one instance of a
/// multi-attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.5, EXAMPLE 19).
#[must_use]
pub(crate) fn list_relationship_instance(objects: Vec<NgsiLdUri>, object_type: Option<EntityTypes>, meta: MetadataSummary) -> NgsiLdAttribute {
    NgsiLdAttribute::ListRelationship(
        NgsiLdListRelationship::builder()
            .object_list(objects)
            .object_type(object_type)
            .observed_at(meta.observed_at)
            .expires_at(meta.expires_at)
            .dataset_id(meta.dataset_id)
            .attributes(meta.custom_attributes)
            .build(),
    )
}

/// Builds one sub-attribute from the NGSI-LD kind it was declared as, its content, its target type
/// (for a relationship), and its own metadata.
///
/// A sub-attribute is the serialization of a Property or any of its subclasses, and of a Relationship
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3), so every kind is dispatched to its own builder
/// and keeps the kind it declared rather than being flattened. Extraction types the content of a
/// `JsonProperty`, a `VocabProperty`, and a `LanguageProperty` as that kind, refusing and recording
/// a value the kind cannot hold, and those kinds are built only from that typed content. A builder
/// that rejects its content (a `Relationship` whose value is no URI and no list of URIs, an empty
/// `ListRelationship`, or content typed for another kind) yields `None`, dropping the sub-attribute
/// rather than emitting it malformed. A `GeoProperty` is built only around a geometry the extraction
/// stage already typed under its own `geometry` policy; nothing is parsed here. `object_type` is
/// consulted only by the two relationship kinds.
#[must_use]
pub fn build_sub_attribute(
    kind: NgsiLdAttributeKind,
    content: AttributeContent,
    object_type: Option<EntityTypes>,
    meta: MetadataSummary,
) -> Option<NgsiLdAttributeWrapper> {
    let value = match content {
        AttributeContent::Value(value) => value,
        AttributeContent::Json(payload) => return matches!(kind, NgsiLdAttributeKind::JsonProperty).then(|| build_json_property(payload, meta)),
        AttributeContent::Vocab(vocab) => return matches!(kind, NgsiLdAttributeKind::VocabProperty).then(|| build_vocab_property(vocab, meta)),
        AttributeContent::Language(map) => return matches!(kind, NgsiLdAttributeKind::LanguageProperty).then(|| build_language_property(map, meta)),
    };
    match kind {
        NgsiLdAttributeKind::Property => Some(build_property(value, meta)),
        NgsiLdAttributeKind::GeoProperty => value.into_geometry().map(|geometry| build_geo_property(geometry, meta)),
        NgsiLdAttributeKind::ListProperty => Some(build_list_property(value, meta)),
        // Built from their typed content above, never from a Value.
        NgsiLdAttributeKind::JsonProperty | NgsiLdAttributeKind::VocabProperty | NgsiLdAttributeKind::LanguageProperty => None,
        NgsiLdAttributeKind::Relationship => {
            // A relationship sub-attribute's value is its object URI, or the list of its object URIs;
            // a value that is neither is dropped rather than emitted malformed.
            let objects = match &value {
                Value::Array(items) => Vec1::try_from_vec(items.iter().filter_map(|item| item.as_str()?.parse::<NgsiLdUri>().ok()).collect()).ok()?,
                text @ Value::String(_) => Vec1::new(text.as_str()?.parse::<NgsiLdUri>().ok()?),
                Value::Boolean(_) | Value::Number(_) | Value::Temporal(_) | Value::Geospatial(_) | Value::Object(_) => return None,
            };
            Some(build_relationship(objects, object_type, meta))
        }
        NgsiLdAttributeKind::ListRelationship => {
            let Value::Array(items) = value else {
                return None;
            };
            let objects: Vec<NgsiLdUri> = items.iter().filter_map(|item| item.as_str()?.parse::<NgsiLdUri>().ok()).collect();
            if objects.is_empty() {
                return None;
            }
            Some(build_list_relationship(objects, object_type, meta))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_builder::{
            build_geo_property,
            build_language_property,
            build_list_property,
            build_property,
            build_relationship,
            build_sub_attribute,
            build_vocab_property,
        },
        metadata::MetadataSummary,
    };
    use cassiopeia_geometry::geometry::NgsiLdGeometry;
    use cassiopeia_ir::attribute_content::AttributeContent;
    use cassiopeia_ngsi_ld::{
        entity::{
            attribute::{
                NgsiLdAttribute,
                NgsiLdAttributeKind,
                NgsiLdAttributeWrapper,
                language_key::LanguageKey,
                language_property::LanguageMap,
                localized_text::LocalizedText,
                property::NgsiLdProperty,
                vocab_term::VocabTerm,
            },
            entity_types::EntityTypes,
            name::NameBuf,
            ngsi_ld_uri::NgsiLdUri,
            value_type::ValueType,
        },
        value::{
            json_payload::JsonPayload,
            types::{Number, Value},
        },
    };
    use chrono::{DateTime, TimeZone, Utc};
    use indexmap::IndexMap;
    use iri_rs::IriBuf;

    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn empty_meta() -> MetadataSummary {
        MetadataSummary {
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            custom_attributes: IndexMap::default(),
            value_type: None,
        }
    }

    fn expiring_meta(expires_at: DateTime<Utc>) -> MetadataSummary {
        MetadataSummary {
            expires_at: Some(expires_at),
            ..empty_meta()
        }
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    #[test]
    fn a_property_and_a_relationship_carry_their_expires_at_qualifier() {
        let expires_at = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();

        let NgsiLdAttributeWrapper::Single(property) = build_property(Value::try_from(json!("ok")).unwrap(), expiring_meta(expires_at)) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = property.as_ref() else {
            panic!("expected a property");
        };
        assert_eq!(property.expires_at, Some(expires_at));

        let object = "urn:ngsi-ld:Vehicle:car123".parse::<NgsiLdUri>().unwrap();
        let NgsiLdAttributeWrapper::Single(relationship) = build_relationship(vec1::Vec1::new(object), None, expiring_meta(expires_at)) else {
            panic!("expected a single relationship");
        };
        let NgsiLdAttribute::Relationship(relationship) = relationship.as_ref() else {
            panic!("expected a relationship");
        };
        assert_eq!(relationship.expires_at, Some(expires_at));
    }

    #[test]
    fn a_geo_property_carries_its_expires_at_qualifier() {
        let expires_at = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();

        let NgsiLdAttributeWrapper::Single(attr) = build_geo_property(clockwise_square(), expiring_meta(expires_at)) else {
            panic!("expected a single geo property");
        };
        let NgsiLdAttribute::GeoProperty(geo) = attr.as_ref() else {
            panic!("expected a geo property");
        };
        assert_eq!(geo.expires_at, Some(expires_at));
    }

    #[test]
    fn a_language_property_carries_the_language_map_it_was_built_around() {
        let mut map = LanguageMap::default();
        map.insert(LanguageKey::new("en").unwrap(), LocalizedText::from("hello".to_owned()));

        let NgsiLdAttributeWrapper::Single(attr) = build_language_property(map.clone(), empty_meta()) else {
            panic!("expected a single language property");
        };
        let NgsiLdAttribute::LanguageProperty(property) = attr.as_ref() else {
            panic!("expected a language property");
        };
        assert_eq!(property.language_map, map);
    }

    /// A polygon whose exterior ring is wound clockwise, against RFC 7946 clause 3.1.6's right-hand
    /// rule, as a `winding: keep` policy leaves it.
    fn clockwise_square() -> NgsiLdGeometry {
        NgsiLdGeometry::Polygon {
            coordinates: vec![vec![
                [0.0, 0.0].into(),
                [0.0, 2.0].into(),
                [2.0, 2.0].into(),
                [2.0, 0.0].into(),
                [0.0, 0.0].into(),
            ]],
        }
    }

    /// The geometry a built `GeoProperty` carries.
    fn geometry_of(wrapper: NgsiLdAttributeWrapper) -> NgsiLdGeometry {
        let NgsiLdAttributeWrapper::Single(attr) = wrapper else {
            panic!("expected a single geo property");
        };
        let NgsiLdAttribute::GeoProperty(geo) = *attr else {
            panic!("expected a geo property");
        };
        geo.value
    }

    #[test]
    fn a_geo_property_takes_its_typed_geometry_exactly_as_it_is() {
        assert_eq!(geometry_of(build_geo_property(clockwise_square(), empty_meta())), clockwise_square());
    }

    #[test]
    fn a_geo_property_sub_attribute_keeps_the_geometry_extraction_typed_it_as() {
        let wrapper = build_sub_attribute(
            NgsiLdAttributeKind::GeoProperty,
            AttributeContent::Value(Value::Geospatial(Box::new(clockwise_square()))),
            None,
            empty_meta(),
        )
        .expect("geo property built");

        assert_eq!(geometry_of(wrapper), clockwise_square());
    }

    #[test]
    fn a_geo_property_sub_attribute_whose_value_is_no_typed_geometry_is_dropped() {
        // Extraction types every geometry a GeoProperty carries, so a value that reaches the builder
        // untyped (GeoJSON text or a GeoJSON-shaped object included) is never parsed into one here.
        for value in [
            Value::String("not a geometry".into()),
            Value::String(r#"{"type":"Point","coordinates":[1.5,2.5]}"#.into()),
            Value::try_from(json!({"type": "Point", "coordinates": [1.5, 2.5]})).unwrap(),
        ] {
            assert!(
                build_sub_attribute(NgsiLdAttributeKind::GeoProperty, AttributeContent::Value(value.clone()), None, empty_meta()).is_none(),
                "{value:?}"
            );
        }
    }

    #[test]
    fn a_vocab_property_carries_the_iri_it_was_built_around() {
        let iri = IriBuf::new("https://example.org/level/high".to_owned()).unwrap();

        let NgsiLdAttributeWrapper::Single(attr) = build_vocab_property(vec1::Vec1::new(VocabTerm::from(iri.clone())), empty_meta()) else {
            panic!("expected a single vocab property");
        };
        let NgsiLdAttribute::VocabProperty(property) = attr.as_ref() else {
            panic!("expected a vocab property");
        };
        assert_eq!(property.vocab.first().as_str(), iri.as_str());
    }

    #[test]
    fn a_list_property_wraps_a_scalar_as_a_single_element_list() {
        let NgsiLdAttributeWrapper::Single(attr) = build_list_property(Value::Number(Number::Integer(7)), empty_meta()) else {
            panic!("expected a single list property");
        };
        let NgsiLdAttribute::ListProperty(property) = attr.as_ref() else {
            panic!("expected a list property");
        };
        assert_eq!(property.has_value_list.len(), 1);
    }

    #[test]
    fn a_relationship_sub_attribute_carries_its_object_and_object_type() {
        let wrapper = build_sub_attribute(
            NgsiLdAttributeKind::Relationship,
            AttributeContent::Value(Value::String("urn:ngsi-ld:Character:JackSparrow".into())),
            Some(name("Character").into()),
            empty_meta(),
        )
        .expect("relationship built");

        let NgsiLdAttributeWrapper::Single(attr) = wrapper else {
            panic!("expected a single relationship");
        };
        let NgsiLdAttribute::Relationship(relationship) = attr.as_ref() else {
            panic!("expected a relationship");
        };
        assert_eq!(relationship.object.first().to_string(), "urn:ngsi-ld:Character:JackSparrow");
        assert_eq!(relationship.object_type, Some(EntityTypes::from(name("Character"))));
    }

    #[test]
    fn a_relationship_sub_attribute_rejects_a_non_urn_value() {
        assert!(
            build_sub_attribute(
                NgsiLdAttributeKind::Relationship,
                AttributeContent::Value(Value::String("not a urn".into())),
                None,
                empty_meta()
            )
            .is_none()
        );
    }

    #[test]
    fn a_list_relationship_sub_attribute_carries_objects_object_type_and_attributes() {
        let mut custom = IndexMap::default();
        custom.insert(
            name("dataProvider"),
            Box::new(NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(Value::String(
                "acme".into(),
            ))))),
        );
        let meta = MetadataSummary {
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            custom_attributes: custom,
            value_type: None,
        };

        let wrapper = build_sub_attribute(
            NgsiLdAttributeKind::ListRelationship,
            AttributeContent::Value(Value::Array(vec![
                Value::String("urn:ngsi-ld:Person:1".into()),
                Value::String("urn:ngsi-ld:Person:2".into()),
            ])),
            Some(name("Person").into()),
            meta,
        )
        .expect("list relationship built");

        let NgsiLdAttributeWrapper::Single(attr) = wrapper else {
            panic!("expected a single list relationship");
        };
        let NgsiLdAttribute::ListRelationship(list) = attr.as_ref() else {
            panic!("expected a list relationship");
        };
        assert_eq!(list.object_list.len(), 2);
        assert_eq!(list.object_type, Some(EntityTypes::from(name("Person"))));
        assert!(list.attributes.contains_key(&name("dataProvider")));
    }

    #[test]
    fn an_empty_list_relationship_sub_attribute_is_dropped() {
        assert!(
            build_sub_attribute(
                NgsiLdAttributeKind::ListRelationship,
                AttributeContent::Value(Value::Array(vec![])),
                Some(name("Person").into()),
                empty_meta()
            )
            .is_none()
        );
    }

    #[test]
    fn a_json_property_sub_attribute_carries_its_raw_json_with_a_nested_null() {
        let payload = JsonPayload::try_from(json!({"maybe": null})).unwrap();
        let wrapper =
            build_sub_attribute(NgsiLdAttributeKind::JsonProperty, AttributeContent::Json(payload.clone()), None, empty_meta()).expect("json property built");

        let NgsiLdAttributeWrapper::Single(attr) = wrapper else {
            panic!("expected a single json property");
        };
        let NgsiLdAttribute::JsonProperty(property) = attr.as_ref() else {
            panic!("expected a json property");
        };
        assert_eq!(property.has_json, payload);
    }

    #[test]
    fn a_json_property_sub_attribute_whose_content_is_a_value_is_dropped() {
        assert!(
            build_sub_attribute(
                NgsiLdAttributeKind::JsonProperty,
                AttributeContent::Value(Value::Boolean(true)),
                None,
                empty_meta()
            )
            .is_none()
        );
    }

    #[test]
    fn a_property_sub_attribute_whose_content_is_raw_json_is_dropped() {
        let payload = JsonPayload::try_from(json!({"a": 1})).unwrap();

        assert!(build_sub_attribute(NgsiLdAttributeKind::Property, AttributeContent::Json(payload), None, empty_meta()).is_none());
    }

    #[test]
    fn vocab_and_language_sub_attributes_are_built_from_their_typed_content() {
        let iri = IriBuf::new("https://example.org/level/high".to_owned()).unwrap();
        let mut map = LanguageMap::default();
        map.insert(LanguageKey::new("en").unwrap(), LocalizedText::from("hello".to_owned()));

        let vocab = build_sub_attribute(
            NgsiLdAttributeKind::VocabProperty,
            AttributeContent::Vocab(vec1::Vec1::new(VocabTerm::from(iri))),
            None,
            empty_meta(),
        )
        .expect("vocab built");
        let language = build_sub_attribute(NgsiLdAttributeKind::LanguageProperty, AttributeContent::Language(map), None, empty_meta()).expect("language built");

        assert!(matches!(vocab, NgsiLdAttributeWrapper::Single(attr) if matches!(*attr, NgsiLdAttribute::VocabProperty(_))));
        assert!(matches!(language, NgsiLdAttributeWrapper::Single(attr) if matches!(*attr, NgsiLdAttribute::LanguageProperty(_))));
    }

    #[test]
    fn a_vocab_or_language_sub_attribute_whose_content_is_a_value_is_dropped() {
        for kind in [NgsiLdAttributeKind::VocabProperty, NgsiLdAttributeKind::LanguageProperty] {
            assert!(build_sub_attribute(kind, AttributeContent::Value(Value::String("https://example.org/x".into())), None, empty_meta()).is_none());
        }
    }

    #[test]
    fn typed_content_under_another_kind_is_dropped() {
        let iri = IriBuf::new("https://example.org/level/high".to_owned()).unwrap();

        assert!(
            build_sub_attribute(
                NgsiLdAttributeKind::Property,
                AttributeContent::Vocab(vec1::Vec1::new(VocabTerm::from(iri.clone()))),
                None,
                empty_meta()
            )
            .is_none()
        );
        assert!(
            build_sub_attribute(
                NgsiLdAttributeKind::LanguageProperty,
                AttributeContent::Vocab(vec1::Vec1::new(VocabTerm::from(iri))),
                None,
                empty_meta()
            )
            .is_none()
        );
    }

    #[test]
    fn every_property_kind_writes_the_value_type_its_metadata_carries() {
        let declared = ValueType::new("Thing").unwrap();
        let meta = || empty_meta().with_value_type(Some(declared.clone()));

        let NgsiLdAttributeWrapper::Single(property) = build_property(Value::String("a".into()), meta()) else {
            panic!("expected a single property");
        };
        let NgsiLdAttribute::Property(property) = *property else {
            panic!("expected a property");
        };
        assert_eq!(property.value_type.as_ref(), Some(&declared));

        let NgsiLdAttributeWrapper::Single(list) = build_list_property(Value::String("a".into()), meta()) else {
            panic!("expected a single list property");
        };
        let NgsiLdAttribute::ListProperty(list) = *list else {
            panic!("expected a list property");
        };
        assert_eq!(list.value_type.as_ref(), Some(&declared));

        let NgsiLdAttributeWrapper::Single(vocab) = build_vocab_property(
            vec1::Vec1::new(VocabTerm::from(IriBuf::new("https://example.org/x".to_owned()).unwrap())),
            meta(),
        ) else {
            panic!("expected a single vocab property");
        };
        let NgsiLdAttribute::VocabProperty(vocab) = *vocab else {
            panic!("expected a vocab property");
        };
        assert_eq!(vocab.value_type.as_ref(), Some(&declared));
    }
}
