use crate::{
    editor::{
        EditorAttribute,
        editor_reading::{EditorReading, reads_geometry},
        editor_role::EditorRole,
        node_shape::NodeShape,
    },
    screen::wizard::{editor_field::EditorField, editor_key::EditorKey},
};
use cassiopeia_geometry::geometry::GeometryKind;
use cassiopeia_mapping::{conversion::reading_name::ReadingName, template::TemplateSource};
use cassiopeia_mapping_v5::{
    key_class::{Directive, KeyClass, classify, value_member},
    time_value_type::holds_time,
};
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use indexmap::IndexMap;
use std::iter::once;
use strum::IntoEnumIterator;

/// The attribute types the editor cycles through, in display order.
const TYPES: [NgsiLdAttributeKind; 8] = [
    NgsiLdAttributeKind::Property,
    NgsiLdAttributeKind::Relationship,
    NgsiLdAttributeKind::GeoProperty,
    NgsiLdAttributeKind::ListRelationship,
    NgsiLdAttributeKind::LanguageProperty,
    NgsiLdAttributeKind::VocabProperty,
    NgsiLdAttributeKind::ListProperty,
    NgsiLdAttributeKind::JsonProperty,
];

/// The readings a schema-derived `Property` read as a number may switch between.
const NUMBERS: [EditorReading; 2] = [EditorReading::Named(ReadingName::Number), EditorReading::Named(ReadingName::Integer)];

/// The direction the editor cycles a selectable field, driven by the left/right arrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleDirection {
    /// Move to the previous option, wrapping to the last.
    Previous,
    /// Move to the next option, wrapping to the first.
    Next,
}

impl CycleDirection {
    /// The option of `options` one place from `current` in this direction, wrapping around, or the
    /// first option when `current` is none of them.
    fn step<T: Copy + PartialEq>(self, options: &[T], current: T) -> Option<T> {
        let count = options.len();
        let next = match options.iter().position(|option| *option == current) {
            None => 0,
            Some(index) => match self {
                CycleDirection::Next => (index + 1) % count,
                CycleDirection::Previous => (index + count - 1) % count,
            },
        };
        options.get(next).copied()
    }
}

/// Whether the schema fixes an attribute's name and type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaLock {
    /// The attribute is in the tree under its name: its name and type are fixed, and a `Property`
    /// keeps the reading its schema type gives, a number switching only between `number` and
    /// `integer`.
    Locked,
    /// The attribute is new, or a `oneOf` option, and every field is free.
    Unlocked,
}

/// The editing state of the attribute editor screen: the field values, which field holds focus, and
/// what fixes the fields whose shape is not the user's to choose.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeEditorState {
    /// The attribute name being typed. Pre-validation text, validated into a name only at save.
    pub name: String,
    /// The attribute type.
    pub attribute_type: NgsiLdAttributeKind,
    /// How the value is read.
    pub reading: EditorReading,
    /// The geometry type a value read as a geometry is built as, or `None` to keep its own.
    pub geometry: Option<GeometryKind>,
    /// The committed source templates, each shown as a tag.
    pub source_parts: Vec<String>,
    /// The source template currently being typed, before it is committed as a tag.
    pub source_input: String,
    /// The relationship target model being typed. Pre-validation text, validated at save.
    pub target_entity: String,
    /// Which field holds focus.
    pub focus: EditorField,
    /// The tree key of the attribute being edited, or `None` for a brand-new attribute.
    pub original_key: Option<EditorKey>,
    /// Whether the attribute is an attribute of the entity or a member of an object.
    pub role: EditorRole,
    /// What the attribute is built from; an object or a `oneOf` choice is a container, whose reading
    /// is locked to the value as read and whose type is one that reads an object.
    pub shape: NodeShape,
    /// Whether the schema fixes the name and type.
    pub lock: SchemaLock,
}

impl AttributeEditorState {
    /// A blank editor for a brand-new attribute in `role`.
    #[must_use]
    pub const fn adding(role: EditorRole) -> AttributeEditorState {
        AttributeEditorState {
            name: String::new(),
            attribute_type: NgsiLdAttributeKind::Property,
            reading: EditorReading::AsRead,
            geometry: None,
            source_parts: Vec::new(),
            source_input: String::new(),
            target_entity: String::new(),
            focus: EditorField::Name,
            original_key: None,
            role,
            shape: NodeShape::Sourced,
            lock: SchemaLock::Unlocked,
        }
    }

