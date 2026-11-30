use crate::{
    data_models::DataModels,
    entity::{
        NgsiLdEntity,
        attribute::{
            Attributes,
            NgsiLdAttribute,
            NgsiLdAttributeWrapper,
            geo_property::NgsiLdGeoProperty,
            json_property::NgsiLdJsonProperty,
            language_key::LanguageKey,
            language_property::NgsiLdLanguageProperty,
            list_property::NgsiLdListProperty,
            list_relationship::NgsiLdListRelationship,
            localized_text::LocalizedText,
            property::NgsiLdProperty,
            relationship::NgsiLdRelationship,
            vocab_property::NgsiLdVocabProperty,
            vocab_term::VocabTerm,
        },
        context::{NgsiLdContext, NgsiLdContextEntry},
        dataset_id::DatasetId,
        name::NameBuf,
        ngsi_ld_uri::NgsiLdUri,
        representation::{JsonLayout, NgsiLdSerializable},
        scope::{NgsiLdScope, ScopeBuf},
        value_type::ValueType,
    },
    qualified_data_model::QualifiedDataModel,
    typing::Typing,
    typings::Typings,
    value::{
        json_payload::JsonPayload,
        null_in_json::NullInJson,
        types::{TemporalValue, Value},
    },
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use cassiopeia_geometry::geometry::NgsiLdGeometry;
use chrono::{Duration, TimeZone, Utc};
use compact_str::CompactString;
use indexmap::IndexMap;
use pretty_assertions::assert_eq;
use serde_json::{Number, Value as JsonValue, json};
use std::{str::FromStr, sync::Arc};
use url::Url;
use vec1::{Vec1, vec1};

/// A single-remote-URL `@context` built from a string literal.
fn url_ctx(s: &str) -> NgsiLdContext {
    NgsiLdContext::remote(Url::parse(s).unwrap())
}

fn create_test_entity(id: &str, entity_type: &str, key: &str, attr: NgsiLdAttribute) -> NgsiLdEntity {
    let mut attributes = IndexMap::default();
    attributes.insert(NameBuf::new(key).unwrap(), NgsiLdAttributeWrapper::single(attr));

    NgsiLdEntity {
        id: format!("urn:ngsi-ld:{entity_type}:{id}").parse::<NgsiLdUri>().unwrap(),
        entity_type: NameBuf::new(entity_type).unwrap().into(),
        context: Some(url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld")),
        scope: None,
        expires_at: None,
        attributes,
        typings: Typings::default(),
    }
}

fn serialize_entity(entity: &NgsiLdEntity, mode: NgsiLdRepresentation) -> JsonValue {
    entity.to_json(mode).unwrap()
}

fn serialize_entities(entities: &[NgsiLdEntity], mode: NgsiLdRepresentation) -> JsonValue {
    entities.to_vec().to_json(mode).unwrap()
}

mod property_tests {
    use super::*;
    use cefact_units::UnitCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_simple_property_all_modes() {
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::String("John Doe".to_string())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Person", "name", prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["name"]["type"], "Property");
        assert_eq!(normalized["name"]["value"], "John Doe");
        assert!(!normalized["name"].as_object().unwrap().contains_key("observedAt"));
        assert!(!normalized["name"].as_object().unwrap().contains_key("unitCode"));

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["name"], "John Doe");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["name"], "John Doe");
    }

    #[test]
    fn test_property_with_metadata() {
        let dt = Utc.with_ymd_and_hms(2023, 12, 25, 10, 30, 0).unwrap();
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(json!(25)).unwrap(),
            observed_at: Some(dt),
            expires_at: None,
            unit_code: Some(UnitCode::Cel),
            dataset_id: Some(DatasetId::new("urn:dataset:temp").unwrap()),
            instance_id: Some("urn:instance:123".parse().unwrap()),
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Sensor", "temperature", prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["temperature"]["type"], "Property");
        assert_eq!(normalized["temperature"]["value"], 25);
        assert_eq!(normalized["temperature"]["unitCode"], "CEL");
        assert_eq!(normalized["temperature"]["datasetId"], "urn:dataset:temp");
        assert_eq!(normalized["temperature"]["instanceId"], "urn:instance:123");
        assert_eq!(normalized["temperature"]["observedAt"], "2023-12-25T10:30:00Z");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["temperature"]["value"], 25);
        assert_eq!(concise["temperature"]["unitCode"], "CEL");
        assert_eq!(concise["temperature"]["observedAt"], "2023-12-25T10:30:00Z");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["temperature"], 25);
    }

    #[test]
    fn an_expires_at_serializes_as_a_date_time_qualifier_not_a_nested_attribute() {
        let dt = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::String("ok".to_string())).unwrap(),
            observed_at: None,
            expires_at: Some(dt),
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("A1", "Alert", "category", prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["category"]["type"], "Property");
        assert_eq!(normalized["category"]["value"], "ok");
        assert_eq!(normalized["category"]["expiresAt"], "2026-10-25T13:00:00Z");

        // An `expiresAt` alone is still metadata, so the concise form keeps the object shape
        // instead of collapsing to the bare value.
        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["category"]["value"], "ok");
        assert_eq!(concise["category"]["expiresAt"], "2026-10-25T13:00:00Z");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["category"], "ok");
    }

    #[test]
    fn a_time_value_carries_its_value_type_in_normalized_and_concise_but_not_simplified() {
        let instant = Utc.with_ymd_and_hms(2026, 10, 24, 20, 49, 0).unwrap();
        for (temporal, text, value_type) in [
            (TemporalValue::DateTime(instant), "2026-10-24T20:49:00Z", "DateTime"),
            (TemporalValue::Date(instant), "2026-10-24", "Date"),
            (TemporalValue::Time(instant), "20:49:00Z", "Time"),
        ] {
            let entity = create_test_entity(
                "A1",
                "Alert",
                "expectedArrival",
                NgsiLdAttribute::Property(NgsiLdProperty::new(Value::Temporal(temporal))),
            );

            let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
            assert_eq!(
                normalized["expectedArrival"],
                json!({"type": "Property", "value": text, "valueType": value_type})
            );

            // A bare value has no place for the `valueType`, so the concise form keeps the object
            // shape to stay lossless.
            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(concise["expectedArrival"], json!({"value": text, "valueType": value_type}));

            let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
            assert_eq!(simplified["expectedArrival"], text);
        }
    }

    #[test]
    fn a_string_that_reads_as_a_time_carries_no_value_type() {
        let entity = create_test_entity(
            "A1",
            "Alert",
            "note",
            NgsiLdAttribute::Property(NgsiLdProperty::new(Value::String(CompactString::from("2026-10-24T20:49:00Z")))),
        );

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["note"], json!({"type": "Property", "value": "2026-10-24T20:49:00Z"}));
        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["note"], "2026-10-24T20:49:00Z");
    }

    fn value_type(text: &str) -> ValueType {
        ValueType::new(text).unwrap()
    }

    #[test]
    fn a_declared_value_type_tells_apart_two_formats_of_one_property_as_annex_c_10_shows() {
        let mut text = NgsiLdProperty::new(Value::String(CompactString::from("Pariser Platz, Berlin, Germany")));
        text.value_type = Some(value_type("String"));
        let mut structured = NgsiLdProperty::new(Value::try_from(json!({"street": "Straße des 17. Juni", "city": "Berlin"})).unwrap());
        structured.value_type = Some(value_type("PostalAddress"));

        let text = create_test_entity("27182", "Place", "address", NgsiLdAttribute::Property(text));
        let structured = create_test_entity("31415", "Place", "address", NgsiLdAttribute::Property(structured));

        assert_eq!(
            serialize_entity(&text, NgsiLdRepresentation::Normalized)["address"],
            json!({"type": "Property", "value": "Pariser Platz, Berlin, Germany", "valueType": "String"})
        );
        assert_eq!(
            serialize_entity(&structured, NgsiLdRepresentation::Normalized)["address"],
            json!({"type": "Property", "value": {"street": "Straße des 17. Juni", "city": "Berlin"}, "valueType": "PostalAddress"})
        );
    }

    #[test]
    fn a_declared_value_type_keeps_the_concise_object_form_and_is_left_out_of_the_simplified_form() {
        let mut property = NgsiLdProperty::new(Value::String(CompactString::from("PT1H30M")));
        property.value_type = Some(value_type("http://www.w3.org/2001/XMLSchema#duration"));
        let entity = create_test_entity("T1", "Trip", "duration", NgsiLdAttribute::Property(property));

        assert_eq!(
            serialize_entity(&entity, NgsiLdRepresentation::Concise)["duration"],
            json!({"value": "PT1H30M", "valueType": "http://www.w3.org/2001/XMLSchema#duration"})
        );
        assert_eq!(serialize_entity(&entity, NgsiLdRepresentation::Simplified)["duration"], "PT1H30M");
    }

    #[test]
    fn a_declared_value_type_is_written_as_given_in_place_of_the_one_a_time_value_implies() {
        let instant = Utc.with_ymd_and_hms(2026, 10, 24, 20, 49, 0).unwrap();
        let mut property = NgsiLdProperty::new(Value::Temporal(TemporalValue::DateTime(instant)));
        property.value_type = Some(value_type("ngsi-ld:DateTime"));
        let entity = create_test_entity("A1", "Alert", "expectedArrival", NgsiLdAttribute::Property(property));

        assert_eq!(
            serialize_entity(&entity, NgsiLdRepresentation::Normalized)["expectedArrival"],
            json!({"type": "Property", "value": "2026-10-24T20:49:00Z", "valueType": "ngsi-ld:DateTime"})
        );
    }

    #[test]
    fn a_geo_property_with_a_declared_value_type_keeps_the_concise_object_form() {
        let mut geo = NgsiLdGeoProperty::new(NgsiLdGeometry::Point {
            coordinates: [13.37, 52.51].into(),
        });
        geo.value_type = Some(value_type("geojson:Point"));
        let entity = create_test_entity("P1", "Place", "location", NgsiLdAttribute::GeoProperty(geo));
        let point = json!({"type": "Point", "coordinates": [13.37, 52.51]});

        assert_eq!(
            serialize_entity(&entity, NgsiLdRepresentation::Normalized)["location"],
            json!({"type": "GeoProperty", "value": point, "valueType": "geojson:Point"})
        );
        assert_eq!(
            serialize_entity(&entity, NgsiLdRepresentation::Concise)["location"],
            json!({"value": point, "valueType": "geojson:Point"})
        );
        assert_eq!(serialize_entity(&entity, NgsiLdRepresentation::Simplified)["location"], point);
    }

    #[test]
    fn a_list_property_with_a_declared_value_type_keeps_the_concise_object_form() {
        let mut list = NgsiLdListProperty::new(vec![Value::try_from(json!("a")).unwrap()]);
        list.value_type = Some(value_type("xsd:string"));
        let entity = create_test_entity("L1", "Thing", "codes", NgsiLdAttribute::ListProperty(list));

        assert_eq!(
            serialize_entity(&entity, NgsiLdRepresentation::Normalized)["codes"],
            json!({"type": "ListProperty", "valueList": ["a"], "valueType": "xsd:string"})
        );
        assert_eq!(
            serialize_entity(&entity, NgsiLdRepresentation::Concise)["codes"],
            json!({"valueList": ["a"], "valueType": "xsd:string"})
        );
        assert_eq!(serialize_entity(&entity, NgsiLdRepresentation::Simplified)["codes"], json!(["a"]));
    }

    #[test]
    fn a_vocab_json_and_language_property_carry_a_declared_value_type_except_when_simplified() {
        let mut vocab = NgsiLdVocabProperty::new(vec1![VocabTerm::new("https://example.org/level/high").unwrap()]);
        vocab.value_type = Some(value_type("Level"));
        let mut payload = NgsiLdJsonProperty::new(JsonPayload::try_from(json!({"a": 1})).unwrap());
        payload.value_type = Some(value_type("Report"));
        let mut language_map = IndexMap::default();
        language_map.insert(LanguageKey::new("en").unwrap(), LocalizedText::from("Main square".to_owned()));
        let mut name = NgsiLdLanguageProperty::new(language_map);
        name.value_type = Some(value_type("langString"));

        for (attribute, member, kind, value) in [
            (
                NgsiLdAttribute::VocabProperty(vocab),
                "vocab",
                "VocabProperty",
                json!("https://example.org/level/high"),
            ),
            (NgsiLdAttribute::JsonProperty(payload), "json", "JsonProperty", json!({"a": 1})),
            (
                NgsiLdAttribute::LanguageProperty(name),
                "languageMap",
                "LanguageProperty",
                json!({"en": "Main square"}),
            ),
        ] {
            let declared = match &attribute {
                NgsiLdAttribute::VocabProperty(_) => "Level",
                NgsiLdAttribute::JsonProperty(_) => "Report",
                NgsiLdAttribute::LanguageProperty(_)
                | NgsiLdAttribute::Property(_)
                | NgsiLdAttribute::Relationship(_)
                | NgsiLdAttribute::GeoProperty(_)
                | NgsiLdAttribute::ListRelationship(_)
                | NgsiLdAttribute::ListProperty(_) => "langString",
            };
            let entity = create_test_entity("X1", "Thing", "attribute", attribute);

            assert_eq!(
                serialize_entity(&entity, NgsiLdRepresentation::Normalized)["attribute"],
                json!({"type": kind, member: value, "valueType": declared})
            );
            assert_eq!(
                serialize_entity(&entity, NgsiLdRepresentation::Concise)["attribute"],
                json!({member: value, "valueType": declared})
            );
            assert_eq!(serialize_entity(&entity, NgsiLdRepresentation::Simplified)["attribute"], json!({member: value}));
        }
    }

    #[test]
    fn a_value_and_its_qualifiers_keep_six_fractional_digits_at_most() {
        let instant = Utc.with_ymd_and_hms(2026, 10, 24, 19, 49, 9).unwrap() + Duration::nanoseconds(712_623_245);
        let mut property = NgsiLdProperty::new(Value::Temporal(TemporalValue::DateTime(instant)));
        property.observed_at = Some(instant);
        property.expires_at = Some(instant);
        let mut entity = create_test_entity("A1", "Alert", "stamp", NgsiLdAttribute::Property(property));
        entity.expires_at = Some(instant);

        for representation in [NgsiLdRepresentation::Normalized, NgsiLdRepresentation::Concise] {
            let serialized = serialize_entity(&entity, representation);
            assert_eq!(serialized["expiresAt"], "2026-10-24T19:49:09.712623Z");
            assert_eq!(serialized["stamp"]["value"], "2026-10-24T19:49:09.712623Z");
            assert_eq!(serialized["stamp"]["observedAt"], "2026-10-24T19:49:09.712623Z");
            assert_eq!(serialized["stamp"]["expiresAt"], "2026-10-24T19:49:09.712623Z");
        }
    }

    #[test]
    fn an_expires_at_deserializes_from_its_date_time_text() {
        let property: NgsiLdProperty = serde_json::from_value(json!({"value": "ok", "expiresAt": "2026-10-25T13:00:00Z"})).unwrap();

        assert_eq!(property.expires_at, Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
    }

    #[test]
    fn test_property_with_nested_properties() {
        let accuracy_prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(95.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: Some(UnitCode::P1),
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });

        let mut nested_props = IndexMap::default();
        nested_props.insert(NameBuf::new("accuracy").unwrap(), Box::new(NgsiLdAttributeWrapper::single(accuracy_prop)));

        let main_prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(100.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: nested_props,
        });
        let entity = create_test_entity("001", "Sensor", "reading", main_prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["reading"]["type"], "Property");
        assert_eq!(normalized["reading"]["value"], 100);
        assert_eq!(normalized["reading"]["accuracy"]["type"], "Property");

        let accuracy_value = &normalized["reading"]["accuracy"]["value"];
        assert_eq!(accuracy_value, &json!(95));
        assert_eq!(normalized["reading"]["accuracy"]["unitCode"], "P1");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["reading"]["value"], 100);
        assert_eq!(concise["reading"]["accuracy"]["value"], json!(95));
        assert_eq!(concise["reading"]["accuracy"]["unitCode"], "P1");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["reading"], 100);
    }

    #[test]
    fn a_property_value_holding_a_nested_null_cannot_be_built() {
        assert_eq!(Value::try_from(json!({"value": 21.5, "unit": null})), Err(NullInJson));
        assert_eq!(Value::try_from(json!(["a", null, "b"])), Err(NullInJson));
        assert_eq!(Value::try_from(json!(null)), Err(NullInJson));
    }
}

