use cassiopeia_mapping::conversion::reading_name::ReadingName;
use cassiopeia_mapping_v5::{
    key_class::{Directive, KeyClass, classify},
    time_value_type::holds_time,
};
use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
use derive_more::Display;
use std::iter::once;
use strum::IntoEnumIterator;

/// The time data types a time `valueType` names (ETSI GS CIM 009 v1.9.1 clause 4.6.3), in the
/// order the editor offers them.
const TIMES: [TemporalValueType; 3] = [TemporalValueType::DateTime, TemporalValueType::Date, TemporalValueType::Time];

/// How the wizard reads one attribute's value: as it is, as an `as` directive names, or as the time
/// a time `valueType` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display)]
pub enum EditorReading {
    /// The value as it is read, with no `as` and no time `valueType`.
    #[display("None (as read)")]
    AsRead,
    /// The reading an `as` directive names, or, for a member of an object, the `as_*` filter
    /// applying it.
    #[display("{_0}")]
    Named(ReadingName),
    /// The time a time `valueType` names, which implies the reading.
    #[display("valueType {_0}")]
    Time(TemporalValueType),
}

impl EditorReading {
    /// The reading an `as` directive names, or `None` when this reads the value as it is or as a
    /// time.
    #[must_use]
    pub const fn named(self) -> Option<ReadingName> {
        match self {
            EditorReading::Named(reading) => Some(reading),
            EditorReading::AsRead | EditorReading::Time(_) => None,
        }
    }

    /// The time a time `valueType` names, or `None` when this reads no time.
    #[must_use]
    pub const fn time(self) -> Option<TemporalValueType> {
        match self {
            EditorReading::Time(time) => Some(time),
            EditorReading::AsRead | EditorReading::Named(_) => None,
        }
    }
}

/// The readings an attribute of `kind` is offered, in the order the editor cycles them: as read,
/// then each reading `kind` admits for `as`, then each time a time `valueType` names when `kind`
/// holds one.
#[must_use]
pub fn offered(kind: NgsiLdAttributeKind) -> Vec<EditorReading> {
    let times = if holds_time(kind) { TIMES.as_slice() } else { &[] };
    once(EditorReading::AsRead)
        .chain(ReadingName::admitted_by(kind).iter().copied().map(EditorReading::Named))
        .chain(times.iter().copied().map(EditorReading::Time))
        .collect()
}

/// Whether an attribute of `kind` read as `reading` reads its value as a geometry whose type the
/// `geometry` directive names: a `GeoProperty`, and a value read as `geometry` by a type admitting
/// the directive.
#[must_use]
pub fn reads_geometry(kind: NgsiLdAttributeKind, reading: EditorReading) -> bool {
    classify(kind, "geometry") == KeyClass::Directive(Directive::Geometry)
        && (kind == NgsiLdAttributeKind::GeoProperty || reading == EditorReading::Named(ReadingName::Geometry))
}

/// The readings a member of an object is offered: as read, then every reading, since each has an
/// `as_*` filter applying it to the member's expression. A member writes no `valueType`, so no time
/// is offered.
#[must_use]
pub fn offered_to_members() -> Vec<EditorReading> {
    once(EditorReading::AsRead).chain(ReadingName::iter().map(EditorReading::Named)).collect()
}

#[cfg(test)]
mod tests {
    use crate::editor::editor_reading::{EditorReading, offered, offered_to_members, reads_geometry};
    use cassiopeia_mapping::conversion::reading_name::ReadingName;
    use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
    use pretty_assertions::assert_eq;

    const EVERY_READING: [ReadingName; 10] = [
        ReadingName::String,
        ReadingName::Number,
        ReadingName::Integer,
        ReadingName::Boolean,
        ReadingName::Json,
        ReadingName::Array,
        ReadingName::Object,
        ReadingName::Iri,
        ReadingName::Urn,
        ReadingName::Geometry,
    ];

    fn times() -> [EditorReading; 3] {
        [
            EditorReading::Time(TemporalValueType::DateTime),
            EditorReading::Time(TemporalValueType::Date),
            EditorReading::Time(TemporalValueType::Time),
        ]
    }

