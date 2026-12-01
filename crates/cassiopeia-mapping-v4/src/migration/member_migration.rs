//! The members of a structured value a lowered v4 document builds one by one, in mapping format v5:
//! each member's template filtered by its reading, a time by the filter reading that time.

use crate::migration::{
    entity_migration::EntityMigration,
    value_migration::{EMPTIED_CAUSE, PartsMerge},
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_mapping::{
    conversion::{
        json_conversion::JsonConversion,
        property_conversion::PropertyConversion,
        value_reading::{IdentifierReading, ValueReading},
    },
    document::{
        language_property_declaration::LanguageValue,
        member_declaration::MemberDeclaration,
        member_name::MemberName,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        vocab_property_declaration::VocabPropertyValue,
    },
    refusal::declaration_path::DeclarationPath,
    template::{
        TemplateSource,
        filter::{direct_filter::DirectFilter, time_filter::TimeFilter},
        source_rewrite::with_trailing_filter,
        template_namespaces::TemplateNamespaces,
        template_shape::TemplateShape,
    },
};
use cassiopeia_mapping_v5::empty_literal::EmptyLiteral;
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// Why a member's reading is lost.
const MEMBER_READING_CAUSE: &str = "v5 has no filter for this member's reading, so it is written as the source holds it, where v4 read and checked it";

/// Why nested `mappings` of relationships alone are left out.
const RELATIONSHIPS_ONLY_CAUSE: &str = "the nested `mappings` hold only relationships, which build no value, so v4 writes no value for it";

/// How a member of a structured value is read in v5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MemberReading {
    /// By the filter that reads as its v4 reading.
    Filter(DirectFilter),
    /// By the filter that reads the time its v4 `datetime`, `date`, or `time` reading reads, called
    /// without arguments, so it reads every spelling the v4 reading reads.
    Time(TimeFilter),
    /// As it is, as v4 read it.
    AsIs,
    /// By no filter: v5 reads it as it is, where v4 read it otherwise.
    Unwritable,
}

/// How a member a `Property` reads as `reading`, under `policy`, is read in v5.
fn property_member_reading(reading: PropertyConversion, policy: GeometryPolicy) -> MemberReading {
    let filter = match reading {
        PropertyConversion::Array => DirectFilter::AsArray,
        PropertyConversion::One(ValueReading::Text) => DirectFilter::AsString,
        PropertyConversion::One(ValueReading::Float) => DirectFilter::AsNumber,
        PropertyConversion::One(ValueReading::Integer) => DirectFilter::AsInteger,
        PropertyConversion::One(ValueReading::Boolean) => DirectFilter::AsBoolean,
        PropertyConversion::One(ValueReading::Json) => DirectFilter::AsJson,
        PropertyConversion::One(ValueReading::Object) => DirectFilter::AsObject,
        PropertyConversion::One(ValueReading::Identifier(IdentifierReading::Iri)) => DirectFilter::AsIri,
        PropertyConversion::One(ValueReading::Identifier(IdentifierReading::Urn)) => DirectFilter::AsUrn,
        PropertyConversion::One(ValueReading::Geometry(GeometryTarget::Preserve)) if policy == GeometryPolicy::default() => DirectFilter::AsGeometry,
        PropertyConversion::One(ValueReading::AsRead) => return MemberReading::AsIs,
        PropertyConversion::One(ValueReading::Temporal(kind)) => return MemberReading::Time(TimeFilter::reading(kind)),
        PropertyConversion::One(ValueReading::Geometry(_)) => return MemberReading::Unwritable,
    };
    MemberReading::Filter(filter)
}

/// The filter reading a vocab value as `reading` reads it.
const fn identifier_filter(reading: IdentifierReading) -> DirectFilter {
    match reading {
        IdentifierReading::Iri => DirectFilter::AsIri,
        IdentifierReading::Urn => DirectFilter::AsUrn,
    }
}