mod relationship_tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_simple_relationship_all_modes() {
        let rel = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Vehicle:car123".parse::<NgsiLdUri>().unwrap()),
            object_type: None,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Person", "drives", rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["drives"]["type"], "Relationship");
        assert_eq!(normalized["drives"]["object"], "urn:ngsi-ld:Vehicle:car123");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["drives"], "urn:ngsi-ld:Vehicle:car123");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["drives"], "urn:ngsi-ld:Vehicle:car123");
    }

    #[test]
    fn a_relationship_serializes_its_expires_at_next_to_its_object() {
        let dt = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();
        let rel = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Vehicle:car123".parse::<NgsiLdUri>().unwrap()),
            object_type: None,
            observed_at: None,
            expires_at: Some(dt),
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Person", "drives", rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["drives"]["type"], "Relationship");
        assert_eq!(normalized["drives"]["object"], "urn:ngsi-ld:Vehicle:car123");
        assert_eq!(normalized["drives"]["expiresAt"], "2026-10-25T13:00:00Z");

        // An `expiresAt` alone still keeps the concise relationship an object.
        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["drives"]["object"], "urn:ngsi-ld:Vehicle:car123");
        assert_eq!(concise["drives"]["expiresAt"], "2026-10-25T13:00:00Z");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["drives"], "urn:ngsi-ld:Vehicle:car123");
    }

    #[test]
    fn test_relationship_with_metadata() {
        let dt = Utc.with_ymd_and_hms(2023, 12, 25, 10, 30, 0).unwrap();
        let mut rel_props = IndexMap::default();

        let count_prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(5.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        rel_props.insert(NameBuf::new("count").unwrap(), Box::new(NgsiLdAttributeWrapper::single(count_prop)));

        let rel = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Organization:Beatles".parse::<NgsiLdUri>().unwrap()),
            object_type: None,
            observed_at: Some(dt),
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:ngsi-ld:Relationship:Beatles").unwrap()),
            instance_id: None,
            attributes: rel_props,
        });
        let entity = create_test_entity("001", "Person", "memberOf", rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["memberOf"]["type"], "Relationship");
        assert_eq!(normalized["memberOf"]["object"], "urn:ngsi-ld:Organization:Beatles");
        assert_eq!(normalized["memberOf"]["observedAt"], "2023-12-25T10:30:00Z");
        assert_eq!(normalized["memberOf"]["datasetId"], "urn:ngsi-ld:Relationship:Beatles");
        assert_eq!(normalized["memberOf"]["count"]["type"], "Property");
        assert_eq!(normalized["memberOf"]["count"]["value"], 5);

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["memberOf"]["object"], "urn:ngsi-ld:Organization:Beatles");
        assert_eq!(concise["memberOf"]["observedAt"], "2023-12-25T10:30:00Z");
        assert_eq!(concise["memberOf"]["count"], 5);

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["memberOf"], "urn:ngsi-ld:Organization:Beatles");
    }
}

