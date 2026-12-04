use crate::ngsi_v2::{
    attribute_member::{GEOMETRY_MEMBER, VALUE_MEMBER, attribute},
    entity_member::{MemberPlace, member_place},
    ingest_losses::{MisshapenEntity, NgsiV2Losses, UnreadableLocation},
    location_reading::{LocationReading, location_reading},
};
use cassiopeia_common::collection::CollectionName;
use cassiopeia_ir::record::Record;
use cassiopeia_json_lines::line_number::LineNumber;
use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity_id::EntityId, location_type::LocationType};
use serde_json::{Map, Value};

/// The member an entity is identified by within its type.
const ID_MEMBER: &str = "id";

/// The member an entity names its type by.
const TYPE_MEMBER: &str = "type";

/// The members of one entity, sorted by where its record holds them.
#[derive(Default)]
struct SortedMembers {
    /// The entity's `id`, as served.
    id: Option<Value>,
    /// The entity's `type`, as served.
    kind: Option<Value>,
    /// The values of the builtin attributes, by name, in the order served.
    builtins: Map<String, Value>,
    /// The user's attributes, by name, in the order served.
    attributes: Map<String, Value>,
    /// The names of the members that are no attribute, in the order served.
    no_attributes: Vec<AttributeName>,
    /// The user's attributes of a location type whose value gives no geometry, with their types, in
    /// the order served.
    unreadable_locations: Vec<(AttributeName, LocationType)>,
}

impl SortedMembers {
    /// Adds the user's attribute `name`, read as `attribute`, with its value as a geometry when it is
    /// a location.
    fn add_attribute(&mut self, name: AttributeName, mut attribute: Map<String, Value>) {
        match location_reading(&attribute) {
            LocationReading::NoLocation => {}
            LocationReading::Geometry(geometry) => {
                attribute.insert(GEOMETRY_MEMBER.to_owned(), geometry);
            }
            LocationReading::Unreadable(location_type) => {
                // The loss names the attribute the record holds under the same name.
                self.unreadable_locations.push((name.clone(), location_type));
            }
        }
        self.attributes.insert(name.into(), Value::Object(attribute));
    }
}

/// The record of the entity served as `served` on line `line` of a snapshot read from `broker`, or
/// `None` when the entity has no text `id` and `type`.
///
/// The record holds the `broker`, the `entity`, with its `id` and `type` and the values of its builtin
/// attributes, and its `attributes`, each location among them with its value as a `geometry` when the
/// value gives one. Its collection is the entity's type, verbatim. What the record cannot hold, an
/// entity without a text `id` and `type` or a member that is no attribute, and every location whose
/// value gives no geometry, is counted in `losses`. An entity that gives no record counts once,
/// whatever its members.
pub(super) fn entity_record(broker: Value, line: LineNumber, served: Map<String, Value>, losses: &mut NgsiV2Losses) -> Option<Record> {
    let SortedMembers {
        id,
        kind,
        builtins,
        attributes,
        no_attributes,
        unreadable_locations,
    } = sorted_members(served);
    let (Some(Value::String(id)), Some(Value::String(kind))) = (id, kind) else {
        losses.misshapen_entity(MisshapenEntity::Unidentified { line });
        return None;
    };
    for member in no_attributes {
        losses.misshapen_entity(MisshapenEntity::NoAttribute { line, member });
    }
    for (attribute, location_type) in unreadable_locations {
        losses.unreadable_location(UnreadableLocation {
            line,
            // Each loss names its entity, whose id the record holds too.
            entity: EntityId::from(id.clone()),
            attribute,
            kind: location_type,
        });
    }
    // The type is both the record's collection and a member of its entity, and each owns its text.
    let collection = CollectionName::from(kind.as_str());
    let mut entity = Map::new();
    entity.insert(ID_MEMBER.to_owned(), Value::String(id));
    entity.insert(TYPE_MEMBER.to_owned(), Value::String(kind));
    entity.extend(builtins);
    let mut data = Map::new();
    data.insert("broker".to_owned(), broker);
    data.insert("entity".to_owned(), Value::Object(entity));
    data.insert("attributes".to_owned(), Value::Object(attributes));
    Some(Record::new(Some(collection), data))
}

