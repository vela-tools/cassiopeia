use crate::{
    attribute_reading::Decision,
    object_type_metadata::OBJECT_TYPE,
    observed_time::{ObservedAtSource, TIME_INSTANT, TIMESTAMP},
    percent_decoding::PercentDecoding,
    record_reference::{ReadMember, RecordReference},
};
use cassiopeia_mapping::template::TemplateSource;
use cassiopeia_ngsi_v2::{entity::builtin_attribute::BuiltinAttribute, metadata_name::MetadataName};

/// The metadata Smart Data Models write a value's unit under, read into a Property's `unitCode`.
pub(crate) const UNIT_CODE: &str = "unitCode";

/// The metadata that instruct the broker and say nothing about the value.
const BROKER_INSTRUCTIONS: [&str; 3] = ["ignoreType", "evalPriority", "TextUnrestricted"];

/// What one metadata of an attribute is written as, by the table of metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataReading {
    /// Nothing: `dateCreated` and `dateModified`, which the system that stores the entity generates
    /// (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2), and the metadata that instruct the broker.
    NotWritten,
    /// The attribute's `observedAt`: `TimeInstant` or `timestamp` (clause 4.8).
    ObservedAt,
    /// The Property's `unitCode` (clause 4.5.2.2).
    UnitCode,
    /// The Relationship's `objectType`, by the rule of relationships (clause 4.5.3.2).
    ObjectType,
    /// A sub-attribute of the kind its own type gives (clause 4.5.2.2).
    SubAttribute,
}

impl MetadataReading {
    /// What the metadata `name` of an attribute written as `parent` is written as.
    ///
    /// `unitCode` is a member of a Property only, and `objectType` of a Relationship only, so on any
    /// other attribute each is a sub-attribute, which the names reserved inside a declaration rename:
    /// an attribute of the type `Relationship` written as a Property keeps the type its metadata
    /// names.
    #[must_use]
    pub fn of(name: &MetadataName, parent: &Decision) -> MetadataReading {
        let name = name.as_str();
        if name == BuiltinAttribute::DateCreated.name() || name == BuiltinAttribute::DateModified.name() || BROKER_INSTRUCTIONS.contains(&name) {
            MetadataReading::NotWritten
        } else if name == TIME_INSTANT || name == TIMESTAMP {
            MetadataReading::ObservedAt
        } else if name == UNIT_CODE && matches!(parent, Decision::Property(_)) {
            MetadataReading::UnitCode
        } else if name == OBJECT_TYPE && matches!(parent, Decision::Relationship(_)) {
            MetadataReading::ObjectType
        } else {
            MetadataReading::SubAttribute
        }
    }
}