mod geoproperty_tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_geoproperty_all_modes() {
        let geo_value = NgsiLdGeometry::Point {
            coordinates: [-73.975, 40.775_556].into(),
        };

        let geo = NgsiLdAttribute::GeoProperty(NgsiLdGeoProperty {
            value_type: None,
            value: geo_value,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            instance_id: None,
        });
        let entity = create_test_entity("001", "Place", "location", geo);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["location"]["type"], "GeoProperty");
        assert_eq!(normalized["location"]["value"]["type"], "Point");
        assert_eq!(normalized["location"]["value"]["coordinates"][0], -73.975);
        assert_eq!(normalized["location"]["value"]["coordinates"][1], 40.775_556);

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["location"]["type"], "Point");
        assert_eq!(concise["location"]["coordinates"][0], -73.975);

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["location"]["type"], "Point");
        assert_eq!(simplified["location"]["coordinates"][0], -73.975);
    }

    #[test]
    fn test_geoproperty_with_metadata() {
        let dt = Utc.with_ymd_and_hms(2023, 12, 25, 10, 30, 0).unwrap();
        let geo_value = NgsiLdGeometry::Polygon {
            coordinates: vec![vec![
                [-73.975, 40.775_556].into(),
                [-73.975, 40.775_557].into(),
                [-73.974, 40.775_557].into(),
                [-73.974, 40.775_556].into(),
                [-73.975, 40.775_556].into(),
            ]],
        };

        let geo = NgsiLdAttribute::GeoProperty(NgsiLdGeoProperty {
            value_type: None,
            value: geo_value,
            observed_at: Some(dt),
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:dataset:geo").unwrap()),
            instance_id: None,
        });
        let entity = create_test_entity("001", "Place", "area", geo);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["area"]["type"], "GeoProperty");
        assert_eq!(normalized["area"]["value"]["type"], "Polygon");
        assert_eq!(normalized["area"]["observedAt"], "2023-12-25T10:30:00Z");
        assert_eq!(normalized["area"]["datasetId"], "urn:dataset:geo");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["area"]["value"]["type"], "Polygon");
        assert_eq!(concise["area"]["observedAt"], "2023-12-25T10:30:00Z");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["area"]["type"], "Polygon");
    }
}

mod list_relationship_tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_simple_list_relationship_all_modes() {
        let list_rel = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec![
                "urn:ngsi-ld:Person:John".parse::<NgsiLdUri>().unwrap(),
                "urn:ngsi-ld:Person:Paul".parse::<NgsiLdUri>().unwrap(),
                "urn:ngsi-ld:Person:George".parse::<NgsiLdUri>().unwrap(),
            ],
            object_type: None,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Group", "members", list_rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["members"]["type"], "ListRelationship");
        assert_eq!(
            normalized["members"]["objectList"],
            json!([
                { "object": "urn:ngsi-ld:Person:John" },
                { "object": "urn:ngsi-ld:Person:Paul" },
                { "object": "urn:ngsi-ld:Person:George" },
            ])
        );

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["members"]["objectList"][0], "urn:ngsi-ld:Person:John");
        assert_eq!(concise["members"]["objectList"][1], "urn:ngsi-ld:Person:Paul");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["members"].is_array());
        assert_eq!(simplified["members"][0], "urn:ngsi-ld:Person:John");
        assert_eq!(simplified["members"][1], "urn:ngsi-ld:Person:Paul");
        assert_eq!(simplified["members"][2], "urn:ngsi-ld:Person:George");
    }

    #[test]
    fn test_list_relationship_with_single_item() {
        let list_rel = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec!["urn:ngsi-ld:Organization:ComuneDiMilano".parse::<NgsiLdUri>().unwrap()],
            object_type: None,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Asset", "owner", list_rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["owner"]["type"], "ListRelationship");
        assert_eq!(
            normalized["owner"]["objectList"],
            json!([{ "object": "urn:ngsi-ld:Organization:ComuneDiMilano" }])
        );

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["owner"].is_array());
        assert_eq!(simplified["owner"][0], "urn:ngsi-ld:Organization:ComuneDiMilano");
    }

    #[test]
    fn a_list_relationship_serializes_its_sub_attributes() {
        let mut attributes = IndexMap::default();
        attributes.insert(
            NameBuf::new("castSize").unwrap(),
            Box::new(NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(2)))),
        );
        let list_rel = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec!["urn:ngsi-ld:Person:1".parse::<NgsiLdUri>().unwrap()],
            object_type: Some(NameBuf::new("Person").unwrap().into()),
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            attributes,
        });
        let entity = create_test_entity("001", "Movie", "hasCast", list_rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["hasCast"]["type"], "ListRelationship");
        assert_eq!(normalized["hasCast"]["objectList"], json!([{ "object": "urn:ngsi-ld:Person:1" }]));
        assert_eq!(normalized["hasCast"]["objectType"], "Person");
        assert_eq!(normalized["hasCast"]["castSize"]["type"], "Property");
        assert_eq!(normalized["hasCast"]["castSize"]["value"], 2);

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["hasCast"]["castSize"], 2);

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["hasCast"].is_array());
        assert_eq!(simplified["hasCast"][0], "urn:ngsi-ld:Person:1");
    }

    #[test]
    fn a_list_relationship_without_sub_attributes_carries_no_extra_keys() {
        let list_rel = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship::new(vec!["urn:ngsi-ld:Person:1".parse::<NgsiLdUri>().unwrap()]));
        let entity = create_test_entity("001", "Movie", "hasCast", list_rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        let object = normalized["hasCast"].as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(keys, ["type", "objectList"]);
    }

    #[test]
    fn a_relationship_holding_a_nested_relationship_serializes_the_nested_object() {
        let mut attributes = IndexMap::default();
        attributes.insert(
            NameBuf::new("playsCharacter").unwrap(),
            Box::new(NgsiLdAttributeWrapper::single(NgsiLdAttribute::Relationship(NgsiLdRelationship {
                object: Vec1::new("urn:ngsi-ld:Character:JackSparrow".parse::<NgsiLdUri>().unwrap()),
                object_type: Some(NameBuf::new("Character").unwrap().into()),
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                instance_id: None,
                attributes: IndexMap::default(),
            }))),
        );
        let relationship = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Person:31".parse::<NgsiLdUri>().unwrap()),
            object_type: Some(NameBuf::new("Person").unwrap().into()),
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            instance_id: None,
            attributes,
        });
        let entity = create_test_entity("001", "Movie", "hasLeadActor", relationship);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["hasLeadActor"]["object"], "urn:ngsi-ld:Person:31");
        assert_eq!(normalized["hasLeadActor"]["playsCharacter"]["type"], "Relationship");
        assert_eq!(normalized["hasLeadActor"]["playsCharacter"]["object"], "urn:ngsi-ld:Character:JackSparrow");
        assert_eq!(normalized["hasLeadActor"]["playsCharacter"]["objectType"], "Character");
    }

    #[test]
    fn test_list_relationship_with_metadata() {
        let dt = Utc.with_ymd_and_hms(2023, 12, 25, 10, 30, 0).unwrap();
        let list_rel = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec![
                "urn:ngsi-ld:Person:John".parse::<NgsiLdUri>().unwrap(),
                "urn:ngsi-ld:Person:Paul".parse::<NgsiLdUri>().unwrap(),
            ],
            object_type: Some(NameBuf::new("Person").unwrap().into()),
            observed_at: Some(dt),
            expires_at: None,
            dataset_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Group", "members", list_rel);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["members"]["type"], "ListRelationship");
        assert_eq!(normalized["members"]["objectType"], "Person");
        assert_eq!(normalized["members"]["observedAt"], "2023-12-25T10:30:00Z");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["members"]["objectType"], "Person");
        assert_eq!(concise["members"]["observedAt"], "2023-12-25T10:30:00Z");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["members"].is_array());
        assert_eq!(simplified["members"][0], "urn:ngsi-ld:Person:John");
        assert_eq!(simplified["members"][1], "urn:ngsi-ld:Person:Paul");
    }

    /// A list relationship's targets, one and three of them.
    const TARGET_LISTS: [&[&str]; 2] = [&["urn:ngsi-ld:Line:U1"], &["urn:ngsi-ld:Line:U1", "urn:ngsi-ld:Line:U4", "urn:ngsi-ld:Line:U7"]];

    /// One qualifier a list relationship can carry.
    struct Qualifier {
        /// The member it is written as.
        member: &'static str,
        /// Sets it on a list relationship.
        set: fn(&mut NgsiLdListRelationship),
        /// The value it is written with.
        written: &'static str,
    }

    /// Every qualifier a list relationship can carry besides its sub-attributes.
    const QUALIFIERS: [Qualifier; 3] = [
        Qualifier {
            member: "objectType",
            set: |list| list.object_type = Some(NameBuf::new("Line").unwrap().into()),
            written: "Line",
        },
        Qualifier {
            member: "datasetId",
            set: |list| list.dataset_id = Some(DatasetId::new("urn:ngsi-ld:dataset:timetable").unwrap()),
            written: "urn:ngsi-ld:dataset:timetable",
        },
        Qualifier {
            member: "observedAt",
            set: |list| list.observed_at = Some(Utc.with_ymd_and_hms(2026, 11, 17, 8, 0, 0).unwrap()),
            written: "2026-11-17T08:00:00Z",
        },
    ];

    /// The `servedBy` member a `Stop` holding `list` writes in `representation`.
    fn served_by(list: NgsiLdListRelationship, representation: NgsiLdRepresentation) -> JsonValue {
        let entity = create_test_entity("S1", "Stop", "servedBy", NgsiLdAttribute::ListRelationship(list));
        let mut written = serialize_entity(&entity, representation);
        written["servedBy"].take()
    }

    /// A list relationship over `targets` with no qualifier.
    fn bare_list(targets: &[&str]) -> NgsiLdListRelationship {
        NgsiLdListRelationship::new(targets.iter().map(|target| target.parse::<NgsiLdUri>().unwrap()).collect())
    }

    /// A list relationship over `targets` carrying every qualifier of [`QUALIFIERS`].
    fn qualified_list(targets: &[&str]) -> NgsiLdListRelationship {
        let mut list = bare_list(targets);
        for qualifier in QUALIFIERS {
            (qualifier.set)(&mut list);
        }
        list
    }

    /// The normalized members of a list relationship over `targets` with no qualifier.
    fn normalized_members(targets: &[&str]) -> JsonValue {
        json!({
            "type": "ListRelationship",
            "objectList": targets.iter().map(|target| json!({ "object": target })).collect::<Vec<JsonValue>>(),
        })
    }

    /// `members` with every qualifier of [`QUALIFIERS`] added.
    fn with_every_qualifier(mut members: JsonValue) -> JsonValue {
        for qualifier in QUALIFIERS {
            members[qualifier.member] = json!(qualifier.written);
        }
        members
    }

    #[test]
    fn a_normalized_list_relationship_wraps_every_target_in_an_object_member_with_or_without_qualifiers() {
        // ETSI GS CIM 009 v1.9.1 clause 4.5.22.2 and table 5.2.37-1: each `objectList` element of
        // the normalized form is a JSON object holding the single member `object`.
        for targets in TARGET_LISTS {
            assert_eq!(
                served_by(bare_list(targets), NgsiLdRepresentation::Normalized),
                normalized_members(targets),
                "{targets:?}"
            );
            for Qualifier { member, set, written } in QUALIFIERS {
                let mut list = bare_list(targets);
                set(&mut list);
                let mut expected = normalized_members(targets);
                expected[member] = json!(written);
                assert_eq!(served_by(list, NgsiLdRepresentation::Normalized), expected, "{targets:?} with {member}");
            }
            assert_eq!(
                served_by(qualified_list(targets), NgsiLdRepresentation::Normalized),
                with_every_qualifier(normalized_members(targets)),
                "{targets:?} with every qualifier"
            );
        }
    }

    #[test]
    fn a_concise_list_relationship_keeps_its_targets_as_uri_strings() {
        // ETSI GS CIM 009 v1.9.1 clause 4.5.22.3 allows an `objectList` of bare URI strings in the
        // concise form, and `type` may be left out there.
        for targets in TARGET_LISTS {
            assert_eq!(
                served_by(bare_list(targets), NgsiLdRepresentation::Concise),
                json!({ "objectList": targets }),
                "{targets:?}"
            );
            assert_eq!(
                served_by(qualified_list(targets), NgsiLdRepresentation::Concise),
                with_every_qualifier(json!({ "objectList": targets })),
                "{targets:?} with every qualifier"
            );
        }
    }

    #[test]
    fn a_simplified_list_relationship_is_its_bare_array_of_uri_strings() {
        for targets in TARGET_LISTS {
            assert_eq!(served_by(bare_list(targets), NgsiLdRepresentation::Simplified), json!(targets), "{targets:?}");
            assert_eq!(
                served_by(qualified_list(targets), NgsiLdRepresentation::Simplified),
                json!(targets),
                "{targets:?} with every qualifier"
            );
        }
    }
}

