use crate::{attribute_content::AttributeContent, attribute_metadata::AttributeMetadata};
use cassiopeia_ngsi_ld::{
    entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, name::NameBuf, value_type::ValueType},
    value::types::Value,
};
use foldhash::fast::RandomState;
use getset::Getters;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::slice;
use vec1::Vec1;

/// A set of resolved sub-attributes, keyed by name in declaration order.
///
/// The keys are sub-attribute names a mapping declared (trusted configuration rather than
/// attacker-controlled input), and every attribute of every record builds and probes one of these,
/// so it hashes with `foldhash` rather than the standard library's `SipHash`.
pub type SubAttributes = IndexMap<NameBuf, SubAttributeInstances, RandomState>;

/// What one sub-attribute name resolved to: the one sub-attribute its declaration gave, or the
/// instances of a multi-attribute declared beneath an attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.5
/// and Table 5.2.5-1 note 1), in declaration order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SubAttributeInstances {
    /// The one sub-attribute a single declaration resolved to, boxed so the enum is no larger than a
    /// list of instances.
    Single(Box<SubAttribute>),
    /// The instances of a multi-attribute that resolved to something, at least one.
    Multiple(Vec1<SubAttribute>),
}

impl SubAttributeInstances {
    /// Every sub-attribute resolved, in declaration order.
    #[must_use]
    pub fn instances(&self) -> &[SubAttribute] {
        match self {
            SubAttributeInstances::Single(sub) => slice::from_ref(sub.as_ref()),
            SubAttributeInstances::Multiple(instances) => instances.as_slice(),
        }
    }
}

/// One sub-attribute resolved for an NGSI-LD attribute, carrying the kind it was declared as.
///
/// An attribute's sub-attributes are the serialization of a Property or any of its subclasses (ETSI
/// GS CIM 009 v1.9.1 clause 4.5.2.2), so a sub-attribute keeps its declared [`NgsiLdAttributeKind`]:
/// a nested `VocabProperty`, `ListProperty`, `LanguageProperty`, `GeoProperty`, or `JsonProperty` is
/// built as that kind rather than flattened to a plain Property. It carries its kind-shaped
/// [`AttributeContent`] and its own sub-attributes, nested to arbitrary depth.
///
/// The payload is the value the extraction stage resolved, exactly as it resolved it, the same type a
/// top-level attribute's value travels as: a `GeoProperty` sub-attribute arrives as the geometry its
/// own `geometry` policy produced, and a temporal one as the instant it read, so no later stage has to
/// parse either again.
///
/// Each instance of a multi-attribute sub-attribute is one `SubAttribute` of its own (see
/// [`SubAttributeInstances`]), so its own qualifiers and sub-attributes are one [`AttributeMetadata`]
/// rather than a [`MetadataStorage`](crate::metadata::MetadataStorage).
///
/// A sub-attribute may also be a Relationship or `ListRelationship` (a relationship carried by
/// another attribute, ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3): its `value` then holds the
/// object URI, or the array of object URIs, and `object_type` names the types of the target entities. For the
/// Property family `object_type` is `None`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Getters)]
#[getset(get = "pub")]
pub struct SubAttribute {
    /// The NGSI-LD attribute kind this sub-attribute was declared as.
    kind: NgsiLdAttributeKind,
    /// The kind-shaped content: a `GeoProperty`'s typed geometry, a `VocabProperty`'s vocabulary
    /// IRI, a `LanguageProperty`'s `languageMap` object, a `ListProperty`'s array, a plain Property's
    /// scalar, a `JsonProperty`'s raw JSON, a Relationship's object URN, a `ListRelationship`'s array
    /// of object URNs, and so on.
    value: AttributeContent,
    /// The target entity type of a Relationship/`ListRelationship` sub-attribute (its `objectType`,
    /// ETSI GS CIM 009 v1.9.1 clause 4.5.3); `None` for the Property family.
    object_type: Option<EntityTypes>,
    /// The datatype the declaration named for a Property-family sub-attribute's value (its
    /// `valueType`, ETSI GS CIM 009 v1.9.1 clause 4.5.2); `None` for a relationship, which has none.
    value_type: Option<ValueType>,
    /// This sub-attribute's own qualifiers, and its own sub-attributes, keyed by name and nested to
    /// arbitrary depth.
    metadata: AttributeMetadata,
}