/// The `observedAt` template of the attribute `attribute` reads, whose entities carried their time
/// as `source` says: a plain reference to the one metadata, or the template that reads `TimeInstant`
/// where an entity carries it and `timestamp` else.
#[must_use]
pub fn observed_at(attribute: &RecordReference, source: ObservedAtSource) -> Option<TemplateSource> {
    let time_instant = || attribute.metadata(&MetadataName::from(TIME_INSTANT.to_owned()));
    let timestamp = || attribute.metadata(&MetadataName::from(TIMESTAMP.to_owned()));
    let read = |metadata: RecordReference| metadata.read(ReadMember::Value, PercentDecoding::AsServed);
    match source {
        ObservedAtSource::None => None,
        ObservedAtSource::TimeInstant => time_instant().map(read),
        ObservedAtSource::Timestamp => timestamp().map(read),
        ObservedAtSource::Either => {
            let time_instant = time_instant()?;
            let timestamp = timestamp()?;
            Some(TemplateSource::new(format!(
                "{{% if {} %}}{{{{ {} }}}}{{% elif {} %}}{{{{ {} }}}}{{% endif %}}",
                time_instant.path(),
                time_instant.expression(ReadMember::Value),
                timestamp.path(),
                timestamp.expression(ReadMember::Value)
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_reading::{Decision, PropertyReading},
        metadata_reading::{MetadataReading, observed_at},
        observed_time::ObservedAtSource,
        percent_decoding::PercentDecoding,
        record_reference::RecordReference,
        relationship_target::ObjectForm,
        test_cases::{both_observed_times, location_metadata, other_metadata, repaired_metadata_name, timestamp_alone, unit_codes, unwritten_metadata},
    };
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, metadata_name::MetadataName};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn reading(name: &str, parent: &Decision) -> MetadataReading {
        MetadataReading::of(&MetadataName::from(name.to_owned()), parent)
    }

    #[test]
    fn builtin_and_control_metadata_are_read_as_nothing() {
        let property = Decision::Property(PropertyReading::AsServed(PercentDecoding::AsServed));
        for name in ["dateCreated", "dateModified", "ignoreType", "evalPriority", "TextUnrestricted"] {
            assert_eq!(reading(name, &property), MetadataReading::NotWritten, "{name}");
        }
    }

    #[test]
    fn unit_code_is_read_into_a_property_only() {
        let property = Decision::Property(PropertyReading::AsServed(PercentDecoding::AsServed));

        assert_eq!(reading("unitCode", &property), MetadataReading::UnitCode);
        assert_eq!(reading("unitCode", &Decision::GeoProperty), MetadataReading::SubAttribute);
    }

    #[test]
    fn object_type_is_read_into_a_relationship_only() {
        let relationship = Decision::Relationship(ObjectForm::Whole);

        assert_eq!(reading("objectType", &relationship), MetadataReading::ObjectType);
        for parent in [
            Decision::Property(PropertyReading::DateTime),
            Decision::Property(PropertyReading::AsServed(PercentDecoding::AsServed)),
        ] {
            assert_eq!(reading("objectType", &parent), MetadataReading::SubAttribute, "{parent:?}");
        }
        assert_eq!(reading("accuracy", &relationship), MetadataReading::SubAttribute);
        assert_eq!(reading("TimeInstant", &relationship), MetadataReading::ObservedAt);
    }

    #[test]
    fn a_repaired_metadata_name_is_a_sub_attribute_read_by_its_served_name() {
        let scaffolded = repaired_metadata_name().scaffolded();

        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({
                "value": "{{ attributes.n.value }}",
                "accuracy_pct": {"value": "{% if attributes.n.metadata['accuracy-pct'] %}{{ attributes.n.metadata['accuracy-pct'].value }}{% endif %}"}
            }))
        );
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: the metadata `accuracy-pct` of `n` is no NGSI-LD name; it is written as `accuracy_pct`"]
        );
    }

    #[test]
    fn the_observed_time_reads_one_metadata_or_either() {
        let no2 = RecordReference::attribute(&AttributeName::from("NO2".to_owned())).unwrap();

        assert_eq!(
            observed_at(&no2, ObservedAtSource::Timestamp).map(|template| template.to_string()),
            Some("{{ attributes.NO2.metadata.timestamp.value }}".to_owned())
        );
        assert_eq!(
            observed_at(&no2, ObservedAtSource::Either).map(|template| template.to_string()),
            Some(
                "{% if attributes.NO2.metadata.TimeInstant %}{{ attributes.NO2.metadata.TimeInstant.value }}{% elif attributes.NO2.metadata.timestamp %}{{ attributes.NO2.metadata.timestamp.value }}{% endif %}"
                    .to_owned()
            )
        );
        assert_eq!(observed_at(&no2, ObservedAtSource::None), None);
    }

    #[test]
    fn time_instant_wins_over_timestamp() {
        let scaffolded = both_observed_times().scaffolded();

        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({"value": "{{ attributes.n.value }}", "observedAt": "{{ attributes.n.metadata.TimeInstant.value }}"}))
        );
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: `n` carries both `TimeInstant` and `timestamp`; observedAt reads `TimeInstant`"]
        );
    }

    #[test]
    fn timestamp_alone_is_the_observed_time() {
        let scaffolded = timestamp_alone().scaffolded();

        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({"value": "{{ attributes.n.value }}", "observedAt": "{{ attributes.n.metadata.timestamp.value }}"}))
        );
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn unit_code_is_lifted_on_a_property_only() {
        let scaffolded = unit_codes().scaffolded();

        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({"value": "{{ attributes.n.value }}", "unitCode": "{{ attributes.n.metadata.unitCode.value }}"}))
        );
        assert_eq!(
            scaffolded.member("location"),
            Some(&json!({
                "type": "GeoProperty",
                "value": "{{ attributes.location.geometry }}",
                "unitCode_": {"value": "{{ attributes.location.metadata.unitCode.value }}"}
            }))
        );
        assert_eq!(
            scaffolded.member("label"),
            Some(&json!({
                "type": "LanguageProperty",
                "languageMap": "{{ attributes.label.value }}",
                "unitCode_": {"value": "{{ attributes.label.metadata.unitCode.value }}"}
            }))
        );
        assert_eq!(
            scaffolded.notes(),
            ["location", "label"].map(|name| format!(
                "`Device`: the metadata `unitCode` of `{name}` is written as `unitCode_`: the mapping reader reads it inside a declaration as a member or a directive"
            ))
        );
    }

    #[test]
    fn builtin_and_control_metadata_are_not_written() {
        let scaffolded = unwritten_metadata().scaffolded();

        assert_eq!(scaffolded.member("n"), Some(&json!({"value": "{{ attributes.n.value }}"})));
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn other_metadata_is_a_sub_attribute_of_its_own_kind() {
        let scaffolded = other_metadata().scaffolded();

        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({
                "value": "{{ attributes.n.value }}",
                "accuracy": {"value": "{{ attributes.n.metadata.accuracy.value }}"},
                "measuredBy": {"type": "Relationship", "object": "{{ attributes.n.metadata.measuredBy.value }}"},
                "calibratedAt": {"value": "{{ attributes.n.metadata.calibratedAt.value }}", "valueType": "DateTime"}
            }))
        );
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn a_metadata_of_a_location_type_is_a_sub_property() {
        let scaffolded = location_metadata().scaffolded();

        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({"value": "{{ attributes.n.value }}", "position": {"value": "{{ attributes.n.metadata.position.value }}"}}))
        );
        assert_eq!(
            scaffolded.notes(),
            [
                "`Device`: the metadata `position` of `n` is of the type `geo:point`, and the record reads a geometry of attributes only; it is written as a sub-Property holding the value as served"
            ]
        );
    }
}