mod multi_attribute_tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_multi_property_all_modes() {
        let prop1 = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(20.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: Some(DatasetId::new("urn:dataset:1").unwrap()),
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let prop2 = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(22.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: Some(DatasetId::new("urn:dataset:2").unwrap()),
            instance_id: None,
            attributes: IndexMap::default(),
        });

        let mut multi_attrs = IndexMap::default();
        multi_attrs.insert(NameBuf::new("temperature").unwrap(), NgsiLdAttributeWrapper::Multi(vec![prop1, prop2]));

        let multi_entity = NgsiLdEntity {
            id: "urn:ngsi-ld:Sensor:001".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Sensor").unwrap().into(),
            context: Some(url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld")),
            scope: None,
            expires_at: None,
            attributes: multi_attrs,
            typings: Typings::default(),
        };

        let normalized = serialize_entity(&multi_entity, NgsiLdRepresentation::Normalized);
        assert!(normalized["temperature"].is_array());
        assert_eq!(normalized["temperature"][0]["type"], "Property");
        assert_eq!(normalized["temperature"][0]["value"], 20);
        assert_eq!(normalized["temperature"][0]["datasetId"], "urn:dataset:1");
        assert_eq!(normalized["temperature"][1]["value"], 22);
        assert_eq!(normalized["temperature"][1]["datasetId"], "urn:dataset:2");

        let concise = serialize_entity(&multi_entity, NgsiLdRepresentation::Concise);
        assert!(concise["temperature"].is_array());
        assert_eq!(concise["temperature"][0]["value"], 20);
        assert_eq!(concise["temperature"][0]["datasetId"], "urn:dataset:1");

        let simplified = serialize_entity(&multi_entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["temperature"].is_array());
        assert_eq!(simplified["temperature"][0], 20);
        assert_eq!(simplified["temperature"][1], 22);
    }

