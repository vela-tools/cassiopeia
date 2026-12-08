use cassiopeia_geometry::geometry::GeometryKind;
use cassiopeia_ngsi_ld::{entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
use cassiopeia_ngsi_v2::{attribute_type::AttributeType, location_type::LocationType};
use std::str::FromStr;
use strum::IntoEnumIterator;

/// The NGSI-v2 type FIWARE's device agents and Lepus write a time under beside `DateTime`.
const ISO8601: &str = "ISO8601";

/// The type Orion's documentation once gave a list of points, a geometry the broker never read.
const GEO_MULTIPOINT: &str = "geo:multipoint";

/// The kind of declaration one NGSI-v2 attribute type gives: one row of the table of attribute
/// kinds.
///
/// `Relationship`, `DateTime`, `ISO8601` and the names of the NGSI-LD attribute types are compared
/// without regard to ASCII case. The five location types are compared exactly, as the broker and the
/// record compare them, and so are the `GeoJSON` geometry types, `geo:multipoint`, `Date` and `Time`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeRow {
    /// `Relationship`: a Relationship (ETSI GS CIM 009 v1.9.1 clause 4.5.3.2).
    Relationship,
    /// One of the five location types: a `GeoProperty` whose value is the record's `geometry`
    /// (clause 4.7.1).
    Location,
    /// Another geometry type, `GeoProperty` among them: a Property holding the value as served, since
    /// the record offers `geometry` for the five location types only.
    OtherGeometry,
    /// `DateTime` or `ISO8601`: a Property read as a time (clauses 4.5.2.2 and 4.6.3).
    DateTime,
    /// `Date` or `Time`: a Property holding the text as served.
    DateOrTime,
    /// `LanguageProperty`: that type, the value in `languageMap` (clause 4.5.18).
    LanguageProperty,
    /// `VocabProperty`: that type, the value in `vocab` (clause 4.5.20).
    VocabProperty,
    /// `ListProperty`: that type, the value in `valueList` (clause 4.5.21).
    ListProperty,
    /// `ListRelationship`: that type, the value in `objectList` (clause 4.5.22).
    ListRelationship,
    /// `JsonProperty`: that type, the value in `json` (clause 4.5.24).
    JsonProperty,
    /// Any other type, a producer's own among them: a Property holding the value as served.
    Plain,
}

impl TypeRow {
    /// The row the type `served` falls in.
    #[must_use]
    pub fn of(served: &AttributeType) -> TypeRow {
        let served = served.as_str();
        if LocationType::from_str(served).is_ok() {
            return TypeRow::Location;
        }
        let exactly = |name: &str| served == name;
        if exactly(GEO_MULTIPOINT) || GeometryKind::iter().any(|kind| exactly(&kind.to_string())) {
            return TypeRow::OtherGeometry;
        }
        if exactly(&TemporalValueType::Date.to_string()) || exactly(&TemporalValueType::Time.to_string()) {
            return TypeRow::DateOrTime;
        }
        if served.eq_ignore_ascii_case(&TemporalValueType::DateTime.to_string()) || served.eq_ignore_ascii_case(ISO8601) {
            return TypeRow::DateTime;
        }
        NgsiLdAttributeKind::iter()
            .find(|kind| served.eq_ignore_ascii_case(&kind.to_string()))
            .map_or(TypeRow::Plain, |kind| match kind {
                NgsiLdAttributeKind::Relationship => TypeRow::Relationship,
                NgsiLdAttributeKind::GeoProperty => TypeRow::OtherGeometry,
                NgsiLdAttributeKind::LanguageProperty => TypeRow::LanguageProperty,
                NgsiLdAttributeKind::VocabProperty => TypeRow::VocabProperty,
                NgsiLdAttributeKind::ListProperty => TypeRow::ListProperty,
                NgsiLdAttributeKind::ListRelationship => TypeRow::ListRelationship,
                NgsiLdAttributeKind::JsonProperty => TypeRow::JsonProperty,
                NgsiLdAttributeKind::Property => TypeRow::Plain,
            })
    }