    /// An editor pre-filled from `attribute`, keyed `key` in the tree, in `role`. A `oneOf` option
    /// is free; any other attribute keeps the name and type it has.
    #[must_use]
    pub fn editing(key: &EditorKey, attribute: &EditorAttribute, role: EditorRole) -> AttributeEditorState {
        AttributeEditorState {
            name: key.to_string(),
            attribute_type: attribute.attribute_type,
            reading: attribute.reading,
            geometry: attribute.geometry,
            source_parts: attribute.source.iter().map(|part| part.as_str().to_owned()).collect(),
            source_input: String::new(),
            target_entity: attribute.target_entity.clone().unwrap_or_default(),
            focus: EditorField::Name,
            // The editor names the attribute it edits apart from the tree holding it.
            original_key: Some(key.clone()),
            role,
            shape: attribute.shape,
            lock: if key.is_one_of_option() { SchemaLock::Unlocked } else { SchemaLock::Locked },
        }
    }

    /// The fields shown, in order: a member's name, reading and value; an attribute's name and type,
    /// its reading when its type reads one, its geometry type when it reads a geometry, its value
    /// member, and a relationship's target.
    #[must_use]
    pub fn fields(&self) -> Vec<EditorField> {
        if self.role == EditorRole::Member {
            return vec![EditorField::Name, EditorField::Reading, EditorField::Value];
        }
        let kind = self.attribute_type;
        let reads = classify(kind, "as") == KeyClass::Directive(Directive::As) || holds_time(kind);
        [
            Some(EditorField::Name),
            Some(EditorField::Type),
            reads.then_some(EditorField::Reading),
            self.shows_geometry().then_some(EditorField::Geometry),
            Some(EditorField::Value),
            takes_target(kind).then_some(EditorField::Target),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The field one place from the focused one in `direction`, wrapping around.
    #[must_use]
    pub fn next_field(&self, direction: CycleDirection) -> EditorField {
        direction.step(&self.fields(), self.focus).unwrap_or(EditorField::Name)
    }

    /// The title of the value field: a member's value, or the value member of the attribute's type.
    #[must_use]
    pub const fn value_title(&self) -> &'static str {
        match self.role {
            EditorRole::Member => "value",
            EditorRole::Attribute => value_member(self.attribute_type),
        }
    }

    /// The label of the geometry type.
    #[must_use]
    pub fn geometry_label(&self) -> String {
        self.geometry.map_or_else(|| "None (keeps its type)".to_owned(), |kind| kind.to_string())
    }

    /// Whether the attribute reads its value as a geometry, so its geometry type is shown.
    fn shows_geometry(&self) -> bool {
        self.role == EditorRole::Attribute && reads_geometry(self.attribute_type, self.reading)
    }

    /// The types the attribute may take: any, or, for a container, those that read an object.
    fn types(&self) -> Vec<NgsiLdAttributeKind> {
        TYPES
            .into_iter()
            .filter(|kind| !self.shape.is_container() || EditorRole::Attribute.offered(*kind).contains(&EditorReading::Named(ReadingName::Object)))
            .collect()
    }

    /// The readings the attribute may switch between: one, the value as read, for a container; a
    /// schema-derived `Property` keeps its reading, a number switching between `number` and
    /// `integer`; any other attribute those its role and type are offered.
    #[must_use]
    pub fn readings(&self) -> Vec<EditorReading> {
        if self.shape.is_container() {
            return vec![EditorReading::AsRead];
        }
        match (self.lock, self.role, self.attribute_type) {
            (SchemaLock::Locked, EditorRole::Attribute, NgsiLdAttributeKind::Property) if NUMBERS.contains(&self.reading) => NUMBERS.to_vec(),
            (SchemaLock::Locked, EditorRole::Attribute, NgsiLdAttributeKind::Property) => vec![self.reading],
            (SchemaLock::Locked | SchemaLock::Unlocked, EditorRole::Attribute | EditorRole::Member, kind) => self.role.offered(kind),
        }
    }

    /// Whether the schema fixes the name and type, as it does unless the attribute is free.
    #[must_use]
    pub const fn is_schema_locked(&self) -> bool {
        matches!(self.lock, SchemaLock::Locked)
    }

    /// Cycles the focused field in `direction`: the type, the reading, or the geometry type.
    pub fn cycle(&mut self, direction: CycleDirection) {
        match self.focus {
            EditorField::Type if !self.is_schema_locked() => {
                if let Some(kind) = direction.step(&self.types(), self.attribute_type) {
                    self.set_type(kind);
                }
            }
            EditorField::Reading => {
                if let Some(reading) = direction.step(&self.readings(), self.reading) {
                    self.set_reading(reading);
                }
            }
            EditorField::Geometry => {
                let options: Vec<Option<GeometryKind>> = once(None).chain(GeometryKind::iter().map(Some)).collect();
                if let Some(geometry) = direction.step(&options, self.geometry) {
                    self.geometry = geometry;
                }
            }
            EditorField::Type | EditorField::Name | EditorField::Value | EditorField::Target => {}
        }
    }

    /// Sets the type to `kind`, dropping a reading it is not offered and a geometry type it no
    /// longer reads.
    pub fn set_type(&mut self, kind: NgsiLdAttributeKind) {
        self.attribute_type = kind;
        if !self.role.offered(kind).contains(&self.reading) {
            self.reading = EditorReading::AsRead;
        }
        self.drop_unread_geometry();
    }

    /// Sets the reading to `reading`, dropping a geometry type it no longer reads.
    pub fn set_reading(&mut self, reading: EditorReading) {
        self.reading = reading;
        self.drop_unread_geometry();
    }

    /// The attribute the editor's contents describe, holding `children`: a container keeps its
    /// children and reads its value as read, any other attribute is read from its source templates,
    /// the one being typed included, and only a relationship keeps its target.
    #[must_use]
    pub fn attribute(&self, children: IndexMap<EditorKey, EditorAttribute>) -> EditorAttribute {
        let container = self.shape.is_container();
        let typed = Some(self.source_input.trim()).filter(|input| !input.is_empty());
        let source = if container {
            Vec::new()
        } else {
            self.source_parts.iter().map(String::as_str).chain(typed).map(TemplateSource::new).collect()
        };
        EditorAttribute {
            attribute_type: self.attribute_type,
            shape: self.shape,
            reading: if container { EditorReading::AsRead } else { self.reading },
            geometry: self.geometry.filter(|_| self.shows_geometry()),
            source,
            children,
            // The tree owns the target, apart from the editor it is typed in.
            target_entity: takes_target(self.attribute_type).then(|| self.target_entity.clone()),
        }
    }

    /// Clears the geometry type when the attribute no longer reads a geometry.
    fn drop_unread_geometry(&mut self) {
        if !self.shows_geometry() {
            self.geometry = None;
        }
    }
}

/// Whether an attribute of `kind` links to entities of a target model.
const fn takes_target(kind: NgsiLdAttributeKind) -> bool {
    matches!(kind, NgsiLdAttributeKind::Relationship | NgsiLdAttributeKind::ListRelationship)
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{EditorAttribute, editor_reading::EditorReading, editor_role::EditorRole, node_shape::NodeShape},
        screen::wizard::{
            attribute_editor::{AttributeEditorState, CycleDirection, SchemaLock},
            editor_field::EditorField,
            editor_key::EditorKey,
        },
    };
    use cassiopeia_geometry::geometry::GeometryKind;
    use cassiopeia_mapping::{conversion::reading_name::ReadingName, template::TemplateSource};
    use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
    use pretty_assertions::assert_eq;

