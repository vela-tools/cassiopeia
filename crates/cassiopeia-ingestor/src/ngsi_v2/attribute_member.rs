use crate::null_members::present;
use serde_json::{Map, Value};

/// The member an attribute names its type by.
pub(super) const TYPE_MEMBER: &str = "type";

/// The member an attribute holds its value in.
pub(super) const VALUE_MEMBER: &str = "value";

/// The member an attribute holds its metadata in.
pub(super) const METADATA_MEMBER: &str = "metadata";

/// The member an attribute of a location type holds its value in as a `GeoJSON` geometry, when the
/// value gives one.
pub(super) const GEOMETRY_MEMBER: &str = "geometry";

/// A member of an entity as the record's `attributes` holds it, or `None` for a member that is no
/// attribute, since it is no object or has no text `type`.
///
/// The attribute keeps its `type`, its `value` unless it is `null`, and its `metadata` unless it has
/// none, each metadata as served. Nothing is `null`: NGSI-LD admits none (ETSI GS CIM 009 v1.9.1
/// clause 4.5.0), and a template that reads an absent member resolves to nothing. An attribute whose
/// value is `null` is still an attribute, so a mapping can tell one without a value from one the entity
/// does not have. Nothing is renamed, decoded or converted.
pub(super) fn attribute(served: Value) -> Option<Map<String, Value>> {
    let Value::Object(mut served) = served else {
        return None;
    };
    let kind @ Value::String(_) = served.remove(TYPE_MEMBER)? else {
        return None;
    };
    let mut attribute = Map::new();
    attribute.insert(TYPE_MEMBER.to_owned(), kind);
    if let Some(value) = served.remove(VALUE_MEMBER).and_then(present) {
        attribute.insert(VALUE_MEMBER.to_owned(), value);
    }
    match served.remove(METADATA_MEMBER).and_then(present) {
        Some(Value::Object(metadata)) if metadata.is_empty() => {}
        Some(metadata) => {
            attribute.insert(METADATA_MEMBER.to_owned(), metadata);
        }
        None => {}
    }
    Some(attribute)
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::attribute_member::attribute;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn read(served: Value) -> Option<Value> {
        attribute(served).map(Value::Object)
    }

    #[test]
    fn metadata_is_kept_as_served() {
        let served = json!({"type": "Number", "value": 22, "metadata": {"unitCode": {"type": "Text", "value": "GQ"}}});

        assert_eq!(read(served.clone()), Some(served));
    }

    #[test]
    fn a_null_value_leaves_the_attribute_without_a_value() {
        assert_eq!(read(json!({"type": "None", "value": null, "metadata": {}})), Some(json!({"type": "None"})));
    }

    #[test]
    fn empty_metadata_is_left_out() {
        assert_eq!(
            read(json!({"type": "Number", "value": 0.8, "metadata": {}})),
            Some(json!({"type": "Number", "value": 0.8}))
        );
        assert_eq!(read(json!({"type": "Number", "value": 0.8})), Some(json!({"type": "Number", "value": 0.8})));
    }

    #[test]
    fn a_metadata_null_value_is_left_out() {
        assert_eq!(
            read(json!({"type": "Text", "value": "a", "metadata": {"source": {"type": "Text", "value": null}}})),
            Some(json!({"type": "Text", "value": "a", "metadata": {"source": {"type": "Text"}}}))
        );
    }

    #[test]
    fn values_keep_their_json_type() {
        let structured = json!({"streetAddress": "Plaza de España", "addressLocality": "Madrid"});

        assert_eq!(
            read(json!({"type": "StructuredValue", "value": structured, "metadata": {}})),
            Some(json!({"type": "StructuredValue", "value": structured}))
        );
        assert_eq!(read(json!({"type": "Number", "value": 22})), Some(json!({"type": "Number", "value": 22})));
    }

    #[test]
    fn nothing_is_decoded() {
        assert_eq!(
            read(json!({"type": "Text", "value": "Sensor%20%3CA%3E"})),
            Some(json!({"type": "Text", "value": "Sensor%20%3CA%3E"}))
        );
    }

    #[test]
    fn a_member_that_is_no_object_or_has_no_text_type_is_no_attribute() {
        for served in [json!(5), json!({"value": 1}), json!({"type": 5, "value": 1}), json!(null), json!([1])] {
            assert_eq!(read(served.clone()), None, "{served}");
        }
    }
}
