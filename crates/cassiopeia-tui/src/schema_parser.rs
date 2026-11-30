use crate::{
    attribute_kind::classify_attribute_kind,
    constraint::node_constraints,
    editor::{
        EditorAttribute,
        editor_reading::{EditorReading, reads_geometry},
        editor_role::EditorRole,
        node_shape::NodeShape,
    },
    schema_node_details::SchemaNodeDetails,
    screen::wizard::{editor_key::EditorKey, node_path::NodePath},
};
use cassiopeia_geometry::geometry::GeometryKind;
use cassiopeia_mapping::conversion::reading_name::ReadingName;
use cassiopeia_ngsi_ld::{
    entity::{attribute::NgsiLdAttributeKind, reserved_member::is_reserved_member},
    value::types::TemporalValueType,
};
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use strum::IntoEnumIterator;

/// A Smart Data Model JSON Schema parsed into an editable attribute tree.
pub struct ParsedSchema {
    /// The top-level attributes, keyed by their editing-tree key.
    pub attributes: IndexMap<EditorKey, EditorAttribute>,

    /// The names the schema marks required at the top level.
    pub required: HashSet<String>,

    /// The detail facts for every node, keyed by its path from the root.
    pub details: HashMap<NodePath, SchemaNodeDetails>,
}

/// Parses a dereferenced Smart Data Model schema into an editable tree of attributes.
#[must_use]
pub fn parse_schema(schema: &Value) -> ParsedSchema {
    let mut attributes = IndexMap::new();
    let mut required = HashSet::new();
    let mut details = HashMap::new();

    parse_node_recursive(schema, &mut attributes, &mut required, &mut details, &NodePath::new(), EditorRole::Attribute);

    ParsedSchema { attributes, required, details }
}

/// Parses the properties of `schema`, the node at `path`, into `map`, each in `role`: the
/// attributes of the entity, or the members of an object.
fn parse_node_recursive(
    schema: &Value,
    map: &mut IndexMap<EditorKey, EditorAttribute>,
    req_set: &mut HashSet<String>,
    details_map: &mut HashMap<NodePath, SchemaNodeDetails>,
    path: &NodePath,
    role: EditorRole,
) {
    if !path.is_empty() {
        let description = schema
            .get("description")
            .and_then(|value| value.as_str())
            .unwrap_or("No description provided.")
            .replace("Property. ", "")
            .replace("Relationship. ", "")
            .replace("Model:", "\nModel:");

        let data_type = schema.get("type").and_then(|value| value.as_str()).unwrap_or("Mixed/Complex").to_string();

        details_map.insert(
            // The details own the path they are keyed by, apart from the borrowed one the walk descends.
            path.clone(),
            SchemaNodeDetails {
                description,
                data_type,
                required: false,
                constraints: node_constraints(schema),
            },
        );
    }

    if let Some(requirements) = schema.get("required").and_then(|value| value.as_array()) {
        for requirement in requirements {
            if let Some(name) = requirement.as_str()
                && path.is_empty()
            {
                req_set.insert(name.to_string());
            }
        }
    }

    if let Some(properties) = schema.get("properties").and_then(|value| value.as_object()) {
        for (key, sub_schema) in properties {
            if is_reserved_member(key) {
                continue;
            }

            // The schema owns its property names; the key is the editing tree's own copy.
            let child_key = EditorKey::SchemaField(key.clone());
            // The tree owns its keys and the path owns its segments, so each takes its own copy.
            let child_path = path.child(child_key.clone());
            let attribute = match sub_schema.get("oneOf").and_then(|value| value.as_array()) {
                Some(options) => parse_choice(sub_schema, options, details_map, &child_path, role),
                None => parse_attribute(sub_schema, classify_attribute_kind(sub_schema), details_map, &child_path, role),
            };
            map.insert(child_key, attribute);
        }
    }

    if let Some(all_of) = schema.get("allOf").and_then(|value| value.as_array()) {
        for sub in all_of {
            parse_node_recursive(sub, map, req_set, details_map, path, role);
        }
    }
}