    fn editor(kind: NgsiLdAttributeKind, reading: EditorReading) -> AttributeEditorState {
        let mut editor = AttributeEditorState::adding(EditorRole::Attribute);
        editor.attribute_type = kind;
        editor.reading = reading;
        editor
    }

    fn named(reading: ReadingName) -> EditorReading {
        EditorReading::Named(reading)
    }

    /// The readings the editor visits cycling in `direction` from the editor's reading until it
    /// returns to it, the reading it starts from first.
    fn visited(mut editor: AttributeEditorState, direction: CycleDirection) -> Vec<EditorReading> {
        editor.focus = EditorField::Reading;
        let start = editor.reading;
        let mut visited = vec![start];
        loop {
            editor.cycle(direction);
            if editor.reading == start {
                return visited;
            }
            visited.push(editor.reading);
        }
    }

    #[test]
    fn editing_an_attribute_prefills_every_field_and_locks_a_schema_field() {
        let mut attribute = EditorAttribute::new(NgsiLdAttributeKind::GeoProperty, NodeShape::Sourced, EditorReading::AsRead);
        attribute.source = vec![TemplateSource::new("{{ lon }}"), TemplateSource::new("{{ lat }}")];
        attribute.geometry = Some(GeometryKind::Point);
        let key = EditorKey::SchemaField("location".to_owned());

        let editor = AttributeEditorState::editing(&key, &attribute, EditorRole::Attribute);

        assert_eq!(editor.name, "location");
        assert_eq!(editor.source_parts, ["{{ lon }}", "{{ lat }}"]);
        assert_eq!(editor.geometry, Some(GeometryKind::Point));
        assert_eq!(editor.lock, SchemaLock::Locked);
        assert_eq!(editor.original_key, Some(key));
    }