/// The members of `served`, sorted by where the entity's record holds them.
fn sorted_members(served: Map<String, Value>) -> SortedMembers {
    let mut sorted = SortedMembers::default();
    for (name, member) in served {
        if name == ID_MEMBER {
            sorted.id = Some(member);
        } else if name == TYPE_MEMBER {
            sorted.kind = Some(member);
        } else {
            let name = AttributeName::from(name);
            if let Some(mut attribute) = attribute(member) {
                match member_place(&name, &attribute) {
                    MemberPlace::Entity => {
                        if let Some(value) = attribute.remove(VALUE_MEMBER) {
                            sorted.builtins.insert(name.into(), value);
                        }
                    }
                    MemberPlace::Attributes => sorted.add_attribute(name, attribute),
                }
            } else {
                sorted.no_attributes.push(name);
            }
        }
    }
    sorted
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::{
        entity_fixture::{e1, e2, e3, e5, served, shadowed_date_modified, shadowed_service_path},
        ingest_losses::{MisshapenEntity, NgsiV2Losses, UnreadableLocation},
        record_builder::entity_record,
    };
    use cassiopeia_common::collection::CollectionName;
    use cassiopeia_json_lines::line_number::LineNumber;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity_id::EntityId, location_type::LocationType};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn broker() -> Value {
        json!({"url": "https://orion.example.org/v2", "host": "orion.example.org", "tenant": "smartcity"})
    }

    /// The record data of the entity served as `entity`, with what reading it lost.
    fn record(entity: &str) -> (Option<Value>, NgsiV2Losses) {
        let mut losses = NgsiV2Losses::default();
        let record = entity_record(broker(), LineNumber::FIRST.next(), served(entity), &mut losses).map(|record| Value::Object(record.into_data()));
        (record, losses)
    }

    #[test]
    fn an_entity_becomes_one_record() {
        let (record, losses) = record(e1());

        assert_eq!(
            record,
            Some(json!({
                "broker": {"url": "https://orion.example.org/v2", "host": "orion.example.org", "tenant": "smartcity"},
                "entity": {
                    "id": "Madrid-28079004",
                    "type": "AirQualityObserved",
                    "servicePath": "/Madrid/Stations",
                    "dateCreated": "2026-11-02T08:00:00.000Z",
                    "dateModified": "2026-12-02T09:59:41.512Z"
                },
                "attributes": {
                    "NO2": {
                        "type": "Number",
                        "value": 22,
                        "metadata": {
                            "unitCode": {"type": "Text", "value": "GQ"},
                            "TimeInstant": {"type": "DateTime", "value": "2026-12-02T09:50:00.000Z"}
                        }
                    },
                    "location": {
                        "type": "geo:point",
                        "value": "40.4238, -3.7122",
                        "geometry": {"type": "Point", "coordinates": [-3.7122, 40.4238]}
                    },
                    "refDevice": {"type": "Relationship", "value": "d-17"},
                    "address": {"type": "StructuredValue", "value": {"streetAddress": "Plaza de España", "addressLocality": "Madrid"}},
                    "dateObserved": {"type": "DateTime", "value": "2026-12-02T09:50:00.000Z"}
                }
            }))
        );
        assert_eq!(losses, NgsiV2Losses::default());
    }

    #[test]
    fn a_record_is_labelled_with_its_entity_type() {
        let mut losses = NgsiV2Losses::default();

        let collections = [e1(), e3()]
            .map(|entity| entity_record(broker(), LineNumber::FIRST.next(), served(entity), &mut losses).and_then(|record| record.collection().clone()));

        assert_eq!(
            collections,
            [Some(CollectionName::from("AirQualityObserved")), Some(CollectionName::from("Device"))]
        );
    }

    #[test]
    fn a_type_with_spaces_and_punctuation_is_the_collection_verbatim() {
        let mut losses = NgsiV2Losses::default();

        let record = entity_record(broker(), LineNumber::FIRST.next(), served(r#"{"id":"a","type":"Camera Área-1"}"#), &mut losses).unwrap();

        assert_eq!(record.collection(), &Some(CollectionName::from("Camera Área-1")));
    }

    #[test]
    fn builtins_are_members_of_the_entity_and_not_attributes() {
        let (record, _) = record(e5());
        let record = record.unwrap();

        assert_eq!(
            record["entity"],
            json!({
                "id": "alert-7",
                "type": "Alert",
                "servicePath": "/",
                "dateCreated": "2026-12-02T09:00:00.000Z",
                "dateModified": "2026-12-02T09:00:00.000Z",
                "dateExpires": "2026-12-03T09:00:00.000Z"
            })
        );
        assert_eq!(record["attributes"], json!({"description": {"type": "Text", "value": "Road closed"}}));
    }

    #[test]
    fn a_users_attribute_named_like_a_builtin_is_an_attribute() {
        let (record, _) = record(shadowed_date_modified());
        let record = record.unwrap();

        assert_eq!(record["attributes"]["dateModified"]["value"], json!("2050-01-01T00:00:00.000Z"));
        assert_eq!(record["entity"].get("dateModified"), None);
        assert_eq!(record["entity"]["dateCreated"], json!("2026-11-02T08:00:00.000Z"));
    }

    #[test]
    fn a_users_service_path_attribute_is_an_attribute() {
        let (record, _) = record(shadowed_service_path());
        let record = record.unwrap();

        assert_eq!(record["attributes"]["servicePath"]["value"], json!("/elsewhere"));
        assert_eq!(record["entity"].get("servicePath"), None);
    }

    #[test]
    fn a_device_keeps_its_values_as_served() {
        let (record, _) = record(e3());
        let attributes = &record.unwrap()["attributes"];

        assert_eq!(attributes["comment"], json!({"type": "None"}));
        assert_eq!(attributes["batteryLevel"], json!({"type": "Number", "value": 0.8}));
        assert_eq!(attributes["name"]["value"], json!("Sensor%20%3CA%3E"));
        assert_eq!(attributes["temperature-max"], json!({"type": "Number", "value": 41.5}));
    }

    #[test]
    fn values_keep_their_json_type_and_metadata_is_kept_as_served() {
        let (record, _) = record(e1());
        let attributes = &record.unwrap()["attributes"];

        assert_eq!(attributes["NO2"]["metadata"]["unitCode"], json!({"type": "Text", "value": "GQ"}));
        assert_eq!(attributes["NO2"]["value"], json!(22));
        assert_eq!(
            attributes["address"]["value"],
            json!({"streetAddress": "Plaza de España", "addressLocality": "Madrid"})
        );
    }

    #[test]
    fn a_builtin_without_a_value_leaves_the_entity_without_it() {
        let (record, _) = record(r#"{"id":"a","type":"T","dateExpires":{"type":"DateTime","value":null,"metadata":{}}}"#);

        assert_eq!(record.unwrap()["entity"], json!({"id": "a", "type": "T"}));
    }

    #[test]
    fn an_entity_without_a_text_id_or_type_gives_no_record() {
        for entity in [r#"{"type":"T"}"#, r#"{"id":5,"type":"T"}"#, r#"{"id":"a"}"#, r#"{"id":"a","type":["T"]}"#] {
            let (record, losses) = record(entity);

            assert_eq!(record, None, "{entity}");
            assert_eq!(
                losses.misshapen_entities().named(),
                [MisshapenEntity::Unidentified {
                    line: LineNumber::FIRST.next()
                }]
            );
        }
    }

    #[test]
    fn a_member_that_is_no_attribute_is_left_out() {
        let (record, losses) = record(r#"{"id":"a","type":"T","x":5,"y":{"value":1},"z":{"type":"Number","value":2}}"#);

        assert_eq!(record.unwrap()["attributes"], json!({"z": {"type": "Number", "value": 2}}));
        assert_eq!(losses.misshapen_entities().total(), 2);
        assert_eq!(
            losses.misshapen_entities().named(),
            [MisshapenEntity::NoAttribute {
                line: LineNumber::FIRST.next(),
                member: AttributeName::from("x".to_owned())
            }]
        );
    }

    #[test]
    fn an_unidentified_entity_counts_once_whatever_its_members() {
        let (_, losses) = record(r#"{"type":"T","x":5}"#);

        assert_eq!(losses.misshapen_entities().total(), 1);
    }

    #[test]
    fn a_geo_json_location_gains_its_value_as_its_geometry() {
        let (record, losses) = record(e2());

        assert_eq!(
            record.unwrap()["attributes"]["location"],
            json!({
                "type": "geo:json",
                "value": {"type": "Point", "coordinates": [-3.6823, 40.4215]},
                "geometry": {"type": "Point", "coordinates": [-3.6823, 40.4215]}
            })
        );
        assert_eq!(losses, NgsiV2Losses::default());
    }

    #[test]
    fn a_location_that_gives_no_geometry_keeps_its_type_and_value_and_is_counted_naming_its_entity() {
        for entity in [
            r#"{"id":"Zone-11","type":"Zone","location":{"type":"geo:point","value":"40.4238","metadata":{}}}"#,
            r#"{"location":{"type":"geo:point","value":"40.4238","metadata":{}},"type":"Zone","id":"Zone-11"}"#,
        ] {
            let (record, losses) = record(entity);

            assert_eq!(
                record.unwrap()["attributes"],
                json!({"location": {"type": "geo:point", "value": "40.4238"}}),
                "{entity}"
            );
            assert_eq!(
                losses.unreadable_locations().named(),
                [UnreadableLocation {
                    line: LineNumber::FIRST.next(),
                    entity: EntityId::from("Zone-11".to_owned()),
                    attribute: AttributeName::from("location".to_owned()),
                    kind: LocationType::GeoPoint
                }],
                "{entity}"
            );
            assert_eq!(losses.misshapen_entities().total(), 0, "{entity}");
        }
    }

    #[test]
    fn a_null_location_keeps_its_type_and_is_counted() {
        let (record, losses) = record(r#"{"id":"Zone-24","type":"Zone","location":{"type":"geo:json","value":null,"metadata":{}}}"#);

        assert_eq!(record.unwrap()["attributes"], json!({"location": {"type": "geo:json"}}));
        assert_eq!(losses.unreadable_locations().total(), 1);
    }

    #[test]
    fn an_unidentified_entity_with_a_location_that_gives_no_geometry_counts_once() {
        let (record, losses) = record(r#"{"type":"Zone","location":{"type":"geo:point","value":"91, 0"}}"#);

        assert_eq!(record, None);
        assert_eq!(losses.misshapen_entities().total(), 1);
        assert_eq!(losses.unreadable_locations().total(), 0);
    }

    #[test]
    fn a_builtin_is_never_read_as_a_location() {
        let (record, losses) = record(r#"{"id":"a","type":"T","dateExpires":{"type":"geo:point","value":"91, 0","metadata":{}}}"#);

        assert_eq!(record.unwrap()["entity"], json!({"id": "a", "type": "T", "dateExpires": "91, 0"}));
        assert_eq!(losses, NgsiV2Losses::default());
    }
}
