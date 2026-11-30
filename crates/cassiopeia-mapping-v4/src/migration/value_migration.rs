//! The values of a lowered v4 document in mapping format v5: templates, literals, and the parts of
//! a list.

use crate::migration::{concatenation_guard::guarded_join, entity_migration::EntityMigration, migration_style::MigrationStyle};
use cassiopeia_geometry::target::GeometryTarget;
use cassiopeia_mapping::{
    conversion::{json_conversion::JsonConversion, property_conversion::PropertyConversion, value_reading::ValueReading},
    document::{
        member_name::MemberName,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        value_part::ValuePart,
    },
    refusal::declaration_path::DeclarationPath,
    template::{TemplateSource, template_namespaces::TemplateNamespaces, template_shape::TemplateShape},
};
use cassiopeia_mapping_v5::empty_literal::EmptyLiteral;
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// Why the parts of a list are joined by a guarded template.
const JOIN_CAUSE: &str = "v4 joins the parts of the list leaving out each part whose field is absent, null or empty text, which the guards keep";

/// What joining the parts of a list plainly changes.
const JOIN_DIFFERENCE: &str =
    "a part reading a field the record lacks, holds as null or as empty text leaves the whole value absent instead of being left out of it";

/// Why parts the engine renders cannot be guarded.
const UNGUARDED_JOIN_CAUSE: &str = "a part of the list is a template the engine renders, which cannot be guarded, so the parts are joined plainly: a part that renders nothing no longer leaves the value absent";

/// Why the first part present is read as the parts joined.
const FIRST_PRESENT_CAUSE: &str = "v4 reads the first part of the list that is present as the number or boolean, v5 reads the parts joined";

/// Why literal and field parts of a gathered list change.
const MIXED_GATHER_CAUSE: &str = "v4 writes no list when no part that reads a field is present, while v5 writes its literal parts alone";

/// Why a coordinate list of another length changes.
const COORDINATES_CAUSE: &str = "the list holds neither two nor three parts, so it is no position, and v5 reads it as the geometry it spells";

/// Why a value that is no source is left out.
const NO_SOURCE_CAUSE: &str = "the declaration has no `source`, so v4 writes no value for it";

/// Why a `null` source is left out.
pub(crate) const NULL_SOURCE_CAUSE: &str = "the `source` is `null`, so v4 writes no value for it";

/// Why a geometry kept as read from a list is left out.
const UNWRITTEN_CAUSE: &str = "v4 reads the parts of a list as no geometry kept as read, so it writes no value for it";

/// Why a literal structure holding null or template syntax changes.
const LITERAL_CAUSE: &str = "the literal holds `null`, which v5 writes no value for, or text with template syntax, which v5 renders where v4 wrote it as it is";

/// Why an empty object or array a literal holds is left out.
const EMPTY_LITERAL_CAUSE: &str = "the literal holds an empty object or array, which v5 refuses in a value of this type, so it is left out";

/// Why a structure whose every member or item is left out is left out itself.
pub(crate) const EMPTIED_CAUSE: &str = "every member or item of it is left out, as listed for each, so nothing is left to write";

/// How the parts of a v4 list merge into the value a declaration reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartsMerge {
    /// Joined into one text, as the text, time, identifier, object and JSON readings join them.
    Joined,
    /// The first part present, as the number and boolean readings take them.
    FirstPresent,
    /// Gathered into a list, as the `array` reading, a `ListProperty`, and a `JsonProperty` reading
    /// an array gather them.
    Gathered,
    /// The coordinates of one position, as a geometry reading of a `Property` reads them.
    Coordinates,
    /// The coordinates of a `Point`, written as its `GeoJSON` object, as a `GeoProperty` reads them.
    Point,
    /// Never written, as a geometry kept as read is never read from a list.
    Unwritten,
}