    #[test]
    fn editing_a_oneof_option_leaves_it_free() {
        let attribute = EditorAttribute::new(NgsiLdAttributeKind::GeoProperty, NodeShape::Sourced, EditorReading::AsRead);
        let key = EditorKey::OneOfOption {
            index: 1,
            title: "GeoJSON Point".to_owned(),
        };

        assert_eq!(
            AttributeEditorState::editing(&key, &attribute, EditorRole::Attribute).lock,
            SchemaLock::Unlocked
        );
    }

    #[test]
    fn a_property_shows_its_reading_and_its_geometry_once_it_reads_one() {
        assert_eq!(
            editor(NgsiLdAttributeKind::Property, EditorReading::AsRead).fields(),
            [EditorField::Name, EditorField::Type, EditorField::Reading, EditorField::Value]
        );
        assert_eq!(
            editor(NgsiLdAttributeKind::Property, named(ReadingName::Geometry)).fields(),
            [
                EditorField::Name,
                EditorField::Type,
                EditorField::Reading,
                EditorField::Geometry,
                EditorField::Value
            ]
        );
    }

    #[test]
    fn a_geo_property_shows_its_geometry_and_no_reading() {
        assert_eq!(
            editor(NgsiLdAttributeKind::GeoProperty, EditorReading::AsRead).fields(),
            [EditorField::Name, EditorField::Type, EditorField::Geometry, EditorField::Value]
        );
    }

    #[test]
    fn a_language_property_shows_no_reading_and_no_geometry() {
        assert_eq!(
            editor(NgsiLdAttributeKind::LanguageProperty, EditorReading::AsRead).fields(),
            [EditorField::Name, EditorField::Type, EditorField::Value]
        );
    }

    #[test]
    fn a_relationship_shows_its_target() {
        for kind in [NgsiLdAttributeKind::Relationship, NgsiLdAttributeKind::ListRelationship] {
            assert_eq!(
                editor(kind, EditorReading::AsRead).fields(),
                [EditorField::Name, EditorField::Type, EditorField::Value, EditorField::Target],
                "{kind}"
            );
        }
    }

    #[test]
    fn a_member_shows_its_name_reading_and_value() {
        let mut member = AttributeEditorState::adding(EditorRole::Member);
        member.reading = named(ReadingName::Geometry);

        assert_eq!(member.fields(), [EditorField::Name, EditorField::Reading, EditorField::Value]);
        assert_eq!(member.value_title(), "value");
    }

    #[test]
    fn the_value_field_is_titled_after_the_value_member_of_the_type() {
        for (kind, title) in [
            (NgsiLdAttributeKind::Property, "value"),
            (NgsiLdAttributeKind::GeoProperty, "value"),
            (NgsiLdAttributeKind::LanguageProperty, "languageMap"),
            (NgsiLdAttributeKind::VocabProperty, "vocab"),
            (NgsiLdAttributeKind::ListProperty, "valueList"),
            (NgsiLdAttributeKind::JsonProperty, "json"),
            (NgsiLdAttributeKind::Relationship, "object"),
            (NgsiLdAttributeKind::ListRelationship, "objectList"),
        ] {
            assert_eq!(editor(kind, EditorReading::AsRead).value_title(), title, "{kind}");
        }
    }

    #[test]
    fn cycling_a_property_forward_visits_every_offered_reading_and_backward_mirrors_it() {
        let forward = visited(editor(NgsiLdAttributeKind::Property, EditorReading::AsRead), CycleDirection::Next);
        let backward = visited(editor(NgsiLdAttributeKind::Property, EditorReading::AsRead), CycleDirection::Previous);

        assert_eq!(
            forward,
            [
                EditorReading::AsRead,
                named(ReadingName::String),
                named(ReadingName::Number),
                named(ReadingName::Integer),
                named(ReadingName::Boolean),
                named(ReadingName::Json),
                named(ReadingName::Array),
                named(ReadingName::Object),
                named(ReadingName::Iri),
                named(ReadingName::Urn),
                named(ReadingName::Geometry),
                EditorReading::Time(TemporalValueType::DateTime),
                EditorReading::Time(TemporalValueType::Date),
                EditorReading::Time(TemporalValueType::Time),
            ]
        );
        let mut mirrored = forward[1..].to_vec();
        mirrored.reverse();
        assert_eq!(backward[1..].to_vec(), mirrored);
    }