impl SubAttribute {
    /// Builds a Property-family sub-attribute from its declared kind, resolved content, and own
    /// metadata. The target type is `None`, since only a relationship carries one.
    #[must_use]
    pub const fn new(kind: NgsiLdAttributeKind, value: AttributeContent, metadata: AttributeMetadata) -> SubAttribute {
        SubAttribute {
            kind,
            value,
            object_type: None,
            value_type: None,
            metadata,
        }
    }

    /// Carries the datatype the sub-attribute's declaration named for its value.
    #[must_use]
    pub fn with_value_type(self, value_type: Option<ValueType>) -> SubAttribute {
        SubAttribute { value_type, ..self }
    }

    /// Builds a relationship sub-attribute, carrying the target entity type its `objectType`
    /// serializes to (ETSI GS CIM 009 v1.9.1 clause 4.5.3).
    #[must_use]
    pub const fn new_relationship(kind: NgsiLdAttributeKind, value: Value, object_type: Option<EntityTypes>, metadata: AttributeMetadata) -> SubAttribute {
        SubAttribute {
            kind,
            value: AttributeContent::Value(value),
            object_type,
            value_type: None,
            metadata,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_content::AttributeContent,
        attribute_metadata::AttributeMetadata,
        qualifier_values::QualifierValues,
        sub_attribute::{SubAttribute, SubAttributeInstances, SubAttributes},
    };
    use cassiopeia_geometry::geometry::NgsiLdGeometry;
    use cassiopeia_ngsi_ld::{
        entity::{attribute::NgsiLdAttributeKind, name::NameBuf, value_type::ValueType},
        value::{json_payload::JsonPayload, types::Value},
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    #[test]
    fn a_sub_attribute_exposes_its_kind_value_and_nested_sub_attributes() {
        let inner = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!("2026-08-26T00:00:00Z")).unwrap()),
            AttributeMetadata::default(),
        );
        let mut subs = SubAttributes::default();
        subs.insert(name("accuracy"), SubAttributeInstances::Single(Box::new(inner)));
        let nested = AttributeMetadata::new(QualifierValues::default(), subs);
        let outer = SubAttribute::new(
            NgsiLdAttributeKind::VocabProperty,
            AttributeContent::Value(Value::try_from(json!("https://example.org/level/high")).unwrap()),
            nested,
        );