/// The `oneOf` choice `schema` declares at `path`, one child per option of `options`, each in
/// `role`, as the choice is written in its place.
fn parse_choice(
    schema: &Value,
    options: &[Value],
    details_map: &mut HashMap<NodePath, SchemaNodeDetails>,
    path: &NodePath,
    role: EditorRole,
) -> EditorAttribute {
    parse_node_recursive(schema, &mut IndexMap::new(), &mut HashSet::new(), details_map, path, role);

    let mut choice = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::OneOf, EditorReading::AsRead);
    for (index, option) in options.iter().enumerate() {
        let position = u32::try_from(index + 1).unwrap_or(u32::MAX);
        let title = option
            .get("title")
            .and_then(|value| value.as_str())
            .map_or_else(|| format!("Choice {position}"), str::to_string);
        let option_key = EditorKey::OneOfOption { index: position, title };
        // The choice owns its key and the path owns its segments, so each takes its own copy.
        let option_path = path.child(option_key.clone());
        let attribute = parse_attribute(option, option_kind(option), details_map, &option_path, role);
        choice.children.insert(option_key, attribute);
    }
    choice
}

/// The attribute type of one `oneOf` option: a geometry for a title naming a geometry type, a
/// relationship for a description saying so, and otherwise the type the option's schema describes.
fn option_kind(option: &Value) -> NgsiLdAttributeKind {
    let kind = classify_attribute_kind(option);
    let Some(title) = option.get("title").and_then(|value| value.as_str()) else {
        return kind;
    };
    let description = option.get("description").and_then(|value| value.as_str()).unwrap_or("");
    if ["Point", "LineString", "Polygon", "Multi"].iter().any(|geometry| title.contains(geometry)) {
        NgsiLdAttributeKind::GeoProperty
    } else if description.contains("Relationship") {
        NgsiLdAttributeKind::Relationship
    } else {
        kind
    }
}

/// The attribute of `kind`, in `role`, that `schema` describes at `path`, with its members when it
/// is an object assembled from them.
fn parse_attribute(
    schema: &Value,
    kind: NgsiLdAttributeKind,
    details_map: &mut HashMap<NodePath, SchemaNodeDetails>,
    path: &NodePath,
    role: EditorRole,
) -> EditorAttribute {
    let offered = role.offered(kind);
    let assembled = schema.get("properties").is_some_and(Value::is_object) && offered.contains(&EditorReading::Named(ReadingName::Object));
    let mut children = IndexMap::new();
    if assembled {
        parse_node_recursive(schema, &mut children, &mut HashSet::new(), details_map, path, EditorRole::Member);
    } else {
        parse_node_recursive(schema, &mut IndexMap::new(), &mut HashSet::new(), details_map, path, role);
    }

    let reading = if assembled {
        EditorReading::AsRead
    } else {
        schema_reading(schema)
            .filter(|reading| offered.contains(reading))
            .unwrap_or(EditorReading::AsRead)
    };
    let shape = if assembled { NodeShape::Object } else { NodeShape::Sourced };
    let mut attribute = EditorAttribute::new(kind, shape, reading);
    attribute.children = children;
    attribute.geometry = geometry_title(schema).filter(|_| role == EditorRole::Attribute && reads_geometry(kind, reading));
    attribute
}

/// The reading the JSON type and format of `schema` describe, before the attribute's type decides
/// whether it is offered.
fn schema_reading(schema: &Value) -> Option<EditorReading> {
    match schema.get("type").and_then(|value| value.as_str())? {
        "string" => Some(match schema.get("format").and_then(|value| value.as_str()) {
            Some("date-time") => EditorReading::Time(TemporalValueType::DateTime),
            Some("date") => EditorReading::Time(TemporalValueType::Date),
            Some("time") => EditorReading::Time(TemporalValueType::Time),
            Some("uri" | "iri") => EditorReading::Named(ReadingName::Iri),
            // `format` is an open string vocabulary; any other value is a plain string.
            Some(_) | None => EditorReading::Named(ReadingName::String),
        }),
        "number" => Some(EditorReading::Named(ReadingName::Number)),
        "integer" => Some(EditorReading::Named(ReadingName::Integer)),
        "boolean" => Some(EditorReading::Named(ReadingName::Boolean)),
        "array" => Some(EditorReading::Named(ReadingName::Array)),
        "object" => Some(EditorReading::Named(ReadingName::Object)),
        // `type` is an open string vocabulary; anything else describes no reading.
        _other => None,
    }
}