    #[test]
    fn test_multi_relationship() {
        let rel1 = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Person:John".parse::<NgsiLdUri>().unwrap()),
            object_type: None,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let rel2 = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Person:Paul".parse::<NgsiLdUri>().unwrap()),
            object_type: None,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });

        let mut multi_attrs = IndexMap::default();
        multi_attrs.insert(NameBuf::new("knows").unwrap(), NgsiLdAttributeWrapper::Multi(vec![rel1, rel2]));

        let multi_entity = NgsiLdEntity {
            id: "urn:ngsi-ld:Person:Ringo".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Person").unwrap().into(),
            context: Some(url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld")),
            scope: None,
            expires_at: None,
            attributes: multi_attrs,
            typings: Typings::default(),
        };

        let normalized = serialize_entity(&multi_entity, NgsiLdRepresentation::Normalized);
        assert!(normalized["knows"].is_array());
        assert_eq!(normalized["knows"][0]["type"], "Relationship");
        assert_eq!(normalized["knows"][0]["object"], "urn:ngsi-ld:Person:John");

        let concise = serialize_entity(&multi_entity, NgsiLdRepresentation::Concise);
        assert!(concise["knows"].is_array());
        assert_eq!(concise["knows"][0], "urn:ngsi-ld:Person:John");

        let simplified = serialize_entity(&multi_entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["knows"].is_array());
        assert_eq!(simplified["knows"][0], "urn:ngsi-ld:Person:John");
    }

    #[test]
    fn test_multi_relationship_carries_object_type_and_dataset_id_per_instance() {
        let departure = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Airport:535".parse::<NgsiLdUri>().unwrap()),
            object_type: Some(NameBuf::new("Airport").unwrap().into()),
            observed_at: None,
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:ngsi-ld:dataset:role:departure").unwrap()),
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let arrival = NgsiLdAttribute::Relationship(NgsiLdRelationship {
            object: Vec1::new("urn:ngsi-ld:Airport:340".parse::<NgsiLdUri>().unwrap()),
            object_type: Some(NameBuf::new("Airport").unwrap().into()),
            observed_at: None,
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:ngsi-ld:dataset:role:arrival").unwrap()),
            instance_id: None,
            attributes: IndexMap::default(),
        });

        let mut multi_attrs = IndexMap::default();
        multi_attrs.insert(NameBuf::new("servesAirport").unwrap(), NgsiLdAttributeWrapper::Multi(vec![departure, arrival]));
        let entity = NgsiLdEntity {
            id: "urn:ngsi-ld:Flight:LH-EDI-FRA".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Flight").unwrap().into(),
            context: Some(url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld")),
            scope: None,
            expires_at: None,
            attributes: multi_attrs,
            typings: Typings::default(),
        };

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert!(normalized["servesAirport"].is_array());
        assert_eq!(normalized["servesAirport"][0]["type"], "Relationship");
        assert_eq!(normalized["servesAirport"][0]["object"], "urn:ngsi-ld:Airport:535");
        assert_eq!(normalized["servesAirport"][0]["objectType"], "Airport");
        assert_eq!(normalized["servesAirport"][0]["datasetId"], "urn:ngsi-ld:dataset:role:departure");
        assert_eq!(normalized["servesAirport"][1]["object"], "urn:ngsi-ld:Airport:340");
        assert_eq!(normalized["servesAirport"][1]["datasetId"], "urn:ngsi-ld:dataset:role:arrival");

        // An instance carrying metadata cannot collapse to a bare URN in concise mode, so datasetId
        // and objectType survive.
        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert!(concise["servesAirport"].is_array());
        assert_eq!(concise["servesAirport"][0]["object"], "urn:ngsi-ld:Airport:535");
        assert_eq!(concise["servesAirport"][0]["objectType"], "Airport");
        assert_eq!(concise["servesAirport"][0]["datasetId"], "urn:ngsi-ld:dataset:role:departure");
        assert_eq!(concise["servesAirport"][1]["datasetId"], "urn:ngsi-ld:dataset:role:arrival");
    }

    #[test]
    fn test_multi_list_relationship_carries_object_list_and_dataset_id_per_instance() {
        let departure = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec![
                "urn:ngsi-ld:Airport:1".parse::<NgsiLdUri>().unwrap(),
                "urn:ngsi-ld:Airport:2".parse::<NgsiLdUri>().unwrap(),
            ],
            object_type: Some(NameBuf::new("Airport").unwrap().into()),
            observed_at: None,
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:ngsi-ld:dataset:role:departure").unwrap()),
            attributes: IndexMap::default(),
        });
        let arrival = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec!["urn:ngsi-ld:Airport:3".parse::<NgsiLdUri>().unwrap()],
            object_type: Some(NameBuf::new("Airport").unwrap().into()),
            observed_at: None,
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:ngsi-ld:dataset:role:arrival").unwrap()),
            attributes: IndexMap::default(),
        });

        let mut multi_attrs = IndexMap::default();
        multi_attrs.insert(NameBuf::new("servesAirports").unwrap(), NgsiLdAttributeWrapper::Multi(vec![departure, arrival]));
        let entity = NgsiLdEntity {
            id: "urn:ngsi-ld:Route:1".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Route").unwrap().into(),
            context: Some(url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld")),
            scope: None,
            expires_at: None,
            attributes: multi_attrs,
            typings: Typings::default(),
        };

        // Each instance is a full ListRelationship carrying its own objectList and datasetId (ETSI
        // GS CIM 009 v1.9.1 clause 4.5.5).
        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert!(normalized["servesAirports"].is_array());
        assert_eq!(normalized["servesAirports"][0]["type"], "ListRelationship");
        assert_eq!(
            normalized["servesAirports"][0]["objectList"],
            json!([{ "object": "urn:ngsi-ld:Airport:1" }, { "object": "urn:ngsi-ld:Airport:2" }])
        );
        assert_eq!(normalized["servesAirports"][0]["objectType"], "Airport");
        assert_eq!(normalized["servesAirports"][0]["datasetId"], "urn:ngsi-ld:dataset:role:departure");
        assert_eq!(normalized["servesAirports"][1]["objectList"], json!([{ "object": "urn:ngsi-ld:Airport:3" }]));
        assert_eq!(normalized["servesAirports"][1]["datasetId"], "urn:ngsi-ld:dataset:role:arrival");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert!(concise["servesAirports"].is_array());
        assert_eq!(
            concise["servesAirports"][0]["objectList"],
            json!(["urn:ngsi-ld:Airport:1", "urn:ngsi-ld:Airport:2"])
        );
        assert_eq!(concise["servesAirports"][1]["objectList"], json!(["urn:ngsi-ld:Airport:3"]));
        assert_eq!(concise["servesAirports"][0]["datasetId"], "urn:ngsi-ld:dataset:role:departure");
        assert_eq!(concise["servesAirports"][1]["datasetId"], "urn:ngsi-ld:dataset:role:arrival");
    }
}

mod entity_list_tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_entity_list_serialization() {
        let entity1 = create_test_entity(
            "001",
            "Person",
            "name",
            NgsiLdAttribute::Property(NgsiLdProperty {
                value_type: None,
                value: Value::try_from(JsonValue::String("John".to_string())).unwrap(),
                observed_at: None,
                expires_at: None,
                unit_code: None,
                dataset_id: None,
                instance_id: None,
                attributes: IndexMap::default(),
            }),
        );

        let entity2 = create_test_entity(
            "002",
            "Person",
            "name",
            NgsiLdAttribute::Property(NgsiLdProperty {
                value_type: None,
                value: Value::try_from(JsonValue::String("Paul".to_string())).unwrap(),
                observed_at: None,
                expires_at: None,
                unit_code: None,
                dataset_id: None,
                instance_id: None,
                attributes: IndexMap::default(),
            }),
        );

        let entities = vec![entity1, entity2];

        let normalized = serialize_entities(&entities, NgsiLdRepresentation::Normalized);
        assert!(normalized.is_array());
        assert_eq!(normalized[0]["name"]["type"], "Property");
        assert_eq!(normalized[0]["name"]["value"], "John");
        assert_eq!(normalized[1]["name"]["value"], "Paul");

        let concise = serialize_entities(&entities, NgsiLdRepresentation::Concise);
        assert!(concise.is_array());
        assert_eq!(concise[0]["name"], "John");
        assert_eq!(concise[1]["name"], "Paul");

        let simplified = serialize_entities(&entities, NgsiLdRepresentation::Simplified);
        assert!(simplified.is_array());
        assert_eq!(simplified[0]["name"], "John");
        assert_eq!(simplified[1]["name"], "Paul");
    }

    #[test]
    fn test_empty_entity_list() {
        let entities: Vec<NgsiLdEntity> = vec![];

        let normalized = serialize_entities(&entities, NgsiLdRepresentation::Normalized);
        assert!(normalized.is_array());
        assert_eq!(normalized.as_array().unwrap().len(), 0);

        let concise = serialize_entities(&entities, NgsiLdRepresentation::Concise);
        assert!(concise.is_array());
        assert_eq!(concise.as_array().unwrap().len(), 0);
    }

    #[test]
    fn test_single_entity_in_list() {
        let entity = create_test_entity(
            "001",
            "Person",
            "name",
            NgsiLdAttribute::Property(NgsiLdProperty {
                value_type: None,
                value: Value::try_from(JsonValue::String("John".to_string())).unwrap(),
                observed_at: None,
                expires_at: None,
                unit_code: None,
                dataset_id: None,
                instance_id: None,
                attributes: IndexMap::default(),
            }),
        );

        let entities = vec![entity];

        let result = serialize_entities(&entities, NgsiLdRepresentation::Normalized);
        assert!(result.is_array());
        assert_eq!(result.as_array().unwrap().len(), 1);
        assert_eq!(result[0]["name"]["type"], "Property");
    }
}

