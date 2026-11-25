use crate::attribute::conversion::value_conversion::ValueConversion;
use cassiopeia_mapping::{
    conversion::value_reading::IdentifierReading,
    document::{
        attribute_declaration::AttributeDeclaration,
        geo_property_declaration::GeoPropertyValue,
        json_property_declaration::JsonPropertyValue,
        language_map_reading::LanguageMapReading,
        language_property_declaration::{LanguageMapDeclaration, LanguageValue},
        list_property_declaration::ListPropertyValue,
        member_declaration::MemberDeclaration,
        property_declaration::PropertyValue,
        template_form::Compiled,
        value_declaration::ValueDeclaration,
        vocab_property_declaration::VocabPropertyValue,
        vocab_template::VocabTemplate,
    },
};
use vec1::Vec1;

/// The value one declaration states, as the record is read for it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum DeclaredValue<'d> {
    /// A value read from the record and converted whole.
    Read {
        /// Where the value is read from.
        value: &'d ValueDeclaration<Compiled>,
        /// How what is read converts.
        conversion: ValueConversion,
    },
    /// A `languageMap` declared entry by entry, each entry read and converted on its own as the
    /// reading says (ETSI GS CIM 009 v1.9.1 clause 4.5.18).
    LanguageMap(&'d LanguageMapDeclaration<Compiled>, LanguageMapReading),
    /// A `vocab` declared value by value, each rendered and read on its own (clause 4.5.20.2).
    Vocab {
        /// The values, in order.
        terms: &'d Vec1<VocabTemplate<Compiled>>,
        /// The identifier each value is read as, when one is declared.
        reading: Option<IdentifierReading>,
    },
}

impl<'d> DeclaredValue<'d> {
    /// The value `declaration` states, or `None` for a relationship, whose objects travel on the
    /// entity rather than being read here.
    pub(crate) fn of_declaration(declaration: &'d AttributeDeclaration<Compiled>) -> Option<DeclaredValue<'d>> {
        match declaration {
            AttributeDeclaration::Property(declaration) => Some(DeclaredValue::of_property(declaration.value())),
            AttributeDeclaration::GeoProperty(declaration) => Some(DeclaredValue::of_geo_property(declaration.value())),
            AttributeDeclaration::LanguageProperty(declaration) => Some(DeclaredValue::of_language_property(declaration.value(), *declaration.reading())),
            AttributeDeclaration::VocabProperty(declaration) => Some(DeclaredValue::of_vocab_property(declaration.value())),
            AttributeDeclaration::ListProperty(declaration) => Some(DeclaredValue::of_list_property(declaration.value())),
            AttributeDeclaration::JsonProperty(declaration) => Some(DeclaredValue::of_json_property(declaration.value())),
            AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_) => None,
        }
    }