impl PartsMerge {
    /// The merge a `Property` reading as `reading` applies to the parts of a list.
    pub(crate) const fn of_property(reading: PropertyConversion) -> PartsMerge {
        match reading {
            PropertyConversion::Array => PartsMerge::Gathered,
            PropertyConversion::One(ValueReading::Boolean | ValueReading::Integer | ValueReading::Float) => PartsMerge::FirstPresent,
            PropertyConversion::One(
                ValueReading::Text | ValueReading::AsRead | ValueReading::Temporal(_) | ValueReading::Identifier(_) | ValueReading::Object | ValueReading::Json,
            ) => PartsMerge::Joined,
            PropertyConversion::One(ValueReading::Geometry(GeometryTarget::Preserve)) => PartsMerge::Unwritten,
            PropertyConversion::One(ValueReading::Geometry(GeometryTarget::Coerce(_))) => PartsMerge::Coordinates,
        }
    }

    /// The merge a `GeoProperty` building `target` applies to the parts of a list.
    pub(crate) const fn of_geo_property(target: GeometryTarget) -> PartsMerge {
        match target {
            GeometryTarget::Preserve => PartsMerge::Unwritten,
            GeometryTarget::Coerce(_) => PartsMerge::Point,
        }
    }

    /// The merge a `JsonProperty` reading as `reading` applies to the parts of a list.
    pub(crate) const fn of_json_property(reading: JsonConversion) -> PartsMerge {
        match reading {
            JsonConversion::Array => PartsMerge::Gathered,
            JsonConversion::Json | JsonConversion::Object => PartsMerge::Joined,
        }
    }
}

/// The text of a template joining `templates` as written.
fn plain_join(templates: &[TemplateSource]) -> TemplateSource {
    TemplateSource::new(templates.iter().map(TemplateSource::as_str).collect::<String>())
}

/// The array of `templates`, one item each.
fn gathered(templates: Vec<TemplateSource>) -> StructuredValue<Written> {
    StructuredValue::Array(templates.into_iter().map(StructuredValue::Template).collect())
}

/// Whether `template` is literal text, reading no field.
fn is_literal(template: &TemplateSource) -> bool {
    matches!(TemplateShape::of(template, TemplateNamespaces::Entities), TemplateShape::Literal(_))
}