mod edge_case_tests {
    use super::*;
    use cefact_units::UnitCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_empty_properties() {
        let entity = NgsiLdEntity {
            id: "urn:ngsi-ld:Empty:001".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Empty").unwrap().into(),
            context: None,
            scope: None,
            expires_at: None,
            attributes: IndexMap::default(),
            typings: Typings::default(),
        };

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["id"], "urn:ngsi-ld:Empty:001");
        assert_eq!(normalized["type"], "Empty");
        assert!(!normalized.as_object().unwrap().contains_key("@context"));
        assert_eq!(normalized.as_object().unwrap().len(), 2);
    }

    #[test]
    fn test_all_attribute_types() {
        let mut attributes = IndexMap::default();

        attributes.insert(
            NameBuf::new("name").unwrap(),
            NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty {
                value_type: None,
                value: Value::try_from(JsonValue::String("Test".to_string())).unwrap(),
                observed_at: None,
                expires_at: None,
                unit_code: None,
                dataset_id: None,
                instance_id: None,
                attributes: IndexMap::default(),
            })),
        );

        attributes.insert(
            NameBuf::new("knows").unwrap(),
            NgsiLdAttributeWrapper::single(NgsiLdAttribute::Relationship(NgsiLdRelationship {
                object: Vec1::new("urn:ngsi-ld:Person:Other".parse::<NgsiLdUri>().unwrap()),
                object_type: None,
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                instance_id: None,
                attributes: IndexMap::default(),
            })),
        );

        attributes.insert(
            NameBuf::new("location").unwrap(),
            NgsiLdAttributeWrapper::single(NgsiLdAttribute::GeoProperty(NgsiLdGeoProperty {
                value_type: None,
                value: NgsiLdGeometry::Point {
                    coordinates: [0.0, 0.0].into(),
                },
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                instance_id: None,
            })),
        );

        attributes.insert(
            NameBuf::new("friends").unwrap(),
            NgsiLdAttributeWrapper::single(NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
                object_list: vec![
                    "urn:ngsi-ld:Person:A".parse::<NgsiLdUri>().unwrap(),
                    "urn:ngsi-ld:Person:B".parse::<NgsiLdUri>().unwrap(),
                ],
                object_type: None,
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                attributes: IndexMap::default(),
            })),
        );

        let entity = NgsiLdEntity {
            id: "urn:ngsi-ld:AllTypes:001".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("AllTypes").unwrap().into(),
            context: Some(url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld")),
            scope: None,
            expires_at: None,
            attributes,
            typings: Typings::default(),
        };

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["name"]["type"], "Property");
        assert_eq!(normalized["knows"]["type"], "Relationship");
        assert_eq!(normalized["location"]["type"], "GeoProperty");
        assert_eq!(normalized["friends"]["type"], "ListRelationship");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert_eq!(concise["name"], "Test");
        assert_eq!(concise["knows"], "urn:ngsi-ld:Person:Other");
        assert_eq!(concise["location"]["type"], "Point");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["name"], "Test");
        assert_eq!(simplified["knows"], "urn:ngsi-ld:Person:Other");
        assert!(simplified["friends"].is_array());
    }

    #[test]
    fn test_complex_nested_properties() {
        let level3_prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(3.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });

        let mut level2_props = IndexMap::default();
        level2_props.insert(NameBuf::new("level3").unwrap(), Box::new(NgsiLdAttributeWrapper::single(level3_prop)));

        let level2_prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(2.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: level2_props,
        });

        let mut level1_props = IndexMap::default();
        level1_props.insert(NameBuf::new("level2").unwrap(), Box::new(NgsiLdAttributeWrapper::single(level2_prop)));

        let root_prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(1.into())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: level1_props,
        });

        let entity = create_test_entity("001", "Nested", "root", root_prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["root"]["type"], "Property");
        assert_eq!(normalized["root"]["value"], 1);
        assert_eq!(normalized["root"]["level2"]["type"], "Property");
        assert_eq!(normalized["root"]["level2"]["value"], 2);
        assert_eq!(normalized["root"]["level2"]["level3"]["type"], "Property");
        assert_eq!(normalized["root"]["level2"]["level3"]["value"], 3);
    }

    #[test]
    fn test_unicode_and_special_characters() {
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::String("🎵 John Lennon ♪".to_string())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        // `NameBuf` only accepts `\p{L}[\p{L}\p{N}_]*`, so the attribute name itself stays plain
        // ASCII while its value carries the Unicode.
        let entity = create_test_entity("001", "Person", "name_unicode", prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["name_unicode"]["value"], "🎵 John Lennon ♪");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["name_unicode"], "🎵 John Lennon ♪");
    }

    #[test]
    fn test_large_numbers_and_precision() {
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(JsonValue::Number(Number::from_f64(123_456_789.987_654_33).unwrap())).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Test", "bigNumber", prop);

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        let actual_value = simplified["bigNumber"].as_f64().unwrap();
        let expected_value = 123_456_789.987_654_33;
        assert!((actual_value - expected_value).abs() < 1e-6, "Expected {expected_value}, got {actual_value}");
    }

    #[test]
    fn test_complex_geometry_serialization() {
        // A MultiPolygon is the most deeply nested geometry a GeoProperty may carry (ETSI GS CIM 009
        // v1.9.1 clause 4.7 with RFC 7946 clause 3.1.7); every representation must carry it whole.
        let multi_polygon = NgsiLdGeometry::MultiPolygon {
            coordinates: vec![
                vec![vec![
                    [100.0, 0.0].into(),
                    [101.0, 0.0].into(),
                    [101.0, 1.0].into(),
                    [100.0, 1.0].into(),
                    [100.0, 0.0].into(),
                ]],
                vec![vec![
                    [200.0, 0.0].into(),
                    [201.0, 0.0].into(),
                    [201.0, 1.0].into(),
                    [200.0, 1.0].into(),
                    [200.0, 0.0].into(),
                ]],
            ],
        };

        let geo = NgsiLdAttribute::GeoProperty(NgsiLdGeoProperty {
            value_type: None,
            value: multi_polygon,
            observed_at: Some("2023-01-01T00:00:00Z".parse().unwrap()),
            expires_at: None,
            dataset_id: Some(DatasetId::new("urn:dataset:geo").unwrap()),
            instance_id: None,
        });

        let entity = create_test_entity("001", "ComplexPlace", "complexLoc", geo);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["complexLoc"]["type"], "GeoProperty");
        assert_eq!(normalized["complexLoc"]["value"]["type"], "MultiPolygon");
        assert_eq!(normalized["complexLoc"]["value"]["coordinates"].as_array().unwrap().len(), 2);
        assert_eq!(normalized["complexLoc"]["observedAt"], "2023-01-01T00:00:00Z");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert!(concise["complexLoc"].is_object());
        assert_eq!(concise["complexLoc"]["value"]["type"], "MultiPolygon");
        assert_eq!(concise["complexLoc"]["value"]["coordinates"].as_array().unwrap().len(), 2);
        assert_eq!(concise["complexLoc"]["observedAt"], "2023-01-01T00:00:00Z");
        assert_eq!(concise["complexLoc"]["datasetId"], "urn:dataset:geo");

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["complexLoc"]["type"], "MultiPolygon");
        assert_eq!(simplified["complexLoc"]["coordinates"].as_array().unwrap().len(), 2);
        assert_eq!(simplified["complexLoc"]["coordinates"][0][0][0][0], 100.0);
    }

    #[test]
    fn a_geometry_collection_cannot_be_read_as_a_geoproperty_value() {
        // ETSI GS CIM 009 v1.9.1 clause 4.7 admits six geometry types, and GeometryCollection
        // (RFC 7946 clause 3.1.8) is not among them, so it has no variant to deserialize into and a
        // GeoProperty carrying one is unrepresentable rather than merely invalid.
        let geometry_collection = json!({
            "type": "GeometryCollection",
            "geometries": [
                {"type": "Point", "coordinates": [100.0, 0.0]},
                {"type": "LineString", "coordinates": [[101.0, 0.0], [102.0, 1.0]]},
            ]
        });

        assert!(serde_json::from_value::<NgsiLdGeometry>(geometry_collection).is_err());
    }

    #[test]
    fn test_concise_preserves_unitcode_only() {
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(json!(100)).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: Some(UnitCode::Kgm),
            dataset_id: None,
            instance_id: None,
            attributes: IndexMap::default(),
        });
        let entity = create_test_entity("001", "Weight", "mass", prop);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["mass"]["type"], "Property");
        assert_eq!(normalized["mass"]["value"], 100);
        assert_eq!(normalized["mass"]["unitCode"], "KGM");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert!(concise["mass"].is_object());
        assert_eq!(concise["mass"]["value"], 100);
        assert_eq!(concise["mass"]["unitCode"], "KGM");
        assert!(!concise["mass"].as_object().unwrap().contains_key("type"));

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert_eq!(simplified["mass"], 100);
    }

    #[test]
    fn test_edge_case_empty_list_relationship() {
        let empty_list = NgsiLdAttribute::ListRelationship(NgsiLdListRelationship {
            object_list: vec![],
            object_type: None,
            observed_at: None,
            expires_at: None,
            dataset_id: None,
            attributes: IndexMap::default(),
        });

        let entity = create_test_entity("001", "Test", "emptyList", empty_list);

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
        assert_eq!(normalized["emptyList"]["type"], "ListRelationship");
        assert_eq!(normalized["emptyList"]["objectList"].as_array().unwrap().len(), 0);

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["emptyList"].is_array());
        assert_eq!(simplified["emptyList"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn test_multi_wrapper_forces_array_even_if_single() {
        let prop = NgsiLdAttribute::Property(NgsiLdProperty {
            value_type: None,
            value: Value::try_from(json!(42)).unwrap(),
            observed_at: None,
            expires_at: None,
            unit_code: None,
            dataset_id: Some(DatasetId::new("urn:dataset:1").unwrap()),
            instance_id: None,
            attributes: IndexMap::default(),
        });

        let mut attrs = IndexMap::default();
        attrs.insert(NameBuf::new("forcedArray").unwrap(), NgsiLdAttributeWrapper::Multi(vec![prop]));

        let entity = NgsiLdEntity {
            id: "urn:ngsi-ld:Test:001".parse::<NgsiLdUri>().unwrap(),
            entity_type: NameBuf::new("Test").unwrap().into(),
            context: None,
            scope: None,
            expires_at: None,
            attributes: attrs,
            typings: Typings::default(),
        };

        let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);

        assert!(normalized["forcedArray"].is_array());
        let array = normalized["forcedArray"].as_array().unwrap();
        assert_eq!(array.len(), 1);
        assert_eq!(array[0]["value"], 42);
        assert_eq!(array[0]["datasetId"], "urn:dataset:1");

        let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
        assert!(concise["forcedArray"].is_array());
        assert_eq!(concise["forcedArray"].as_array().unwrap().len(), 1);
        assert_eq!(concise["forcedArray"][0]["value"], 42);

        let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
        assert!(simplified["forcedArray"].is_array());
        assert_eq!(simplified["forcedArray"].as_array().unwrap().len(), 1);
        assert_eq!(simplified["forcedArray"][0], 42);
    }

    mod context_tests {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn test_context_serialization() {
            let string_context = url_ctx("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld");
            let list_context = NgsiLdContext::List(vec![
                NgsiLdContextEntry::Remote(Url::parse("https://fiware.github.io/tutorials.Step-by-Step/example.jsonld").unwrap()),
                NgsiLdContextEntry::Remote(Url::parse("https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld").unwrap()),
            ]);

            let map_context: NgsiLdContext = serde_json::from_value(json!({"iot": "https://uri.etsi.org/ngsi-ld/v1/iot-context.jsonld"})).unwrap();

            let entity_with_string = NgsiLdEntity {
                id: "urn:ngsi-ld:Test:001".parse::<NgsiLdUri>().unwrap(),
                entity_type: NameBuf::new("Test").unwrap().into(),
                context: Some(string_context),
                scope: None,
                expires_at: None,
                attributes: IndexMap::default(),
                typings: Typings::default(),
            };

            let entity_with_list = NgsiLdEntity {
                id: "urn:ngsi-ld:Test:002".parse::<NgsiLdUri>().unwrap(),
                entity_type: NameBuf::new("Test").unwrap().into(),
                context: Some(list_context),
                scope: None,
                expires_at: None,
                attributes: IndexMap::default(),
                typings: Typings::default(),
            };

            let entity_with_map = NgsiLdEntity {
                id: "urn:ngsi-ld:Test:003".parse::<NgsiLdUri>().unwrap(),
                entity_type: NameBuf::new("Test").unwrap().into(),
                context: Some(map_context),
                scope: None,
                expires_at: None,
                attributes: IndexMap::default(),
                typings: Typings::default(),
            };

            let entity_no_context = NgsiLdEntity {
                id: "urn:ngsi-ld:Test:004".parse::<NgsiLdUri>().unwrap(),
                entity_type: NameBuf::new("Test").unwrap().into(),
                context: None,
                scope: None,
                expires_at: None,
                attributes: IndexMap::default(),
                typings: Typings::default(),
            };

            let result1 = serialize_entity(&entity_with_string, NgsiLdRepresentation::Normalized);
            assert_eq!(result1["@context"], "https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.8.jsonld");

            let result2 = serialize_entity(&entity_with_list, NgsiLdRepresentation::Normalized);
            assert!(result2["@context"].is_array());
            assert_eq!(result2["@context"][0], "https://fiware.github.io/tutorials.Step-by-Step/example.jsonld");

            let result3 = serialize_entity(&entity_with_map, NgsiLdRepresentation::Normalized);
            assert_eq!(result3["@context"]["iot"], "https://uri.etsi.org/ngsi-ld/v1/iot-context.jsonld");

            let result4 = serialize_entity(&entity_no_context, NgsiLdRepresentation::Normalized);
            assert!(!result4.as_object().unwrap().contains_key("@context"));
        }

        #[test]
        fn test_context_deserialization_with_mixed_array_entries() {
            let raw = json!([
                "https://raw.githubusercontent.com/smart-data-models/dataModel.Device/refs/heads/master/context.jsonld",
                {
                    "hasModel": "https://fiwarebox.com/dataModel#hasModel",
                    "headingName": "https://fiwarebox.com/dataModel#headingName"
                }
            ]);

            let parsed: NgsiLdContext = serde_json::from_value(raw).unwrap();

            match parsed {
                NgsiLdContext::List(entries) => {
                    assert_eq!(entries.len(), 2);
                    assert!(matches!(
                        &entries[0],
                        NgsiLdContextEntry::Remote(url)
                        if url.as_str() == "https://raw.githubusercontent.com/smart-data-models/dataModel.Device/refs/heads/master/context.jsonld"
                    ));
                    match &entries[1] {
                        NgsiLdContextEntry::Inline(definition) => {
                            assert_eq!(
                                serde_json::to_value(definition).unwrap(),
                                json!({
                                    "hasModel": "https://fiwarebox.com/dataModel#hasModel",
                                    "headingName": "https://fiwarebox.com/dataModel#headingName"
                                })
                            );
                        }
                        NgsiLdContextEntry::Null | NgsiLdContextEntry::Remote(_) => {
                            panic!("expected inline entry in mixed @context array")
                        }
                    }
                }
                NgsiLdContext::Single(_) => {
                    panic!("expected list context for mixed @context array")
                }
            }
        }
    }

    mod property_ordering_tests {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn test_ngsi_ld_property_ordering_all_modes() {
            let mut attributes = IndexMap::default();

            // Inserted out of alphabetical order, so the assertions below can tell insertion order
            // from alphabetical sorting.
            attributes.insert(
                NameBuf::new("a_attribute").unwrap(),
                NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty {
                    value_type: None,
                    value: Value::try_from(JsonValue::String("first".to_string())).unwrap(),
                    observed_at: None,
                    expires_at: None,
                    unit_code: None,
                    dataset_id: None,
                    instance_id: None,
                    attributes: IndexMap::default(),
                })),
            );

            attributes.insert(
                NameBuf::new("z_attribute").unwrap(),
                NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty {
                    value_type: None,
                    value: Value::try_from(JsonValue::String("last".to_string())).unwrap(),
                    observed_at: None,
                    expires_at: None,
                    unit_code: None,
                    dataset_id: None,
                    instance_id: None,
                    attributes: IndexMap::default(),
                })),
            );

            attributes.insert(
                NameBuf::new("m_attribute").unwrap(),
                NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty {
                    value_type: None,
                    value: Value::try_from(JsonValue::String("middle".to_string())).unwrap(),
                    observed_at: None,
                    expires_at: None,
                    unit_code: None,
                    dataset_id: None,
                    instance_id: None,
                    attributes: IndexMap::default(),
                })),
            );

            let entity = NgsiLdEntity {
                id: "urn:ngsi-ld:Test:ordering".parse().unwrap(),
                entity_type: NameBuf::new("TestEntity").unwrap().into(),
                context: Some(url_ctx("https://schema.org")),
                scope: None,
                expires_at: None,
                attributes,
                typings: Typings::default(),
            };

            let representations = vec![
                NgsiLdRepresentation::Normalized,
                NgsiLdRepresentation::Concise,
                NgsiLdRepresentation::Simplified,
            ];

            for repr in representations {
                let serialized = entity.to_string(repr, JsonLayout::Compact).unwrap();

                let parsed: serde_json::Value = serde_json::from_str(&serialized).unwrap();
                let obj = parsed.as_object().unwrap();

                let keys: Vec<&str> = obj.keys().map(String::as_str).collect();

                assert_eq!(keys[0], "@context", "First property should be '@context' in {repr:?} mode");
                assert_eq!(keys[1], "id", "Second property should be 'id' in {repr:?} mode");
                assert_eq!(keys[2], "type", "Third property should be 'type' in {repr:?} mode");

                assert_eq!(keys[3], "a_attribute", "First attribute should maintain insertion order in {repr:?} mode");
                assert_eq!(keys[4], "z_attribute", "Second attribute should maintain insertion order in {repr:?} mode");
                assert_eq!(keys[5], "m_attribute", "Third attribute should maintain insertion order in {repr:?} mode");

                assert_eq!(keys.len(), 6, "Should have exactly 6 properties in {repr:?} mode");
            }
        }
    }

    mod vocab_property_tests {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn test_vocab_property_all_modes() {
            let vocab = NgsiLdAttribute::VocabProperty(NgsiLdVocabProperty {
                value_type: None,
                vocab: vec1![VocabTerm::new("urn:ngsi-ld:vocab:electricMicrobus").unwrap()],
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                attributes: IndexMap::default(),
            });
            let entity = create_test_entity("001", "Vehicle", "vehicleType", vocab);

            let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
            assert_eq!(normalized["vehicleType"]["type"], "VocabProperty");
            assert_eq!(normalized["vehicleType"]["vocab"], "urn:ngsi-ld:vocab:electricMicrobus");

            // Clauses 4.5.20.3 and 4.5.4 keep the `vocab` member in both forms, so the IRI is never
            // mistaken for a plain Property's text value.
            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(concise["vehicleType"], json!({"vocab": "urn:ngsi-ld:vocab:electricMicrobus"}));

            let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
            assert_eq!(simplified["vehicleType"], json!({"vocab": "urn:ngsi-ld:vocab:electricMicrobus"}));
        }

        #[test]
        fn test_vocab_property_with_metadata() {
            let dt = Utc.with_ymd_and_hms(2023, 12, 25, 10, 30, 0).unwrap();
            let vocab = NgsiLdAttribute::VocabProperty(NgsiLdVocabProperty {
                value_type: None,
                vocab: vec1![VocabTerm::new("urn:ngsi-ld:vocab:electricMicrobus").unwrap()],
                observed_at: Some(dt),
                expires_at: None,
                dataset_id: Some(DatasetId::new("urn:dataset:vocab").unwrap()),
                attributes: IndexMap::default(),
            });
            let entity = create_test_entity("001", "Vehicle", "vehicleType", vocab);

            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(concise["vehicleType"]["vocab"], "urn:ngsi-ld:vocab:electricMicrobus");
            assert_eq!(concise["vehicleType"]["observedAt"], "2023-12-25T10:30:00Z");
        }
    }

    mod language_property_tests {
        use super::*;
        use pretty_assertions::assert_eq;

        fn street() -> NgsiLdLanguageProperty {
            let mut language_map = IndexMap::default();
            language_map.insert(LanguageKey::new("fr").unwrap(), LocalizedText::from("Grand Place".to_owned()));
            language_map.insert(LanguageKey::new("nl").unwrap(), LocalizedText::from("Grote Markt".to_owned()));
            NgsiLdLanguageProperty::new(language_map)
        }

        #[test]
        fn a_language_property_keeps_its_language_map_member_in_every_representation() {
            let entity = create_test_entity("A4567", "Vehicle", "street", NgsiLdAttribute::LanguageProperty(street()));
            let language_map = json!({"fr": "Grand Place", "nl": "Grote Markt"});

            let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
            assert_eq!(normalized["street"], json!({"type": "LanguageProperty", "languageMap": language_map}));

            // Clauses 4.5.18.3 and 4.5.4 keep the `languageMap` member, so the map is never mistaken
            // for a plain Property whose value is an object.
            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(concise["street"], json!({"languageMap": language_map}));

            let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
            assert_eq!(simplified["street"], json!({"languageMap": language_map}));
        }

        #[test]
        fn a_language_property_with_metadata_keeps_its_qualifiers_in_the_concise_representation() {
            let mut property = street();
            property.observed_at = Some(Utc.with_ymd_and_hms(2017, 7, 29, 12, 0, 4).unwrap());
            let entity = create_test_entity("A4567", "Vehicle", "street", NgsiLdAttribute::LanguageProperty(property));

            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(
                concise["street"],
                json!({"languageMap": {"fr": "Grand Place", "nl": "Grote Markt"}, "observedAt": "2017-07-29T12:00:04Z"})
            );

            let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
            assert_eq!(simplified["street"], json!({"languageMap": {"fr": "Grand Place", "nl": "Grote Markt"}}));
        }
    }

    mod list_property_tests {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn test_list_property_all_modes() {
            let list = NgsiLdAttribute::ListProperty(NgsiLdListProperty {
                value_type: None,
                has_value_list: vec![Value::try_from(json!(124)).unwrap(), Value::try_from(json!(156)).unwrap()],
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                attributes: IndexMap::default(),
            });
            let entity = create_test_entity("001", "TrafficFlowObserved", "hourlyVehicleCounts", list);

            let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
            assert_eq!(normalized["hourlyVehicleCounts"]["type"], "ListProperty");
            assert_eq!(normalized["hourlyVehicleCounts"]["valueList"], json!([124, 156]));

            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(concise["hourlyVehicleCounts"], json!([124, 156]));

            let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
            assert_eq!(simplified["hourlyVehicleCounts"], json!([124, 156]));
        }
    }

    mod json_property_tests {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn test_json_property_all_modes() {
            let json_val = json!({
                "uptime_hrs": 4102,
                "battery_mv": 3200
            });
            let json_prop = NgsiLdAttribute::JsonProperty(NgsiLdJsonProperty {
                value_type: None,
                has_json: JsonPayload::try_from(json_val.clone()).unwrap(),
                observed_at: None,
                expires_at: None,
                dataset_id: None,
                attributes: IndexMap::default(),
            });
            let entity = create_test_entity("001", "ParkingSpot", "sensorDiagnostics", json_prop);

            let normalized = serialize_entity(&entity, NgsiLdRepresentation::Normalized);
            assert_eq!(normalized["sensorDiagnostics"]["type"], "JsonProperty");
            assert_eq!(normalized["sensorDiagnostics"]["json"], json_val);

            let concise = serialize_entity(&entity, NgsiLdRepresentation::Concise);
            assert_eq!(concise["sensorDiagnostics"], json!({"json": json_val}));

            let simplified = serialize_entity(&entity, NgsiLdRepresentation::Simplified);
            assert_eq!(simplified["sensorDiagnostics"], json!({"json": json_val}));
        }
    }
}

