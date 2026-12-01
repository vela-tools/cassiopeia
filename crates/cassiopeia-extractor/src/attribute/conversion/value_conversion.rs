use crate::attribute::conversion::{
    attribute_conversion::ConversionOutput,
    geo_property::TextCoordinates,
    language_property::{LanguageMapConversion, LanguageTextConversion},
    source_parts::SourceParts,
};
use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
use cassiopeia_mapping::{
    conversion::{json_conversion::JsonConversion, list_conversion::ListConversion, property_conversion::PropertyConversion, value_reading::IdentifierReading},
    document::{coordinate_reading::CoordinateReading, language_map_reading::LanguageMapReading},
    reading::{read_context::ReadContext, value_refusal::ValueRefusal},
};
use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, time_reading::TimeReading};

/// How one declared value converts from the source values collected for it: the reading its type
/// declares, with the `geometry` policy of a type that reads geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ValueConversion {
    /// A `Property`'s value (ETSI GS CIM 009 v1.9.1 clause 4.5.2).
    Property(PropertyConversion, GeometryPolicy),
    /// A `GeoProperty`'s geometry (clause 4.7.1), its coordinates read as the reading says.
    GeoProperty(GeometryTarget, GeometryPolicy, CoordinateReading),
    /// A `ListProperty`'s list (clause 4.5.23).
    ListProperty(ListConversion, GeometryPolicy),
    /// A `JsonProperty`'s raw JSON (clause 4.5.24).
    JsonProperty(JsonConversion),
    /// A `LanguageProperty`'s `languageMap`, read from one source as the reading says (clause
    /// 4.5.18).
    LanguageMap(LanguageMapReading),
    /// One entry of a `languageMap` declared entry by entry (clause 4.5.18).
    LanguageText,
    /// A `VocabProperty`'s vocabulary IRI (clause 4.5.20).
    VocabProperty(IdentifierReading),
}

impl ValueConversion {
    /// Converts the source values collected for one declaration into what it produces as `O`: an
    /// attribute's own content, or the raw JSON a member of an object nested `mappings` assemble
    /// contributes, reading a time as `time` says and counting in `omitted` each null left out.
    ///
    /// Each type converts in its own module, so each keeps or refuses a value by its own clause: a
    /// `Property` and a `ListProperty` leave out every null, since none can sit in an NGSI-LD Value
    /// (ETSI GS CIM 009 v1.9.1 clause 4.5.0), and count each; a `JsonProperty` keeps every null,
    /// since its `json` member is never interpreted (clause 4.5.24.2); and a `GeoProperty`, a
    /// `VocabProperty`, and a `LanguageProperty` hold only the geometry, IRI, or `languageMap` they
    /// read (clauses 4.7.1, 4.5.20, and 4.5.18).
    ///
    /// `Ok(None)` means the source carried no value.
    ///
    /// # Errors
    /// Returns the [`ValueRefusal`] naming what the declaration could not take.
    pub(crate) fn convert<O: ConversionOutput>(self, parts: SourceParts, time: TimeReading<'_>, omitted: &mut OmittedNulls) -> Result<Option<O>, ValueRefusal> {
        let mut ctx = ReadContext {
            policy: self.policy(),
            time,
            omitted,
        };
        match self {
            ValueConversion::Property(conversion, _) => O::convert(conversion, parts, &mut ctx),
            ValueConversion::GeoProperty(target, _, CoordinateReading::V4) => O::convert(target, parts, &mut ctx),
            ValueConversion::GeoProperty(target, _, CoordinateReading::FromText) => O::convert(TextCoordinates(target), parts, &mut ctx),
            ValueConversion::ListProperty(conversion, _) => O::convert(conversion, parts, &mut ctx),
            ValueConversion::JsonProperty(conversion) => O::convert(conversion, parts, &mut ctx),
            ValueConversion::LanguageMap(reading) => O::convert(LanguageMapConversion(reading), parts, &mut ctx),
            ValueConversion::LanguageText => O::convert(LanguageTextConversion, parts, &mut ctx),
            ValueConversion::VocabProperty(reading) => O::convert(reading, parts, &mut ctx),
        }
    }

