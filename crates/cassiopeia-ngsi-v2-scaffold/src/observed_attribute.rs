use crate::{
    object_type_metadata::{OBJECT_TYPE, ObjectTypeMetadata},
    observed_time::ObservedTime,
    observed_values::ObservedValues,
};
use cassiopeia_ngsi_v2::{
    attribute_type::AttributeType,
    metadata_name::MetadataName,
    served_member::{METADATA_MEMBER, TYPE_MEMBER, VALUE_MEMBER},
};
use indexmap::IndexMap;
use serde_json::{Map, Value};

/// What was seen of one attribute across the entities of a type: its types and values, its
/// metadata in the order first seen, which metadata carried its observed time, and the type its
/// `objectType` metadata named.
///
/// It is filled one entity at a time, from the attribute as a record holds it, and keeps only what
/// the rules decide by, never the values themselves. The broker's listing of its entity types adds
/// the types it found, and makes up an attribute no entity carried from its types alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservedAttribute {
    /// Its types and what its values were.
    values: ObservedValues,
    /// Each of its metadata, with its types and what its values were, in the order first seen.
    metadata: IndexMap<MetadataName, ObservedValues>,
    /// Which metadata carried its observed time.
    time: ObservedTime,
    /// The type its `objectType` metadata named.
    object_type: ObjectTypeMetadata,
}

impl ObservedAttribute {
    /// What the broker's listing tells of an attribute no entity carried: the types `types`, and no
    /// value and no metadata.
    pub(crate) fn listed(types: Vec<AttributeType>) -> ObservedAttribute {
        ObservedAttribute {
            values: ObservedValues::listed(types),
            ..ObservedAttribute::default()
        }
    }

    /// Adds each of `types` the broker's listing found under the attribute that was not yet seen.
    pub(crate) fn add_listed(&mut self, types: Vec<AttributeType>) {
        self.values.add_listed(types);
    }

    /// Adds what one entity served of the attribute, read as a record holds it (see
    /// [`attribute`](cassiopeia_ngsi_v2::entity::attribute_member::attribute)).
    pub(crate) fn observe(&mut self, mut attribute: Map<String, Value>) {
        self.values
            .observe(attribute.get(TYPE_MEMBER).and_then(Value::as_str), attribute.get(VALUE_MEMBER));
        let Some(Value::Object(metadata)) = attribute.remove(METADATA_MEMBER) else {
            return;
        };
        self.time.observe(&metadata);
        for (name, member) in metadata {
            // A metadata that is no object holds no value a template could read.
            let Value::Object(member) = member else {
                continue;
            };
            let value = member.get(VALUE_MEMBER);
            if name == OBJECT_TYPE
                && let Some(value) = value
            {
                self.object_type.observe(value);
            }
            self.metadata
                .entry(MetadataName::from(name))
                .or_default()
                .observe(member.get(TYPE_MEMBER).and_then(Value::as_str), value);
        }
    }

    /// Its types and what its values were.
    #[must_use]
    pub const fn values(&self) -> &ObservedValues {
        &self.values
    }

    /// Each of its metadata, in the order first seen.
    #[must_use]
    pub const fn metadata(&self) -> &IndexMap<MetadataName, ObservedValues> {
        &self.metadata
    }

    /// Which metadata carried its observed time.
    #[must_use]
    pub const fn time(&self) -> ObservedTime {
        self.time
    }

    /// The type its `objectType` metadata named.
    #[must_use]
    pub const fn object_type(&self) -> &ObjectTypeMetadata {
        &self.object_type
    }
}

#[cfg(test)]
mod tests {
    use crate::{object_type_metadata::ObjectTypeMetadata, observed_attribute::ObservedAttribute, observed_time::ObservedAtSource};
    use cassiopeia_ngsi_ld::entity::type_name::TypeName;
    use cassiopeia_ngsi_v2::metadata_name::MetadataName;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn observed(served: &[Value]) -> ObservedAttribute {
        let mut attribute = ObservedAttribute::default();
        for served in served {
            let Value::Object(served) = served.clone() else {
                panic!("expected an object");
            };
            attribute.observe(served);
        }
        attribute
    }

    #[test]
    fn metadata_is_kept_in_the_order_first_seen_with_its_types() {
        let attribute = observed(&[
            json!({"type": "Number", "value": 22, "metadata": {"unitCode": {"type": "Text", "value": "GQ"}}}),
            json!({"type": "Number", "value": 31, "metadata": {"accuracy": {"type": "Number", "value": 0.5}, "unitCode": {"type": "Text", "value": "GQ"}}}),
        ]);

        assert_eq!(
            attribute.metadata().keys().map(MetadataName::as_str).collect::<Vec<_>>(),
            ["unitCode", "accuracy"]
        );
        assert_eq!(attribute.metadata()[1].types().len(), 1);
    }

    #[test]
    fn the_observed_time_and_the_object_type_are_read_from_the_metadata() {
        let attribute = observed(&[json!({
            "type": "Relationship",
            "value": "d-17",
            "metadata": {"TimeInstant": {"type": "DateTime", "value": "2026-12-02T09:50:00.000Z"}, "objectType": {"type": "Text", "value": "Device"}}
        })]);

        assert_eq!(attribute.time().source(), ObservedAtSource::TimeInstant);
        assert_eq!(attribute.object_type(), &ObjectTypeMetadata::One(TypeName::new("Device").unwrap()));
    }

    #[test]
    fn a_metadata_that_is_no_object_is_left_out() {
        let attribute = observed(&[Value::Object(Map::from_iter([
            ("type".to_owned(), json!("Number")),
            ("metadata".to_owned(), json!({"odd": 5})),
        ]))]);

        assert!(attribute.metadata().is_empty());
    }
}