    #[test]
    fn a_property_is_offered_every_reading_then_every_time() {
        let expected: Vec<EditorReading> = [EditorReading::AsRead]
            .into_iter()
            .chain(EVERY_READING.map(EditorReading::Named))
            .chain(times())
            .collect();

        assert_eq!(offered(NgsiLdAttributeKind::Property), expected);
    }

    #[test]
    fn a_list_property_is_offered_every_reading_but_array_then_every_time() {
        let expected: Vec<EditorReading> = [EditorReading::AsRead]
            .into_iter()
            .chain(
                EVERY_READING
                    .into_iter()
                    .filter(|reading| *reading != ReadingName::Array)
                    .map(EditorReading::Named),
            )
            .chain(times())
            .collect();

        assert_eq!(offered(NgsiLdAttributeKind::ListProperty), expected);
    }

    #[test]
    fn a_json_and_a_vocab_property_are_offered_their_own_readings_and_no_time() {
        assert_eq!(
            offered(NgsiLdAttributeKind::JsonProperty),
            [
                EditorReading::AsRead,
                EditorReading::Named(ReadingName::Json),
                EditorReading::Named(ReadingName::Object),
                EditorReading::Named(ReadingName::Array),
            ]
        );
        assert_eq!(
            offered(NgsiLdAttributeKind::VocabProperty),
            [
                EditorReading::AsRead,
                EditorReading::Named(ReadingName::Iri),
                EditorReading::Named(ReadingName::Urn),
            ]
        );
    }

    #[test]
    fn the_other_types_are_offered_only_the_value_as_read() {
        for kind in [
            NgsiLdAttributeKind::GeoProperty,
            NgsiLdAttributeKind::LanguageProperty,
            NgsiLdAttributeKind::Relationship,
            NgsiLdAttributeKind::ListRelationship,
        ] {
            assert_eq!(offered(kind), [EditorReading::AsRead], "{kind}");
        }
    }

    #[test]
    fn a_member_is_offered_every_reading_and_no_time() {
        let expected: Vec<EditorReading> = [EditorReading::AsRead].into_iter().chain(EVERY_READING.map(EditorReading::Named)).collect();

        assert_eq!(offered_to_members(), expected);
    }

    #[test]
    fn each_reading_is_labelled_as_the_editor_shows_it() {
        assert_eq!(EditorReading::AsRead.to_string(), "None (as read)");
        assert_eq!(EditorReading::Named(ReadingName::Number).to_string(), "number");
        assert_eq!(EditorReading::Time(TemporalValueType::DateTime).to_string(), "valueType DateTime");
    }

    #[test]
    fn a_reading_splits_into_the_reading_as_names_and_the_time_value_type_names() {
        assert_eq!(EditorReading::Named(ReadingName::Iri).named(), Some(ReadingName::Iri));
        assert_eq!(EditorReading::Named(ReadingName::Iri).time(), None);
        assert_eq!(EditorReading::Time(TemporalValueType::Date).time(), Some(TemporalValueType::Date));
        assert_eq!(EditorReading::Time(TemporalValueType::Date).named(), None);
        assert_eq!(EditorReading::AsRead.named(), None);
        assert_eq!(EditorReading::AsRead.time(), None);
    }

    #[test]
    fn a_geo_property_and_a_value_read_as_a_geometry_read_a_geometry() {
        assert!(reads_geometry(NgsiLdAttributeKind::GeoProperty, EditorReading::AsRead));
        assert!(reads_geometry(NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::Geometry)));
        assert!(reads_geometry(NgsiLdAttributeKind::ListProperty, EditorReading::Named(ReadingName::Geometry)));
        assert!(!reads_geometry(NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::String)));
        assert!(!reads_geometry(NgsiLdAttributeKind::JsonProperty, EditorReading::Named(ReadingName::Geometry)));
        assert!(!reads_geometry(NgsiLdAttributeKind::Relationship, EditorReading::AsRead));
    }
}