    #[test]
    fn changing_to_a_type_not_offered_the_reading_drops_it() {
        let mut number = editor(NgsiLdAttributeKind::Property, named(ReadingName::Number));
        number.set_type(NgsiLdAttributeKind::Relationship);
        assert_eq!(number.reading, EditorReading::AsRead);

        let mut time = editor(NgsiLdAttributeKind::Property, EditorReading::Time(TemporalValueType::DateTime));
        time.set_type(NgsiLdAttributeKind::JsonProperty);
        assert_eq!(time.reading, EditorReading::AsRead);
    }

    #[test]
    fn changing_to_a_type_offered_the_reading_keeps_it() {
        let mut json = editor(NgsiLdAttributeKind::Property, named(ReadingName::Json));
        json.set_type(NgsiLdAttributeKind::JsonProperty);

        assert_eq!(json.reading, named(ReadingName::Json));
    }

    #[test]
    fn a_geometry_type_no_longer_read_is_cleared() {
        let mut geo = editor(NgsiLdAttributeKind::GeoProperty, EditorReading::AsRead);
        geo.geometry = Some(GeometryKind::Polygon);
        geo.set_type(NgsiLdAttributeKind::Relationship);
        assert_eq!(geo.geometry, None);

        let mut property = editor(NgsiLdAttributeKind::Property, named(ReadingName::Geometry));
        property.geometry = Some(GeometryKind::Point);
        property.set_reading(named(ReadingName::String));
        assert_eq!(property.geometry, None);
    }

    #[test]
    fn a_container_cycles_only_through_the_types_reading_an_object_and_reads_as_read() {
        let mut container = editor(NgsiLdAttributeKind::Property, EditorReading::AsRead);
        container.shape = NodeShape::Object;
        container.focus = EditorField::Type;
        let mut visited = vec![container.attribute_type];
        for _ in 0..3 {
            container.cycle(CycleDirection::Next);
            visited.push(container.attribute_type);
        }

        assert_eq!(
            visited,
            [
                NgsiLdAttributeKind::Property,
                NgsiLdAttributeKind::ListProperty,
                NgsiLdAttributeKind::JsonProperty,
                NgsiLdAttributeKind::Property,
            ]
        );
        container.focus = EditorField::Reading;
        container.cycle(CycleDirection::Next);
        assert_eq!(container.reading, EditorReading::AsRead);
    }

    #[test]
    fn a_schema_derived_number_switches_between_number_and_integer() {
        let mut number = editor(NgsiLdAttributeKind::Property, named(ReadingName::Number));
        number.lock = SchemaLock::Locked;

        assert_eq!(visited(number, CycleDirection::Next), [named(ReadingName::Number), named(ReadingName::Integer)]);
    }

    #[test]
    fn a_schema_derived_string_keeps_its_reading() {
        let mut string = editor(NgsiLdAttributeKind::Property, named(ReadingName::String));
        string.lock = SchemaLock::Locked;
        string.focus = EditorField::Reading;

        string.cycle(CycleDirection::Next);

        assert_eq!(string.reading, named(ReadingName::String));
    }

    #[test]
    fn a_schema_derived_type_does_not_cycle() {
        let mut locked = editor(NgsiLdAttributeKind::Property, EditorReading::AsRead);
        locked.lock = SchemaLock::Locked;
        locked.focus = EditorField::Type;

        locked.cycle(CycleDirection::Next);

        assert_eq!(locked.attribute_type, NgsiLdAttributeKind::Property);
    }

    #[test]
    fn focus_moves_through_the_shown_fields_and_wraps() {
        let mut relationship = editor(NgsiLdAttributeKind::Relationship, EditorReading::AsRead);
        relationship.focus = EditorField::Target;

        assert_eq!(relationship.next_field(CycleDirection::Next), EditorField::Name);
        assert_eq!(relationship.next_field(CycleDirection::Previous), EditorField::Value);
    }
}