#[test]
fn an_entity_round_trips_through_serde_keeping_its_attributes_in_declaration_order() {
    // The attributes are `#[serde(flatten)]`ed into the top-level object; `indexmap`'s serde impls are
    // generic over the hasher, so both halves must survive it, order included.
    let mut attributes = Attributes::default();
    for key in ["zone", "humidity", "airTemperature"] {
        attributes.insert(
            NameBuf::new(key).unwrap(),
            NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(Value::try_from(json!(key)).unwrap()))),
        );
    }
    let entity = NgsiLdEntity {
        context: None,
        id: "urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap(),
        entity_type: NameBuf::new("Sensor").unwrap().into(),
        scope: None,
        expires_at: None,
        attributes,
        typings: Typings::default(),
    };

    let encoded = serde_json::to_string(&entity).unwrap();
    let decoded: NgsiLdEntity = serde_json::from_str(&encoded).unwrap();

    assert_eq!(
        decoded.attributes.keys().map(NameBuf::as_str).collect::<Vec<&str>>(),
        ["zone", "humidity", "airTemperature"]
    );
    assert_eq!(decoded, entity);
}

#[test]
fn attributes_are_reachable_and_removable_by_a_plain_string_key() {
    // `NameBuf: Borrow<str>` is what lets the pipeline probe by `&str`; the impl is hash-independent,
    // so it must keep working under the swapped hasher.
    let mut attributes = Attributes::default();
    attributes.insert(
        NameBuf::new("observedAt").unwrap(),
        NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(
            Value::try_from(json!("2026-04-03T22:00:20Z")).unwrap(),
        ))),
    );

    assert!(attributes.get("observedAt").is_some());
    assert!(attributes.swap_remove("observedAt").is_some());
    assert!(attributes.get("observedAt").is_none());
}