    /// The row `types` fall in together: the row of every one of them, `Plain` for none, or `None`
    /// when they fall in several rows, which one declaration cannot hold.
    #[must_use]
    pub fn of_all<'t>(types: impl IntoIterator<Item = &'t AttributeType>) -> Option<TypeRow> {
        let mut rows = types.into_iter().map(TypeRow::of);
        let first = rows.next().unwrap_or(TypeRow::Plain);
        rows.all(|row| row == first).then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_kind::TypeRow,
        identifier_shape::object,
        record_reference::{ReadMember, RecordReference},
        test_cases::{
            date_and_time,
            location,
            ngsi_ld_types,
            other_geometry_types,
            other_types,
            types_of_several_kinds,
            types_without_case,
            upper_case_location_type,
        },
    };
    use cassiopeia_ngsi_ld::entity::type_name::TypeName;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, attribute_type::AttributeType};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    fn row(served: &str) -> TypeRow {
        TypeRow::of(&AttributeType::from(served.to_owned()))
    }

    #[test]
    fn relationship_date_time_and_the_ngsi_ld_types_are_compared_without_case() {
        assert_eq!(row("relationship"), TypeRow::Relationship);
        assert_eq!(row("datetime"), TypeRow::DateTime);
        assert_eq!(row("Iso8601"), TypeRow::DateTime);
        assert_eq!(row("languageproperty"), TypeRow::LanguageProperty);
        assert_eq!(row("GEOPROPERTY"), TypeRow::OtherGeometry);
    }

    #[test]
    fn the_location_and_geometry_types_and_date_and_time_are_compared_exactly() {
        for (served, expected) in [
            ("geo:json", TypeRow::Location),
            ("geo:point", TypeRow::Location),
            ("geo:box", TypeRow::Location),
            ("GEO:JSON", TypeRow::Plain),
            ("Point", TypeRow::OtherGeometry),
            ("MultiPolygon", TypeRow::OtherGeometry),
            ("geo:multipoint", TypeRow::OtherGeometry),
            ("point", TypeRow::Plain),
            ("Date", TypeRow::DateOrTime),
            ("Time", TypeRow::DateOrTime),
            ("date", TypeRow::Plain),
        ] {
            assert_eq!(row(served), expected, "{served}");
        }
    }

    #[test]
    fn the_ngsi_ld_type_names_fall_in_their_own_rows() {
        for (served, expected) in [
            ("LanguageProperty", TypeRow::LanguageProperty),
            ("VocabProperty", TypeRow::VocabProperty),
            ("ListProperty", TypeRow::ListProperty),
            ("ListRelationship", TypeRow::ListRelationship),
            ("JsonProperty", TypeRow::JsonProperty),
            ("Property", TypeRow::Plain),
        ] {
            assert_eq!(row(served), expected, "{served}");
        }
    }

    #[test]
    fn types_of_one_row_fall_in_it_together_and_of_several_in_none() {
        let types = |served: &[&str]| served.iter().map(|served| AttributeType::from((*served).to_owned())).collect::<Vec<_>>();

        assert_eq!(TypeRow::of_all(&types(&["geo:json", "geo:point"])), Some(TypeRow::Location));
        assert_eq!(TypeRow::of_all(&types(&["Number", "Text"])), Some(TypeRow::Plain));
        assert_eq!(TypeRow::of_all(&types(&["Relationship", "Text"])), None);
        assert_eq!(TypeRow::of_all(&types(&[])), Some(TypeRow::Plain));
    }

    #[test]
    fn attribute_types_are_compared_without_case() {
        let scaffolded = types_without_case().scaffolded();

        assert_eq!(
            scaffolded.member("refDevice"),
            Some(&json!({
                "type": "Relationship",
                "object": object(
                    &RecordReference::attribute(&AttributeName::from("refDevice".to_owned()))
                        .unwrap()
                        .expression(ReadMember::Value),
                    &TypeName::new("Device").unwrap()
                )
                .as_str(),
                "objectType": "Device"
            }))
        );
        for name in ["seenAt", "fixedAt"] {
            assert_eq!(
                scaffolded.member(name),
                Some(&json!({"value": format!("{{{{ attributes.{name}.value }}}}"), "valueType": "DateTime"})),
                "{name}"
            );
        }
    }

    #[test]
    fn a_location_type_is_compared_exactly() {
        let scaffolded = upper_case_location_type().scaffolded();

        assert_eq!(scaffolded.member("area"), Some(&json!({"value": "{{ attributes.area.value }}"})));
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn the_ngsi_ld_type_names_give_those_types() {
        let scaffolded = ngsi_ld_types().scaffolded();

        for (name, kind, member) in [
            ("label", "LanguageProperty", "languageMap"),
            ("category", "VocabProperty", "vocab"),
            ("readings", "ListProperty", "valueList"),
            ("parts", "ListRelationship", "objectList"),
            ("settings", "JsonProperty", "json"),
        ] {
            let mut expected = Map::new();
            expected.insert("type".to_owned(), json!(kind));
            expected.insert(member.to_owned(), json!(format!("{{{{ attributes.{name}.value }}}}")));
            assert_eq!(scaffolded.member(name), Some(&Value::Object(expected)), "{name}");
        }
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn any_other_type_is_a_property() {
        let scaffolded = other_types().scaffolded();

        for name in ["count", "name", "on", "address", "comment", "temperature"] {
            assert_eq!(
                scaffolded.member(name),
                Some(&json!({"value": format!("{{{{ attributes.{name}.value }}}}")})),
                "{name}"
            );
        }
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn other_geometry_types_are_properties_with_a_report() {
        let scaffolded = other_geometry_types().scaffolded();
        let kinds = [
            "GeoProperty",
            "Point",
            "LineString",
            "Polygon",
            "MultiPoint",
            "MultiLineString",
            "MultiPolygon",
            "geo:multipoint",
        ];

        for index in 0..kinds.len() {
            assert_eq!(
                scaffolded.member(&format!("shape{index}")),
                Some(&json!({"value": format!("{{{{ attributes.shape{index}.value }}}}")})),
                "{index}"
            );
        }
        assert_eq!(
            scaffolded.notes(),
            kinds
                .iter()
                .enumerate()
                .map(|(index, kind)| format!(
                    "`Device`: `shape{index}` is of the type `{kind}`, which the record reads no geometry of; it is written as a Property holding the value as served"
                ))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn date_and_time_are_text_properties_with_a_report() {
        let scaffolded = date_and_time().scaffolded();

        assert_eq!(scaffolded.member("day"), Some(&json!({"value": "{{ attributes.day.value }}"})));
        assert_eq!(scaffolded.member("hour"), Some(&json!({"value": "{{ attributes.hour.value }}"})));
        assert_eq!(
            scaffolded.notes(),
            [("day", "Date"), ("hour", "Time")].map(|(name, kind)| format!(
                "`Device`: `{name}` is of the type `{kind}`; it is written as a Property holding the text as served, not read as a date or a time"
            ))
        );
    }

    #[test]
    fn types_of_several_kinds_give_a_property() {
        let scaffolded = types_of_several_kinds().scaffolded();

        assert_eq!(scaffolded.member("owner"), Some(&json!({"value": "{{ attributes.owner.value }}"})));
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: `owner` is served as `Relationship` and `Text`, types of several kinds; it is written as a Property"]
        );
    }

    #[test]
    fn a_geoproperty_reads_the_geometry() {
        assert_eq!(
            location().scaffolded().member("location"),
            Some(&json!({"type": "GeoProperty", "value": "{{ attributes.location.geometry }}"}))
        );
    }
}