/// The geometry type a `GeoJSON <Kind>` title names, such as `GeoJSON Polygon`.
fn geometry_title(schema: &Value) -> Option<GeometryKind> {
    let kind = schema.get("title").and_then(|value| value.as_str())?.strip_prefix("GeoJSON ")?;
    GeometryKind::iter().find(|geometry| geometry.to_string() == kind)
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{EditorAttribute, editor_reading::EditorReading, node_shape::NodeShape},
        schema_parser::parse_schema,
        screen::wizard::editor_key::EditorKey,
    };
    use cassiopeia_geometry::geometry::GeometryKind;
    use cassiopeia_mapping::conversion::reading_name::ReadingName;
    use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn field(name: &str) -> EditorKey {
        EditorKey::SchemaField(name.to_string())
    }

    /// The attribute the wizard derives for the one schema property `node`.
    fn derived(node: &Value) -> EditorAttribute {
        let mut parsed = parse_schema(&json!({"properties": {"field": node}}));
        parsed.attributes.swap_remove(&field("field")).expect("the one property parses to an attribute")
    }

    /// The type and reading the wizard derives for the one schema property `node`.
    fn typed(node: &Value) -> (NgsiLdAttributeKind, EditorReading) {
        let attribute = derived(node);
        (attribute.attribute_type, attribute.reading)
    }

    #[test]
    fn required_top_level_fields_are_recorded() {
        let schema = json!({
            "required": ["temperature"],
            "properties": {"temperature": {"type": "number"}},
        });

        let parsed = parse_schema(&schema);

        assert!(parsed.required.contains("temperature"));
    }

    #[test]
    fn identity_fields_are_skipped() {
        let schema = json!({"properties": {"id": {"type": "string"}, "type": {"type": "string"}, "name": {"type": "string"}}});

        let parsed = parse_schema(&schema);

        assert!(!parsed.attributes.contains_key(&field("id")));
        assert!(!parsed.attributes.contains_key(&field("type")));
        assert!(parsed.attributes.contains_key(&field("name")));
    }

    #[test]
    fn a_relationship_is_detected_from_its_description_and_reads_as_read() {
        assert_eq!(
            typed(&json!({"type": "string", "description": "Relationship. Points at a road."})),
            (NgsiLdAttributeKind::Relationship, EditorReading::AsRead)
        );
    }

    #[test]
    fn a_list_relationship_reads_as_read() {
        assert_eq!(
            typed(&json!({"type": "array", "items": {"anyOf": [{"type": "string", "format": "uri"}]}})),
            (NgsiLdAttributeKind::ListRelationship, EditorReading::AsRead)
        );
    }

    #[test]
    fn a_property_reads_as_its_json_type_names() {
        for (node, reading) in [
            (json!({"type": "number"}), EditorReading::Named(ReadingName::Number)),
            (json!({"type": "integer"}), EditorReading::Named(ReadingName::Integer)),
            (json!({"type": "boolean"}), EditorReading::Named(ReadingName::Boolean)),
            (json!({"type": "string"}), EditorReading::Named(ReadingName::String)),
            (json!({"type": "string", "format": "email"}), EditorReading::Named(ReadingName::String)),
            (json!({"type": "array"}), EditorReading::Named(ReadingName::Array)),
        ] {
            assert_eq!(typed(&node), (NgsiLdAttributeKind::Property, reading), "{node}");
        }
    }

    #[test]
    fn a_time_formatted_string_reads_as_the_time_its_value_type_names() {
        for (format, time) in [
            ("date-time", TemporalValueType::DateTime),
            ("date", TemporalValueType::Date),
            ("time", TemporalValueType::Time),
        ] {
            assert_eq!(
                typed(&json!({"type": "string", "format": format})),
                (NgsiLdAttributeKind::Property, EditorReading::Time(time)),
                "{format}"
            );
        }
    }

    #[test]
    fn a_uri_formatted_string_reads_as_an_iri() {
        for format in ["uri", "iri"] {
            assert_eq!(
                typed(&json!({"type": "string", "format": format})),
                (NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::Iri)),
                "{format}"
            );
        }
    }

    #[test]
    fn a_reading_the_type_does_not_offer_is_dropped() {
        assert_eq!(
            typed(&json!({"type": "string", "description": "JsonProperty. A payload."})),
            (NgsiLdAttributeKind::JsonProperty, EditorReading::AsRead)
        );
        assert_eq!(
            typed(&json!({"type": "string", "description": "LanguageProperty. A name."})),
            (NgsiLdAttributeKind::LanguageProperty, EditorReading::AsRead)
        );
        assert_eq!(
            typed(&json!({"type": "string", "description": "VocabProperty. A level."})),
            (NgsiLdAttributeKind::VocabProperty, EditorReading::AsRead)
        );
        assert_eq!(
            typed(&json!({"type": "array", "description": "ListProperty. Codes."})),
            (NgsiLdAttributeKind::ListProperty, EditorReading::AsRead)
        );
    }

    #[test]
    fn a_reading_the_type_offers_is_kept() {
        assert_eq!(
            typed(&json!({"type": "object", "description": "JsonProperty. A payload."})),
            (NgsiLdAttributeKind::JsonProperty, EditorReading::Named(ReadingName::Object))
        );
        assert_eq!(
            typed(&json!({"type": "string", "format": "uri", "description": "VocabProperty. A term."})),
            (NgsiLdAttributeKind::VocabProperty, EditorReading::Named(ReadingName::Iri))
        );
    }

    #[test]
    fn an_object_with_properties_is_assembled_from_its_members() {
        let address = derived(&json!({
            "type": "object",
            "properties": {"streetAddress": {"type": "string"}, "postalCode": {"type": "string", "format": "date"}},
        }));

        assert_eq!(address.shape, NodeShape::Object);
        assert_eq!(address.reading, EditorReading::AsRead);
        assert_eq!(
            address.children.keys().map(ToString::to_string).collect::<Vec<_>>(),
            ["streetAddress", "postalCode"]
        );
        assert_eq!(address.children[&field("streetAddress")].reading, EditorReading::Named(ReadingName::String));
        assert_eq!(address.children[&field("postalCode")].reading, EditorReading::AsRead);
    }

    #[test]
    fn a_coordinates_object_is_a_geo_property_keeping_its_geometry_type() {
        let location = derived(&json!({"type": "object", "properties": {"coordinates": {"type": "array"}}}));

        assert_eq!(
            (location.attribute_type, location.shape, location.reading, location.geometry),
            (NgsiLdAttributeKind::GeoProperty, NodeShape::Sourced, EditorReading::AsRead, None)
        );
        assert!(location.children.is_empty());
    }

    #[test]
    fn a_oneof_property_becomes_a_choice_with_one_typed_option_per_choice() {
        let schema = json!({
            "properties": {
                "location": {
                    "oneOf": [
                        {"title": "GeoJSON Point"},
                        {"title": "GeoJSON Polygon"},
                    ],
                },
            },
        });

        let parsed = parse_schema(&schema);
        let choice = &parsed.attributes[&field("location")];

        assert_eq!(choice.shape, NodeShape::OneOf);
        assert_eq!(choice.children.len(), 2);
        assert!(choice.children.keys().all(EditorKey::is_one_of_option));
        assert_eq!(choice.children.keys().next().unwrap().to_string(), "Option 1 - GeoJSON Point");
    }

    #[test]
    fn a_geojson_option_is_a_geo_property_of_the_geometry_type_its_title_names() {
        let parsed = parse_schema(&json!({
            "properties": {"location": {"oneOf": [{"title": "GeoJSON Point"}, {"title": "GeoJSON Polygon"}]}},
        }));
        let options: Vec<(NgsiLdAttributeKind, Option<GeometryKind>)> = parsed.attributes[&field("location")]
            .children
            .values()
            .map(|option| (option.attribute_type, option.geometry))
            .collect();

        assert_eq!(
            options,
            [
                (NgsiLdAttributeKind::GeoProperty, Some(GeometryKind::Point)),
                (NgsiLdAttributeKind::GeoProperty, Some(GeometryKind::Polygon)),
            ]
        );
    }

    #[test]
    fn a_oneof_option_retyped_as_a_relationship_reads_as_read() {
        let parsed = parse_schema(&json!({
            "properties": {
                "owner": {
                    "oneOf": [{"title": "Reference", "type": "string", "description": "Relationship. The owner."}],
                },
            },
        }));
        let option = parsed.attributes[&field("owner")].children.values().next().unwrap();

        assert_eq!(
            (option.attribute_type, option.reading),
            (NgsiLdAttributeKind::Relationship, EditorReading::AsRead)
        );
    }
}