impl EntityMigration<'_> {
    /// The v5 value declaration at `path` the lowered `value` converts to, its parts merged as
    /// `merge` says and an empty object or array in it taken as `empty` says, or `None` when v4
    /// writes no value for it, which is listed as dropped, or v5 can declare none, which is listed.
    ///
    /// A v5 value is never the parts of a list or a value built member by member, so what it
    /// converts to is always a structured value.
    pub(crate) fn value(
        &mut self,
        path: &DeclarationPath,
        value: &ValueDeclaration<Written>,
        merge: PartsMerge,
        empty: EmptyLiteral,
    ) -> Option<StructuredValue<Written>> {
        match value {
            ValueDeclaration::Structured(value) => self.structured(path, value, merge, empty),
            ValueDeclaration::Parts(parts) => self.parts(path, parts, merge),
            ValueDeclaration::Members(members) => self.members(path, members, empty),
        }
    }

    /// The v5 structured value at `path` the lowered structured `value` converts to: a template
    /// converted, a literal as [`literal_value`](Self::literal_value) converts it, and an object or
    /// array member by member or item by item.
    fn structured(
        &mut self,
        path: &DeclarationPath,
        value: &StructuredValue<Written>,
        merge: PartsMerge,
        empty: EmptyLiteral,
    ) -> Option<StructuredValue<Written>> {
        match value {
            StructuredValue::Template(template) => Some(StructuredValue::Template(self.templates.value(template))),
            StructuredValue::Literal(literal) => self.literal_value(path, literal, empty),
            StructuredValue::Object(members) => self.structured_members(path, members, merge, empty),
            StructuredValue::Array(items) => self.structured_items(path, items, merge, empty),
        }
    }

    /// The object the lowered `members` of a structure at `path` convert to, leaving out a member
    /// v4 writes no value for, taken as [`structure`](Self::structure) takes it.
    fn structured_members(
        &mut self,
        path: &DeclarationPath,
        members: &IndexMap<MemberName, StructuredValue<Written>>,
        merge: PartsMerge,
        empty: EmptyLiteral,
    ) -> Option<StructuredValue<Written>> {
        let built = StructuredValue::Object(
            members
                .iter()
                .filter_map(|(member, value)| {
                    let declaration = self.structured(&path.key(member.as_str()), value, merge, empty)?;
                    // The migrated document owns its member names, apart from the lowered one.
                    Some((member.clone(), declaration))
                })
                .collect(),
        );
        self.structure(path, members.len(), built, empty)
    }

    /// The array the lowered `items` of a structure at `path` convert to, leaving out an item v4
    /// writes no value for, taken as [`structure`](Self::structure) takes it.
    fn structured_items(
        &mut self,
        path: &DeclarationPath,
        items: &[StructuredValue<Written>],
        merge: PartsMerge,
        empty: EmptyLiteral,
    ) -> Option<StructuredValue<Written>> {
        let built = StructuredValue::Array(
            items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| self.structured(&path.element(index), item, merge, empty))
                .collect(),
        );
        self.structure(path, items.len(), built, empty)
    }

    /// The object or array at `path` of `declared` members or items, `built` with those left of
    /// them: `built`, or `None` when nothing is left in it and `empty` refuses an empty structure.
    /// One declared empty is listed as changed, and one whose every member or item is left out as
    /// dropped, the members and items listing what v4 wrote for each.
    fn structure(&mut self, path: &DeclarationPath, declared: usize, built: StructuredValue<Written>, empty: EmptyLiteral) -> Option<StructuredValue<Written>> {
        let left = match &built {
            StructuredValue::Object(members) => members.len(),
            StructuredValue::Array(items) => items.len(),
            StructuredValue::Template(_) | StructuredValue::Literal(_) => return Some(built),
        };
        match (left, empty) {
            (0, EmptyLiteral::Refused) if declared == 0 => {
                self.log.changed(path, EMPTY_LITERAL_CAUSE.to_owned());
                None
            }
            (0, EmptyLiteral::Refused) => {
                self.log.dropped(path, EMPTIED_CAUSE.to_owned());
                None
            }
            (_, EmptyLiteral::Refused | EmptyLiteral::Kept) => Some(built),
        }
    }

    /// The v5 value a lowered literal at `path` converts to, taken as `empty` says, or `None`,
    /// listed as dropped, for a `null` source, which v4 writes no value for.
    fn literal_value(&mut self, path: &DeclarationPath, literal: &JsonValue, empty: EmptyLiteral) -> Option<StructuredValue<Written>> {
        if literal.is_null() {
            self.log.dropped(path, NULL_SOURCE_CAUSE.to_owned());
            return None;
        }
        self.literal(path, literal, empty)
    }

    /// The template of one part of a v4 list: a template converted, and a literal as its JSON text,
    /// as v4 reads it.
    pub(crate) fn part_template(&mut self, part: &ValuePart) -> TemplateSource {
        match part {
            ValuePart::Template(template) => self.templates.template(template),
            ValuePart::Literal(literal) => TemplateSource::new(literal.to_string()),
        }
    }

    /// The value the parts of a v4 list at `path` merge into as `merge` says.
    pub(crate) fn parts(&mut self, path: &DeclarationPath, parts: &[ValuePart], merge: PartsMerge) -> Option<StructuredValue<Written>> {
        if parts.is_empty() {
            self.log.dropped(path, NO_SOURCE_CAUSE.to_owned());
            return None;
        }
        let templates = parts.iter().map(|part| self.part_template(part)).collect::<Vec<TemplateSource>>();
        match merge {
            PartsMerge::Joined => Some(StructuredValue::Template(self.joined_text(path, &templates))),
            PartsMerge::FirstPresent => {
                self.log.changed(path, FIRST_PRESENT_CAUSE.to_owned());
                Some(StructuredValue::Template(guarded_join(&templates).unwrap_or_else(|| plain_join(&templates))))
            }
            PartsMerge::Gathered => {
                let literals = templates.iter().filter(|template| is_literal(template)).count();
                if literals > 0 && literals < templates.len() {
                    self.log.changed(path, MIXED_GATHER_CAUSE.to_owned());
                }
                Some(gathered(templates))
            }
            PartsMerge::Coordinates | PartsMerge::Point if !(2..=3).contains(&templates.len()) => {
                self.log.changed(path, COORDINATES_CAUSE.to_owned());
                Some(gathered(templates))
            }
            PartsMerge::Coordinates => Some(gathered(templates)),
            PartsMerge::Point => Some(StructuredValue::Object(IndexMap::from([
                (MemberName::from("type".to_owned()), StructuredValue::Template(TemplateSource::new("Point"))),
                (MemberName::from("coordinates".to_owned()), gathered(templates)),
            ]))),
            PartsMerge::Unwritten => {
                self.log.dropped(path, UNWRITTEN_CAUSE.to_owned());
                None
            }
        }
    }

    /// The template joining `templates` as v4 joins a list read as text: guarded, which is listed as
    /// rewritten with the plain join as its idiomatic form, or the plain join when the migration is
    /// asked for idiomatic forms. A list of literal text alone is its text, and a list a guard
    /// cannot join is joined plainly, which is listed as changed.
    pub(crate) fn joined_text(&mut self, path: &DeclarationPath, templates: &[TemplateSource]) -> TemplateSource {
        let plain = plain_join(templates);
        let Some(guarded) = guarded_join(templates) else {
            self.log.changed(path, UNGUARDED_JOIN_CAUSE.to_owned());
            return plain;
        };
        if guarded == plain {
            return plain;
        }
        match self.log.style() {
            MigrationStyle::Exact => {
                self.log
                    .rewritten(path, JOIN_CAUSE.to_owned(), Some(format!("`{plain}`, where {JOIN_DIFFERENCE}")));
                guarded
            }
            MigrationStyle::Idiomatic => {
                self.log.applied(path, JOIN_DIFFERENCE.to_owned());
                plain
            }
        }
    }

    /// The value declaration a v4 literal at `path` converts to: a number or boolean as itself, and
    /// a structure member by member, leaving out a `null` in it and listing what changes, the
    /// structure taken as [`structure`](Self::structure) takes it under `empty`.
    fn literal(&mut self, path: &DeclarationPath, literal: &JsonValue, empty: EmptyLiteral) -> Option<StructuredValue<Written>> {
        match literal {
            JsonValue::Null => {
                self.log.changed(path, LITERAL_CAUSE.to_owned());
                None
            }
            // The migrated document owns its literals, apart from the lowered one.
            JsonValue::Bool(_) | JsonValue::Number(_) => Some(StructuredValue::Literal(literal.clone())),
            JsonValue::String(text) => {
                if ["{{", "{%", "{#"].iter().any(|opener| text.contains(opener)) {
                    self.log.changed(path, LITERAL_CAUSE.to_owned());
                }
                Some(StructuredValue::Template(TemplateSource::new(text.as_str())))
            }
            JsonValue::Array(items) => {
                let built = StructuredValue::Array(
                    items
                        .iter()
                        .enumerate()
                        .filter_map(|(index, item)| self.literal(&path.element(index), item, empty))
                        .collect(),
                );
                self.structure(path, items.len(), built, empty)
            }
            JsonValue::Object(members) => {
                let built = StructuredValue::Object(
                    members
                        .iter()
                        .filter_map(|(member, value)| Some((MemberName::from(member.to_owned()), self.literal(&path.key(member), value, empty)?)))
                        .collect(),
                );
                self.structure(path, members.len(), built, empty)
            }
        }
    }
}