impl EntityMigration<'_> {
    /// The object nested v4 `mappings` at `path` build member by member, each member's template
    /// filtered by its reading and an empty object or array in it taken as `empty` says, or `None`,
    /// listed as dropped, when no member is left in it.
    pub(crate) fn members(
        &mut self,
        path: &DeclarationPath,
        members: &IndexMap<NameBuf, MemberDeclaration<Written>>,
        empty: EmptyLiteral,
    ) -> Option<StructuredValue<Written>> {
        let built = members
            .iter()
            .filter_map(|(name, member)| Some((MemberName::from(name.to_string()), self.member(&path.key(name.as_str()), member, empty)?)))
            .collect::<IndexMap<MemberName, StructuredValue<Written>>>();
        if built.is_empty() {
            self.no_member_left(path, members.len());
            return None;
        }
        Some(StructuredValue::Object(built))
    }

    /// Lists as dropped the object at `path` that nested v4 `mappings` of `declared` members build
    /// with no member left in it: v4 builds no value from an object with no member, whatever type
    /// holds it, and v5 refuses one where the type does.
    pub(crate) fn no_member_left(&mut self, path: &DeclarationPath, declared: usize) {
        let cause = if declared == 0 { RELATIONSHIPS_ONLY_CAUSE } else { EMPTIED_CAUSE };
        self.log.dropped(path, cause.to_owned());
    }

    /// The value declaration one member at `path` converts to.
    fn member(&mut self, path: &DeclarationPath, member: &MemberDeclaration<Written>, empty: EmptyLiteral) -> Option<StructuredValue<Written>> {
        let (value, reading) = match member {
            MemberDeclaration::Property(property) => (property.value(), property_member_reading(property.reading(), property.geometry())),
            MemberDeclaration::GeoProperty(geo) => (
                geo.value(),
                match geo.target() {
                    GeometryTarget::Preserve if geo.geometry() == GeometryPolicy::default() => MemberReading::Filter(DirectFilter::AsGeometry),
                    GeometryTarget::Preserve | GeometryTarget::Coerce(_) => MemberReading::Unwritable,
                },
            ),
            MemberDeclaration::ListProperty(list) => (list.value(), MemberReading::Unwritable),
            MemberDeclaration::JsonProperty(json) => (
                json.value(),
                MemberReading::Filter(match json.reading() {
                    JsonConversion::Json => DirectFilter::AsJson,
                    JsonConversion::Object => DirectFilter::AsObject,
                    JsonConversion::Array => DirectFilter::AsArray,
                }),
            ),
            MemberDeclaration::VocabProperty(VocabPropertyValue::V4 { value, reading }) => (value, MemberReading::Filter(identifier_filter(*reading))),
            MemberDeclaration::VocabProperty(VocabPropertyValue::Terms { .. }) => {
                self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                return None;
            }
            MemberDeclaration::LanguageProperty(LanguageValue::Whole(value)) => (value, MemberReading::Unwritable),
            MemberDeclaration::LanguageProperty(LanguageValue::Map(entries)) => {
                self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                let built = entries
                    .iter()
                    .filter_map(|(language, entry)| {
                        let entry = self.value(&path.key(language.as_str()), entry, PartsMerge::Joined, empty)?;
                        Some((MemberName::from(language.as_str().to_owned()), entry))
                    })
                    .collect::<IndexMap<MemberName, StructuredValue<Written>>>();
                if built.is_empty() {
                    self.log.dropped(path, EMPTIED_CAUSE.to_owned());
                    return None;
                }
                return Some(StructuredValue::Object(built));
            }
        };
        self.member_value(path, value, reading, empty)
    }

    /// The value declaration of a member at `path` read as `reading`, an empty object or array in it
    /// taken as `empty` says.
    fn member_value(
        &mut self,
        path: &DeclarationPath,
        value: &ValueDeclaration<Written>,
        reading: MemberReading,
        empty: EmptyLiteral,
    ) -> Option<StructuredValue<Written>> {
        match (value, reading) {
            (ValueDeclaration::Structured(StructuredValue::Template(template)), _) => {
                let template = self.templates.value(template);
                Some(StructuredValue::Template(match reading {
                    MemberReading::AsIs => template,
                    MemberReading::Filter(filter) => match with_trailing_filter(&template, filter) {
                        Some(filtered) => filtered,
                        None if filter == DirectFilter::AsString
                            && !matches!(TemplateShape::of(&template, TemplateNamespaces::Entities), TemplateShape::Engine) =>
                        {
                            template
                        }
                        None => {
                            self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                            template
                        }
                    },
                    MemberReading::Time(filter) => with_trailing_filter(&template, filter).unwrap_or_else(|| {
                        self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                        template
                    }),
                    MemberReading::Unwritable => {
                        self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                        template
                    }
                }))
            }
            (ValueDeclaration::Members(members), MemberReading::Filter(DirectFilter::AsObject | DirectFilter::AsJson) | MemberReading::AsIs) => {
                self.members(path, members, empty)
            }
            (ValueDeclaration::Members(members), MemberReading::Filter(_) | MemberReading::Time(_) | MemberReading::Unwritable) => {
                self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                self.members(path, members, empty)
            }
            (
                ValueDeclaration::Structured(StructuredValue::Literal(literal @ (JsonValue::Bool(_) | JsonValue::Number(_)))),
                MemberReading::Filter(DirectFilter::AsString),
            ) => Some(StructuredValue::Template(TemplateSource::new(literal.to_string()))),
            (ValueDeclaration::Parts(parts), MemberReading::Filter(DirectFilter::AsString) | MemberReading::AsIs) => {
                self.parts(path, parts, PartsMerge::Joined)
            }
            (ValueDeclaration::Parts(parts), MemberReading::Filter(_) | MemberReading::Time(_) | MemberReading::Unwritable) => {
                self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                self.parts(path, parts, PartsMerge::Joined)
            }
            (ValueDeclaration::Structured(StructuredValue::Literal(_)), MemberReading::AsIs)
            | (ValueDeclaration::Structured(StructuredValue::Object(_) | StructuredValue::Array(_)), _) => self.value(path, value, PartsMerge::Joined, empty),
            (ValueDeclaration::Structured(StructuredValue::Literal(_)), MemberReading::Filter(_) | MemberReading::Time(_) | MemberReading::Unwritable) => {
                self.log.changed(path, MEMBER_READING_CAUSE.to_owned());
                self.value(path, value, PartsMerge::Joined, empty)
            }
        }
    }
}