        assert_eq!(*outer.kind(), NgsiLdAttributeKind::VocabProperty);
        assert_eq!(
            outer.value(),
            &AttributeContent::Value(Value::try_from(json!("https://example.org/level/high")).unwrap())
        );
        assert_eq!(
            *outer
                .metadata()
                .sub_attributes()
                .get(&name("accuracy"))
                .expect("nested sub-attribute")
                .instances()[0]
                .kind(),
            NgsiLdAttributeKind::Property
        );
    }

    #[test]
    fn a_geo_property_sub_attribute_carries_its_geometry_typed() {
        let geometry = NgsiLdGeometry::Point {
            coordinates: [14.5, 46.05].into(),
        };
        let sub = SubAttribute::new(
            NgsiLdAttributeKind::GeoProperty,
            AttributeContent::Value(Value::Geospatial(Box::new(geometry.clone()))),
            AttributeMetadata::default(),
        );

        assert_eq!(sub.value(), &AttributeContent::Value(Value::Geospatial(Box::new(geometry))));
    }

    #[test]
    fn a_property_sub_attribute_has_no_object_type() {
        let sub = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(0.5).unwrap()),
            AttributeMetadata::default(),
        );

        assert_eq!(sub.object_type(), &None);
    }

    #[test]
    fn a_relationship_sub_attribute_carries_its_object_type() {
        let sub = SubAttribute::new_relationship(
            NgsiLdAttributeKind::Relationship,
            Value::try_from(json!("urn:ngsi-ld:Character:JackSparrow")).unwrap(),
            Some(name("Character").into()),
            AttributeMetadata::default(),
        );

        assert_eq!(*sub.kind(), NgsiLdAttributeKind::Relationship);
        assert_eq!(sub.object_type().as_ref().map(ToString::to_string).as_deref(), Some("Character"));
        assert_eq!(
            sub.value(),
            &AttributeContent::Value(Value::try_from(json!("urn:ngsi-ld:Character:JackSparrow")).unwrap())
        );
    }

    #[test]
    fn a_sub_attribute_round_trips_through_json() {
        let sub = SubAttribute::new(
            NgsiLdAttributeKind::ListProperty,
            AttributeContent::Value(Value::try_from(json!([1, 2, 3])).unwrap()),
            AttributeMetadata::default(),
        );
        let encoded = serde_json::to_string(&sub).expect("serializes");
        let decoded: SubAttribute = serde_json::from_str(&encoded).expect("deserializes");

        assert_eq!(sub, decoded);
    }

    #[test]
    fn a_json_property_sub_attribute_round_trips_through_json_keeping_its_nested_null() {
        let payload = JsonPayload::try_from(json!({"maybe": null})).unwrap();
        let sub = SubAttribute::new(NgsiLdAttributeKind::JsonProperty, AttributeContent::Json(payload), AttributeMetadata::default());
        let encoded = serde_json::to_string(&sub).expect("serializes");
        let decoded: SubAttribute = serde_json::from_str(&encoded).expect("deserializes");

        assert_eq!(sub, decoded);
    }

    #[test]
    fn a_geo_property_sub_attribute_round_trips_through_json_as_its_geometry() {
        let polygon = NgsiLdGeometry::Polygon {
            coordinates: vec![vec![[0.0, 0.0].into(), [0.0, 2.0].into(), [2.0, 2.0].into(), [0.0, 0.0].into()]],
        };
        let sub = SubAttribute::new(
            NgsiLdAttributeKind::GeoProperty,
            AttributeContent::Value(Value::Geospatial(Box::new(polygon))),
            AttributeMetadata::default(),
        );
        let encoded = serde_json::to_string(&sub).expect("serializes");
        let decoded: SubAttribute = serde_json::from_str(&encoded).expect("deserializes");

        assert_eq!(sub, decoded);
    }

    #[test]
    fn a_relationship_sub_attribute_round_trips_through_json() {
        let sub = SubAttribute::new_relationship(
            NgsiLdAttributeKind::ListRelationship,
            Value::try_from(json!(["urn:ngsi-ld:Person:1", "urn:ngsi-ld:Person:2"])).unwrap(),
            Some(name("Person").into()),
            AttributeMetadata::default(),
        );
        let encoded = serde_json::to_string(&sub).expect("serializes");
        let decoded: SubAttribute = serde_json::from_str(&encoded).expect("deserializes");

        assert_eq!(sub, decoded);
    }

    #[test]
    fn a_sub_attribute_carries_the_value_type_its_declaration_named_through_a_round_trip() {
        let value_type = ValueType::new("PostalAddress").unwrap();
        let sub = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!("Pariser Platz")).unwrap()),
            AttributeMetadata::default(),
        )
        .with_value_type(Some(value_type.clone()));
        let decoded: SubAttribute = serde_json::from_str(&serde_json::to_string(&sub).unwrap()).unwrap();

        assert_eq!(sub.value_type(), &Some(value_type));
        assert_eq!(decoded, sub);
    }

    #[test]
    fn a_sub_attribute_built_without_a_value_type_names_none() {
        let sub = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!(1)).unwrap()),
            AttributeMetadata::default(),
        );

        assert_eq!(sub.value_type(), &None);
    }
}