    /// What may be lost bringing a geometry the conversion reads to the type it names: the policy
    /// the declaration states, or lossless-only for a type that reads no geometry.
    fn policy(self) -> GeometryPolicy {
        match self {
            ValueConversion::Property(_, policy) | ValueConversion::GeoProperty(_, policy, _) | ValueConversion::ListProperty(_, policy) => policy,
            ValueConversion::JsonProperty(_) | ValueConversion::LanguageMap(_) | ValueConversion::LanguageText | ValueConversion::VocabProperty(_) => {
                GeometryPolicy::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::conversion::{source_parts::SourceParts, value_conversion::ValueConversion};
    use cassiopeia_geometry::{
        error::GeometryError,
        geometry::{GeometryKind, NgsiLdGeometry},
        policy::GeometryPolicy,
        refusal::GeometryRefusal,
        strategy::ConversionStrategy,
        target::GeometryTarget,
    };
    use cassiopeia_ir::attribute_content::AttributeContent;
    use cassiopeia_mapping::{
        conversion::{
            json_conversion::JsonConversion,
            list_conversion::ListConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        document::{coordinate_reading::CoordinateReading, language_map_reading::LanguageMapReading},
        reading::value_refusal::ValueRefusal,
    };
    use cassiopeia_ngsi_ld::{
        entity::attribute::vocab_term::VocabTerm,
        value::{
            omitted_nulls::OmittedNulls,
            time_reading::TimeReading,
            types::{Number, Value},
        },
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use smallvec::smallvec;

    /// What converting `parts` through `conversion` produces, as an attribute's own content.
    fn convert(conversion: ValueConversion, parts: SourceParts) -> Result<Option<AttributeContent>, ValueRefusal> {
        conversion.convert(parts, TimeReading::default(), &mut OmittedNulls::default())
    }

    /// The policy that folds a multi-geometry into its largest member.
    fn largest() -> GeometryPolicy {
        GeometryPolicy::builder().convert(Some(ConversionStrategy::Largest)).build()
    }

    /// A `MultiPolygon` of two squares, which no `Polygon` holds without losing one of them.
    fn two_squares() -> JsonValue {
        json!({
            "type": "MultiPolygon",
            "coordinates": [
                [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]],
                [[[5.0, 5.0], [8.0, 5.0], [8.0, 8.0], [5.0, 5.0]]],
            ],
        })
    }

    /// The kind of every geometry `value` is or holds.
    fn geometry_kinds(value: Value) -> Vec<GeometryKind> {
        match value {
            Value::Geospatial(geometry) => vec![geometry.kind()],
            Value::Array(items) => items.into_iter().flat_map(geometry_kinds).collect(),
            Value::Boolean(_) | Value::Number(_) | Value::String(_) | Value::Temporal(_) | Value::Object(_) => Vec::new(),
        }
    }

    /// Every conversion that reads a geometry, each reading `two_squares` as a `Polygon` under
    /// `policy`, with the parts it reads them from.
    fn polygon_conversions(policy: GeometryPolicy) -> [(&'static str, ValueConversion, SourceParts); 3] {
        let polygon = GeometryTarget::Coerce(GeometryKind::Polygon);
        [
            (
                "Property",
                ValueConversion::Property(PropertyConversion::One(ValueReading::Geometry(polygon)), policy),
                smallvec![two_squares()],
            ),
            (
                "GeoProperty",
                ValueConversion::GeoProperty(polygon, policy, CoordinateReading::V4),
                smallvec![two_squares()],
            ),
            (
                "ListProperty",
                ValueConversion::ListProperty(ListConversion::Each(ValueReading::Geometry(polygon)), policy),
                smallvec![json!([two_squares()])],
            ),
        ]
    }

    #[test]
    fn a_property_conversion_reads_its_value_through_the_property_type() {
        let conversion = ValueConversion::Property(PropertyConversion::One(ValueReading::Integer), GeometryPolicy::default());

        assert_eq!(
            convert(conversion, smallvec![json!("7")]),
            Ok(Some(AttributeContent::Value(Value::Number(Number::Integer(7)))))
        );
    }

    #[test]
    fn a_geo_property_conversion_reads_its_geometry_through_the_geo_property_type() {
        let conversion = ValueConversion::GeoProperty(GeometryTarget::Preserve, GeometryPolicy::default(), CoordinateReading::V4);

        assert_eq!(
            convert(conversion, smallvec![json!({"type": "Point", "coordinates": [14.5, 46.05]})]),
            Ok(Some(AttributeContent::Value(Value::Geospatial(Box::new(NgsiLdGeometry::Point {
                coordinates: [14.5, 46.05].into(),
            })))))
        );
    }

    #[test]
    fn a_list_property_conversion_gathers_its_list_through_the_list_property_type() {
        let conversion = ValueConversion::ListProperty(ListConversion::AsRead, GeometryPolicy::default());

        assert_eq!(
            convert(conversion, smallvec![json!(["BS", "IN"])]),
            Ok(Some(AttributeContent::Value(Value::try_from(json!(["BS", "IN"])).unwrap())))
        );
    }

    #[test]
    fn a_json_property_conversion_keeps_its_raw_json_through_the_json_property_type() {
        let content = convert(ValueConversion::JsonProperty(JsonConversion::Json), smallvec![json!({"a": 1, "b": null})])
            .unwrap()
            .unwrap();

        assert_eq!(JsonValue::from(content.try_unwrap_json().unwrap()), json!({"a": 1, "b": null}));
    }

    #[test]
    fn a_language_map_conversion_reads_its_map_through_the_language_property_type() {
        let content = convert(
            ValueConversion::LanguageMap(LanguageMapReading::V4),
            smallvec![json!({"en": "Hello", "sl": "Zdravo"})],
        )
        .unwrap()
        .unwrap();

        let AttributeContent::Language(map) = content else {
            panic!("expected a language map, got {content:?}");
        };
        assert_eq!(
            map.iter()
                .map(|(tag, text)| (tag.as_str(), text.strings().first().as_str()))
                .collect::<Vec<_>>(),
            [("en", "Hello"), ("sl", "Zdravo")]
        );
    }

    #[test]
    fn a_language_text_conversion_reads_one_entry_as_its_localized_string() {
        assert_eq!(
            convert(ValueConversion::LanguageText, smallvec![json!("Hello")]),
            Ok(Some(AttributeContent::Value(Value::String("Hello".into()))))
        );
    }

    #[test]
    fn a_vocab_property_conversion_reads_its_iri_through_the_vocab_property_type() {
        assert_eq!(
            convert(
                ValueConversion::VocabProperty(IdentifierReading::Iri),
                smallvec![json!("https://example.org/level/high")]
            ),
            Ok(Some(AttributeContent::Vocab(vec1::vec1![
                VocabTerm::new("https://example.org/level/high").unwrap()
            ])))
        );
    }

    #[test]
    fn a_lossy_geometry_is_refused_under_the_default_policy_by_every_conversion_that_reads_one() {
        for (label, conversion, parts) in polygon_conversions(GeometryPolicy::default()) {
            assert_eq!(
                convert(conversion, parts),
                Err(ValueRefusal::Geometry(GeometryRefusal::Inadmissible(GeometryError::AmbiguousMultiGeometry {
                    origin: GeometryKind::MultiPolygon,
                    members: 2,
                }))),
                "{label}"
            );
        }
    }

    #[test]
    fn a_lossy_geometry_is_accepted_under_the_policy_the_conversion_carries() {
        for (label, conversion, parts) in polygon_conversions(largest()) {
            let content = convert(conversion, parts).unwrap().unwrap_or_else(|| panic!("{label} read no value"));

            let AttributeContent::Value(value) = content else {
                panic!("{label} produced {content:?}");
            };
            assert_eq!(geometry_kinds(value), [GeometryKind::Polygon], "{label}");
        }
    }

    #[test]
    fn a_conversion_that_reads_geometry_applies_the_policy_its_declaration_states() {
        for (label, conversion, _) in polygon_conversions(largest()) {
            assert_eq!(conversion.policy(), largest(), "{label}");
        }
    }

    #[test]
    fn a_conversion_that_reads_no_geometry_applies_the_default_policy() {
        for conversion in [
            ValueConversion::JsonProperty(JsonConversion::Json),
            ValueConversion::LanguageMap(LanguageMapReading::V4),
            ValueConversion::LanguageText,
            ValueConversion::VocabProperty(IdentifierReading::Urn),
        ] {
            assert_eq!(conversion.policy(), GeometryPolicy::default(), "{conversion:?}");
        }
    }
}