#[test]
fn an_entity_built_from_its_id_and_type_alone_has_no_optional_member_and_no_attribute() {
    let entity = NgsiLdEntity::builder()
        .id("urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap())
        .entity_type(NameBuf::new("Sensor").unwrap().into())
        .build();

    assert_eq!(entity.entity_type.to_string(), "Sensor");
    assert!(entity.context.is_none());
    assert!(entity.scope.is_none());
    assert_eq!(entity.expires_at, None);
    assert!(entity.attributes.is_empty());
}

#[test]
fn the_entity_builder_carries_a_set_expiry() {
    let expires_at = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();

    let entity = NgsiLdEntity::builder()
        .id("urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap())
        .entity_type(NameBuf::new("Sensor").unwrap().into())
        .expires_at(Some(expires_at))
        .build();

    assert_eq!(entity.expires_at, Some(expires_at));
}

/// A `Sensor` carrying a `scope`, an entity `expiresAt`, and one `temperature` attribute.
fn scoped_expiring_entity() -> NgsiLdEntity {
    let mut attributes = Attributes::default();
    attributes.insert(
        NameBuf::new("temperature").unwrap(),
        NgsiLdAttributeWrapper::single(NgsiLdAttribute::Property(NgsiLdProperty::new(Value::try_from(json!(21.5)).unwrap()))),
    );
    NgsiLdEntity {
        context: None,
        id: "urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap(),
        entity_type: NameBuf::new("Sensor").unwrap().into(),
        scope: NgsiLdScope::from_scopes(vec![ScopeBuf::new("/Ljubljana").unwrap()]),
        expires_at: Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()),
        attributes,
        typings: Typings::default(),
    }
}

#[test]
fn an_entity_expires_at_serializes_after_the_scope_in_normalized_and_concise() {
    // The optional reserved members of clause 4.5.1 keep one fixed order in the entity map: `scope`,
    // then `expiresAt`, then the attributes.
    let entity = scoped_expiring_entity();

    for representation in [NgsiLdRepresentation::Normalized, NgsiLdRepresentation::Concise] {
        let serialized = serialize_entity(&entity, representation);
        let keys: Vec<&str> = serialized.as_object().unwrap().keys().map(String::as_str).collect();

        assert_eq!(keys, ["id", "type", "scope", "expiresAt", "temperature"], "in {representation:?}");
        assert_eq!(serialized["scope"], json!("/Ljubljana"));
        assert_eq!(serialized["expiresAt"], "2026-10-25T13:00:00Z");
    }
}

#[test]
fn a_simplified_entity_omits_its_scope_and_expires_at() {
    // Clause 4.5.4 admits only `@context`, `id`, `type`, and the attributes in the simplified
    // representation.
    let serialized = serialize_entity(&scoped_expiring_entity(), NgsiLdRepresentation::Simplified);
    let keys: Vec<&str> = serialized.as_object().unwrap().keys().map(String::as_str).collect();

    assert_eq!(keys, ["id", "type", "temperature"]);
}

#[test]
fn an_entity_without_a_scope_or_an_expiry_emits_neither_member() {
    let entity = NgsiLdEntity::new("urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Sensor").unwrap().into());

    for representation in [
        NgsiLdRepresentation::Normalized,
        NgsiLdRepresentation::Concise,
        NgsiLdRepresentation::Simplified,
    ] {
        let serialized = serialize_entity(&entity, representation);

        assert!(serialized.get("scope").is_none(), "in {representation:?}");
        assert!(serialized.get("expiresAt").is_none(), "in {representation:?}");
    }
}

#[test]
fn the_typings_of_an_entity_are_written_in_no_representation() {
    let mut entity = NgsiLdEntity::new("urn:ngsi-ld:Building:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Building").unwrap().into());
    entity.typings = Typings::of(Arc::new(Typing::new(
        entity.entity_type.clone(),
        DataModels::from(vec1![
            QualifiedDataModel::from_str("dataModel.Building/Building").unwrap(),
            QualifiedDataModel::from_str("dataModel.S4BLDG/Building").unwrap(),
        ]),
    )));

    for representation in [NgsiLdRepresentation::Normalized, NgsiLdRepresentation::Simplified] {
        let serialized = serialize_entity(&entity, representation);

        assert_eq!(serialized, json!({"id": "urn:ngsi-ld:Building:1", "type": "Building"}), "in {representation:?}");
    }
    assert_eq!(
        serde_json::to_value(&entity).unwrap(),
        json!({"id": "urn:ngsi-ld:Building:1", "type": "Building"})
    );
}