    /// The value one member of a structured value states.
    pub(crate) fn of_member(member: &'d MemberDeclaration<Compiled>) -> DeclaredValue<'d> {
        match member {
            MemberDeclaration::Property(value) => DeclaredValue::of_property(value),
            MemberDeclaration::GeoProperty(value) => DeclaredValue::of_geo_property(value),
            MemberDeclaration::LanguageProperty(value) => DeclaredValue::of_language_property(value, LanguageMapReading::V4),
            MemberDeclaration::VocabProperty(value) => DeclaredValue::of_vocab_property(value),
            MemberDeclaration::ListProperty(value) => DeclaredValue::of_list_property(value),
            MemberDeclaration::JsonProperty(value) => DeclaredValue::of_json_property(value),
        }
    }

    fn of_property(value: &'d PropertyValue<Compiled>) -> DeclaredValue<'d> {
        DeclaredValue::Read {
            value: value.value(),
            conversion: ValueConversion::Property(value.reading(), value.geometry()),
        }
    }

    fn of_geo_property(value: &'d GeoPropertyValue<Compiled>) -> DeclaredValue<'d> {
        DeclaredValue::Read {
            value: value.value(),
            conversion: ValueConversion::GeoProperty(value.target(), value.geometry(), value.coordinates()),
        }
    }

    const fn of_language_property(value: &'d LanguageValue<Compiled>, reading: LanguageMapReading) -> DeclaredValue<'d> {
        match value {
            LanguageValue::Map(entries) => DeclaredValue::LanguageMap(entries, reading),
            LanguageValue::Whole(value) => DeclaredValue::Read {
                value,
                conversion: ValueConversion::LanguageMap(reading),
            },
        }
    }

    const fn of_vocab_property(value: &'d VocabPropertyValue<Compiled>) -> DeclaredValue<'d> {
        match value {
            VocabPropertyValue::Terms { terms, reading } => DeclaredValue::Vocab { terms, reading: *reading },
            VocabPropertyValue::V4 { value, reading } => DeclaredValue::Read {
                value,
                conversion: ValueConversion::VocabProperty(*reading),
            },
        }
    }

    fn of_list_property(value: &'d ListPropertyValue<Compiled>) -> DeclaredValue<'d> {
        DeclaredValue::Read {
            value: value.value(),
            conversion: ValueConversion::ListProperty(value.reading(), value.geometry()),
        }
    }

    fn of_json_property(value: &'d JsonPropertyValue<Compiled>) -> DeclaredValue<'d> {
        DeclaredValue::Read {
            value: value.value(),
            conversion: ValueConversion::JsonProperty(value.reading()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::{conversion::value_conversion::ValueConversion, declared_value::DeclaredValue, resolution_fixture::Resolution};
    use cassiopeia_geometry::{geometry::GeometryKind, policy::GeometryPolicy, strategy::ConversionStrategy, target::GeometryTarget};
    use cassiopeia_mapping::{
        conversion::{
            json_conversion::JsonConversion,
            list_conversion::ListConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        document::{
            attribute_declaration::AttributeDeclaration,
            coordinate_reading::CoordinateReading,
            language_map_reading::LanguageMapReading,
            template_form::Compiled,
            value_declaration::ValueDeclaration,
            vocab_property_declaration::VocabPropertyValue,
        },
    };
    use cassiopeia_ngsi_ld::entity::attribute::language_key::LanguageKey;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    /// The policy that folds a multi-geometry into its largest member.
    fn largest() -> GeometryPolicy {
        GeometryPolicy::builder().convert(Some(ConversionStrategy::Largest)).build()
    }

    /// The policy that takes a geometry's centroid.
    fn centroid() -> GeometryPolicy {
        GeometryPolicy::builder().convert(Some(ConversionStrategy::Centroid)).build()
    }

    /// What `declared` reads from and how it converts, which a value read whole has.
    fn read_whole(declared: Option<DeclaredValue<'_>>) -> (&ValueDeclaration<Compiled>, ValueConversion) {
        match declared {
            Some(DeclaredValue::Read { value, conversion }) => (value, conversion),
            other @ (Some(DeclaredValue::LanguageMap(..) | DeclaredValue::Vocab { .. }) | None) => panic!("expected a value read whole, got {other:?}"),
        }
    }

    #[test]
    fn a_property_is_read_whole_through_the_reading_it_declares() {
        let resolution = Resolution::new(r#"{ source: "{{ v }}", transformation: "integer" }"#, json!({}));
        let AttributeDeclaration::Property(property) = resolution.declaration() else {
            panic!("expected a Property");
        };

        let (value, conversion) = read_whole(DeclaredValue::of_declaration(resolution.declaration()));

        assert_eq!(value, property.value().value());
        assert_eq!(
            conversion,
            ValueConversion::Property(PropertyConversion::One(ValueReading::Integer), GeometryPolicy::default())
        );
    }

    #[test]
    fn a_geo_property_is_read_whole_with_its_target_and_geometry_policy() {
        let resolution = Resolution::new(
            r#"{ type: "GeoProperty", source: "{{ v }}", transformation: "point", geometry: { convert: "centroid" } }"#,
            json!({}),
        );
        let AttributeDeclaration::GeoProperty(geo_property) = resolution.declaration() else {
            panic!("expected a GeoProperty");
        };

        let (value, conversion) = read_whole(DeclaredValue::of_declaration(resolution.declaration()));

        assert_eq!(value, geo_property.value().value());
        assert_eq!(
            conversion,
            ValueConversion::GeoProperty(GeometryTarget::Coerce(GeometryKind::Point), centroid(), CoordinateReading::V4)
        );
    }

    #[test]
    fn a_language_property_read_from_one_source_is_read_whole_as_its_language_map() {
        let resolution = Resolution::new(r#"{ type: "LanguageProperty", source: "{{ v }}" }"#, json!({}));

        let (_, conversion) = read_whole(DeclaredValue::of_declaration(resolution.declaration()));

        assert_eq!(conversion, ValueConversion::LanguageMap(LanguageMapReading::V4));
    }

    #[test]
    fn a_language_property_declared_entry_by_entry_is_its_entries() {
        let resolution = Resolution::new(
            r#"{ type: "LanguageProperty", languageMap: { en: { source: "{{ en }}" }, sl: { source: "{{ sl }}" } } }"#,
            json!({}),
        );

        let Some(DeclaredValue::LanguageMap(entries, _)) = DeclaredValue::of_declaration(resolution.declaration()) else {
            panic!("expected a language map declared entry by entry");
        };

        assert_eq!(entries.keys().map(LanguageKey::as_str).collect::<Vec<_>>(), ["en", "sl"]);
    }

    #[test]
    fn a_vocab_property_is_read_whole_through_the_identifier_reading_it_declares() {
        let resolution = Resolution::new(r#"{ type: "VocabProperty", source: "{{ v }}", transformation: "urn" }"#, json!({}));
        let AttributeDeclaration::VocabProperty(vocab_property) = resolution.declaration() else {
            panic!("expected a VocabProperty");
        };

        let (value, conversion) = read_whole(DeclaredValue::of_declaration(resolution.declaration()));

        let VocabPropertyValue::V4 { value: declared, .. } = vocab_property.value() else {
            panic!("a v4 vocab read from its source");
        };
        assert_eq!(value, declared);
        assert_eq!(conversion, ValueConversion::VocabProperty(IdentifierReading::Urn));
    }

    #[test]
    fn a_list_property_is_read_whole_with_its_item_reading_and_geometry_policy() {
        let resolution = Resolution::new(
            r#"{ type: "ListProperty", source: "{{ v }}", transformation: "polygon", geometry: { convert: "largest" } }"#,
            json!({}),
        );
        let AttributeDeclaration::ListProperty(list_property) = resolution.declaration() else {
            panic!("expected a ListProperty");
        };

        let (value, conversion) = read_whole(DeclaredValue::of_declaration(resolution.declaration()));

        assert_eq!(value, list_property.value().value());
        assert_eq!(
            conversion,
            ValueConversion::ListProperty(
                ListConversion::Each(ValueReading::Geometry(GeometryTarget::Coerce(GeometryKind::Polygon))),
                largest()
            )
        );
    }

    #[test]
    fn a_json_property_is_read_whole_through_the_json_conversion_it_declares() {
        let resolution = Resolution::new(r#"{ type: "JsonProperty", source: "{{ v }}", transformation: "object" }"#, json!({}));
        let AttributeDeclaration::JsonProperty(json_property) = resolution.declaration() else {
            panic!("expected a JsonProperty");
        };

        let (value, conversion) = read_whole(DeclaredValue::of_declaration(resolution.declaration()));

        assert_eq!(value, json_property.value().value());
        assert_eq!(conversion, ValueConversion::JsonProperty(JsonConversion::Object));
    }

    #[test]
    fn a_relationship_declares_no_value_since_its_objects_travel_on_the_entity() {
        for attribute in [
            r#"{ type: "Relationship", source: "{{ v }}", target: { entity: "Asset" } }"#,
            r#"{ type: "ListRelationship", source: "{{ v }}", target: { entity: "Asset" } }"#,
        ] {
            let resolution = Resolution::new(attribute, json!({}));

            assert!(DeclaredValue::of_declaration(resolution.declaration()).is_none(), "{attribute}");
        }
    }

    #[test]
    fn every_kind_of_member_of_a_structured_value_is_read_as_the_type_it_names() {
        let resolution = Resolution::new(
            r#"{
                mappings: {
                    count: { source: "{{ v }}", transformation: "integer" },
                    place: { type: "GeoProperty", source: "{{ v }}", transformation: "point", geometry: { convert: "centroid" } },
                    title: { type: "LanguageProperty", source: "{{ v }}" },
                    kind: { type: "VocabProperty", source: "{{ v }}" },
                    codes: { type: "ListProperty", source: "{{ v }}", transformation: "polygon", geometry: { convert: "largest" } },
                    extra: { type: "JsonProperty", source: "{{ v }}", transformation: "array" },
                    names: { type: "LanguageProperty", languageMap: { en: { source: "{{ en }}" } } },
                },
            }"#,
            json!({}),
        );
        let AttributeDeclaration::Property(property) = resolution.declaration() else {
            panic!("expected a Property");
        };
        let ValueDeclaration::Members(members) = property.value().value() else {
            panic!("expected members");
        };

        let declared = members
            .iter()
            .map(|(key, member)| {
                let conversion = match DeclaredValue::of_member(member) {
                    DeclaredValue::Read { conversion, .. } => Some(conversion),
                    DeclaredValue::LanguageMap(..) | DeclaredValue::Vocab { .. } => None,
                };
                (key.as_str(), conversion)
            })
            .collect::<Vec<_>>();

        assert_eq!(
            declared,
            [
                (
                    "count",
                    Some(ValueConversion::Property(
                        PropertyConversion::One(ValueReading::Integer),
                        GeometryPolicy::default()
                    ))
                ),
                (
                    "place",
                    Some(ValueConversion::GeoProperty(
                        GeometryTarget::Coerce(GeometryKind::Point),
                        centroid(),
                        CoordinateReading::V4
                    ))
                ),
                ("title", Some(ValueConversion::LanguageMap(LanguageMapReading::V4))),
                ("kind", Some(ValueConversion::VocabProperty(IdentifierReading::Iri))),
                (
                    "codes",
                    Some(ValueConversion::ListProperty(
                        ListConversion::Each(ValueReading::Geometry(GeometryTarget::Coerce(GeometryKind::Polygon))),
                        largest()
                    ))
                ),
                ("extra", Some(ValueConversion::JsonProperty(JsonConversion::Array))),
                ("names", None),
            ]
        );
    }
}
