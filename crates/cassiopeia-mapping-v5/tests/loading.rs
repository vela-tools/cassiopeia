//! What a mapping format v5 document loads as, and what it is refused for, naming the declaration
//! and the reason.

#[cfg(test)]
mod print_round_trip;

#[cfg(test)]
mod tests {
    use crate::print_round_trip::assert_prints_back;
    use cassiopeia_mapping::{
        conversion::{property_conversion::PropertyConversion, reading_name::ReadingName, value_reading::ValueReading},
        document::{
            attribute_declaration::AttributeDeclaration,
            dataset_id_declaration::DatasetIdDeclaration,
            item_binding::ItemBinding,
            item_source::ItemSource,
            mapping_document::MappingDocument,
            template_form::Written,
            vocab_property_declaration::VocabPropertyValue,
            vocab_template::VocabTemplate,
        },
        error::MappingError,
        reading::required_value::RequiredValue,
        refusal::{json_shape::JsonShape, refusal_reason::RefusalReason, specification_table::SpecificationTable},
        template::{
            TemplateSource,
            compile_error::TemplateCompileError,
            runner::TemplateRunner,
            template_namespaces::TemplateNamespaces,
            uri::uri_template::UriTemplate,
            v4_filter::V4Filter,
        },
    };
    use cassiopeia_mapping_v5::read::{compile, read};
    use cassiopeia_ngsi_ld::{
        entity::{attribute::NgsiLdAttributeKind, reserved_member::ReservedName, type_name::TypeName},
        value::types::TemporalValueType,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::path::Path;

    /// `document` read as `m.json5`, checked to print back as itself when it loads.
    fn loaded(document: &str) -> Result<MappingDocument, MappingError> {
        read(document, Path::new("m.json5")).inspect(assert_prints_back)
    }

    /// A document of one entity template `s` declaring `attributes`, a JSON5 object's members.
    fn entity(attributes: &str) -> String {
        format!(r#"{{ version: "v5", entities: {{ s: {{ id: "urn:ngsi-ld:T:1", type: "T", {attributes} }} }} }}"#)
    }

    /// A document of one entity template `s` declaring `members`, a JSON5 object's members, beside its
    /// `id`.
    fn modelled(members: &str) -> String {
        format!(r#"{{ version: "v5", entities: {{ s: {{ id: "urn:ngsi-ld:T:1", {members} }} }} }}"#)
    }

    /// The types and the data models the one entity template of `document` loads with.
    fn types_and_models(document: &str) -> (JsonValue, Vec<String>) {
        let document = loaded(document).unwrap();
        let template = &document.entities()[0];
        (
            serde_json::to_value(template.entity_type()).unwrap(),
            template.data_models().iter().map(ToString::to_string).collect(),
        )
    }

    /// The path and the reason `document` is refused for.
    fn refusal(document: &str) -> (String, RefusalReason) {
        match loaded(document) {
            Err(MappingError::Refused(refusal)) => (refusal.declaration.to_string(), refusal.reason),
            other => panic!("expected a refusal of {document}, got {other:?}"),
        }
    }

    /// The one declaration the attribute `name` of `document` holds.
    fn declaration(document: &str, name: &str) -> AttributeDeclaration<Written> {
        let document = loaded(document).unwrap();
        document.entities()[0].attributes()[name].first().clone()
    }

    #[test]
    fn a_minimal_document_loads() {
        let document = loaded(r#"{ version: "v5", entities: { s: { id: "urn:ngsi-ld:T:1", type: "T" } } }"#).unwrap();

        assert_eq!(document.entities().len(), 1);
        assert_eq!(document.entities()[0].entity_type().to_string(), "T");
    }

    #[test]
    fn another_version_none_and_no_entity_template_are_refused() {
        for document in [r#"{ version: "v6", entities: {} }"#, "{ entities: {} }"] {
            assert!(matches!(loaded(document), Err(MappingError::UnsupportedVersion { .. })), "{document}");
        }
        let (path, reason) = refusal(r#"{ version: "v5", entities: {} }"#);
        assert_eq!(path, "`entities`");
        assert!(matches!(reason, RefusalReason::NoEntityTemplate));
    }

    #[test]
    fn a_label_or_an_attribute_declared_twice_is_refused_rather_than_read_once() {
        for document in [
            r#"{ version: "v5", entities: { s: { id: "urn:ngsi-ld:T:1", type: "T" }, s: { id: "urn:ngsi-ld:T:2", type: "T" } } }"#,
            r#"{ version: "v5", entities: { s: { id: "urn:ngsi-ld:T:1", type: "T", p: { value: 1 }, p: { value: 2 } } } }"#,
        ] {
            let error = loaded(document).unwrap_err();
            assert!(matches!(error, MappingError::Parse { .. }), "{error:?}");
        }
    }

    #[test]
    fn a_top_level_key_other_than_version_and_entities_is_refused() {
        let (path, reason) =
            refusal(r#"{ version: "v5", dataModel: "dataModel.Weather/WeatherObserved", entities: { s: { id: "urn:ngsi-ld:T:1", type: "T" } } }"#);

        assert_eq!(path, "`dataModel`");
        assert!(matches!(reason, RefusalReason::TopLevelKey));
    }

    #[test]
    fn a_label_is_an_ascii_letter_followed_by_letters_digits_and_underscores() {
        for label in ["aircraft-models", "9models"] {
            let (path, reason) = refusal(&format!(
                r#"{{ version: "v5", entities: {{ "{label}": {{ id: "urn:ngsi-ld:T:1", type: "T" }} }} }}"#
            ));
            assert_eq!(path, format!("`entities.{label}`"));
            assert!(matches!(reason, RefusalReason::Label(_)), "{label}");
        }
        let document = loaded(r#"{ version: "v5", entities: { s: { id: "urn:ngsi-ld:T:1", type: "T" }, S: { id: "urn:ngsi-ld:T:2", type: "T" } } }"#).unwrap();
        assert_eq!(document.entities().keys().map(ToString::to_string).collect::<Vec<_>>(), ["s", "S"]);
    }

    #[test]
    fn an_attribute_named_after_an_entity_member_or_a_non_reified_property_is_refused_naming_clause_4_5_1() {
        for name in ["observedAt", "datasetId", "createdAt", "unitCode", "instanceId"] {
            let (path, reason) = refusal(&entity(&format!(r"{name}: {{ value: 1 }}")));
            assert_eq!(path, format!("`s.{name}`"));
            assert!(
                matches!(
                    reason,
                    RefusalReason::ReservedName {
                        reason: ReservedName::NonReifiedProperty(_)
                    }
                ),
                "{name}: {reason:?}"
            );
            assert!(reason.to_string().contains("clause 4.5.1"), "{name}: {reason}");
        }
    }

    #[test]
    fn an_entity_member_holding_an_attribute_declaration_is_refused() {
        for (document, member) in [(r#"scope: { value: "x" }"#, "scope"), (r#"expiresAt: { value: "{{ t }}" }"#, "expiresAt")] {
            let (path, reason) = refusal(&entity(document));
            assert_eq!(path, format!("`s.{member}`"));
            assert!(matches!(reason, RefusalReason::EntityMemberShape), "{member}: {reason:?}");
        }
    }

    #[test]
    fn a_location_is_a_geo_property_and_as_and_geometry_name_attributes_of_an_entity() {
        let (path, reason) = refusal(&entity(r#"location: { value: "{{ g }}" }"#));
        assert_eq!(path, "`s.location`");
        assert!(matches!(reason, RefusalReason::GeoPropertyOnly));

        assert_eq!(
            declaration(&entity(r#"location: { type: "GeoProperty", value: "{{ g }}" }"#), "location").kind(),
            NgsiLdAttributeKind::GeoProperty
        );
        let document = loaded(&entity(
            r#"as: { value: "{{ arsenic }}" }, geometry: { type: "GeoProperty", value: "{{ g }}" }"#,
        ))
        .unwrap();
        assert_eq!(document.entities()[0].attributes().len(), 2);
    }

    #[test]
    fn a_directive_of_the_entity_template_names_no_attribute() {
        for name in ["each", "dataModel"] {
            let (path, reason) = refusal(&entity(&format!(r"{name}: {{ value: 1 }}")));
            assert_eq!(path, format!("`s.{name}`"));
            assert!(matches!(reason, RefusalReason::EntityDirectiveName), "{name}");
        }
    }

    #[test]
    fn a_template_declaring_neither_a_type_nor_a_data_model_is_refused_for_its_missing_type() {
        let (path, reason) = refusal(&modelled(""));

        assert_eq!(path, "`s`");
        assert!(matches!(reason, RefusalReason::MissingEntityMember { member: "type" }), "{reason:?}");
    }

    #[test]
    fn a_data_model_without_a_type_gives_the_entity_the_type_of_the_model() {
        assert_eq!(
            types_and_models(&modelled(r#"dataModel: "dataModel.UrbanMobility/GtfsStop""#)),
            (json!("GtfsStop"), vec!["dataModel.UrbanMobility/GtfsStop".to_owned()])
        );
    }

    #[test]
    fn several_data_models_without_a_type_give_the_entity_the_types_of_the_models_in_order() {
        assert_eq!(
            types_and_models(&modelled(
                r#"dataModel: ["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"]"#
            )),
            (
                json!(["Building", "PointOfInterest"]),
                vec!["dataModel.Building/Building".to_owned(), "dataModel.PointOfInterest/PointOfInterest".to_owned()]
            )
        );
    }

    #[test]
    fn a_declared_type_naming_the_model_by_its_name_or_its_iri_is_kept_as_declared() {
        for (declared, written) in [
            (r#""WeatherObserved""#, json!("WeatherObserved")),
            (
                r#""https://smartdatamodels.org/dataModel.Weather/WeatherObserved""#,
                json!("https://smartdatamodels.org/dataModel.Weather/WeatherObserved"),
            ),
            (r#"["Station", "WeatherObserved"]"#, json!(["Station", "WeatherObserved"])),
        ] {
            let document = loaded(&modelled(&format!(r#"type: {declared}, dataModel: "dataModel.Weather/WeatherObserved""#))).unwrap();
            let template = &document.entities()[0];

            assert_eq!(serde_json::to_value(template.entity_type()).unwrap(), written, "{declared}");
            assert_eq!(template.data_models().iter().count(), 1, "{declared}");
        }
        let iri = loaded(&modelled(
            r#"type: "https://smartdatamodels.org/dataModel.Weather/WeatherObserved", dataModel: "dataModel.Weather/WeatherObserved""#,
        ))
        .unwrap();
        assert!(matches!(iri.entities()[0].entity_type().first(), TypeName::Iri(_)));
    }

    #[test]
    fn a_declared_type_naming_no_type_of_a_data_model_is_refused_naming_the_types_that_would() {
        let (path, reason) = refusal(&modelled(r#"type: "Station", dataModel: "dataModel.Weather/WeatherObserved""#));

        assert_eq!(path, "`s.type`");
        assert!(matches!(reason, RefusalReason::TypeOmitsDataModel { .. }), "{reason:?}");
        let message = reason.to_string();
        assert!(message.contains("`WeatherObserved`"), "{message}");
        assert!(message.contains("`https://smartdatamodels.org/dataModel.Weather/WeatherObserved`"), "{message}");
    }

    #[test]
    fn a_data_model_without_a_repository_is_refused_naming_the_qualified_form() {
        let (path, reason) = refusal(&modelled(r#"dataModel: "WeatherObserved""#));

        assert_eq!(path, "`s.dataModel`");
        assert!(matches!(reason, RefusalReason::UnqualifiedDataModel), "{reason:?}");
        assert!(reason.to_string().contains("`dataModel.<Repository>/<Type>`"), "{reason}");
    }

    #[test]
    fn a_data_model_no_downloaded_catalog_publishes_loads() {
        assert_eq!(
            types_and_models(&modelled(r#"dataModel: "dataModel.Nope/Gauge""#)),
            (json!("Gauge"), vec!["dataModel.Nope/Gauge".to_owned()])
        );
    }

    #[test]
    fn an_empty_a_repeated_a_non_text_and_a_malformed_data_model_are_refused() {
        let (path, reason) = refusal(&modelled("dataModel: []"));
        assert_eq!(path, "`s.dataModel`");
        assert!(matches!(reason, RefusalReason::EmptyDataModels), "{reason:?}");

        let (path, reason) = refusal(&modelled(r#"dataModel: ["dataModel.Building/Building", "dataModel.Building/Building"]"#));
        assert_eq!(path, "`s.dataModel[2]`");
        assert!(
            matches!(&reason, RefusalReason::RepeatedDataModel { model } if model.to_string() == "dataModel.Building/Building"),
            "{reason:?}"
        );

        let (path, reason) = refusal(&modelled("dataModel: 7"));
        assert_eq!(path, "`s.dataModel`");
        assert!(matches!(reason, RefusalReason::NotText { found: JsonShape::Number }), "{reason:?}");

        let (path, reason) = refusal(&modelled(r#"dataModel: "dataModel.9x/Y""#));
        assert_eq!(path, "`s.dataModel`");
        assert!(matches!(reason, RefusalReason::InvalidDataModel(_)), "{reason:?}");
    }

    #[test]
    fn a_data_model_from_a_repository_not_named_as_smart_data_models_names_one_is_refused() {
        for written in ["datamodel.Weather/WeatherObserved", "Weather/WeatherObserved", "dataModel/WeatherObserved"] {
            let (path, reason) = refusal(&modelled(&format!(r#"dataModel: "{written}""#)));

            assert_eq!(path, "`s.dataModel`", "{written}");
            assert!(matches!(&reason, RefusalReason::UnpublishedRepository { .. }), "{written}: {reason:?}");
            assert!(reason.to_string().contains("`dataModel.<Repository>/<Type>`"), "{reason}");
        }
    }

    #[test]
    fn a_literal_empty_object_or_array_where_a_value_is_read_is_refused_and_a_json_payload_keeps_one() {
        for (attributes, refused) in [
            (r"t: { value: {} }", "`s.t.value`"),
            (r"t: { value: [] }", "`s.t.value`"),
            (r"t: { value: { a: 1, b: { c: [] } } }", "`s.t.value.b.c`"),
            (r#"t: { type: "ListProperty", valueList: [] }"#, "`s.t.valueList`"),
            (r#"t: { type: "GeoProperty", value: {} }"#, "`s.t.value`"),
            (r#"t: { type: "LanguageProperty", languageMap: {} }"#, "`s.t.languageMap`"),
            (r#"t: { type: "LanguageProperty", languageMap: { en: [] } }"#, "`s.t.languageMap.en`"),
        ] {
            let (path, reason) = refusal(&entity(attributes));

            assert_eq!(path, refused, "{attributes}");
            assert!(matches!(reason, RefusalReason::EmptyLiteral), "{attributes}: {reason:?}");
        }
        for attributes in [
            r#"t: { type: "JsonProperty", json: {} }"#,
            r#"t: { type: "JsonProperty", json: [] }"#,
            r#"t: { type: "JsonProperty", json: { a: {} } }"#,
        ] {
            assert!(loaded(&entity(attributes)).is_ok(), "{attributes}");
        }
    }

    #[test]
    fn a_type_an_array_names_twice_is_refused_as_a_data_model_named_twice_is() {
        for (members, repeated) in [
            (r#"type: ["T", "T"]"#, "`s.type[2]`"),
            (
                r#"type: ["T", "U"], owner: { type: "Relationship", object: "urn:ngsi-ld:O:1", objectType: ["O", "P", "O"] }"#,
                "`s.owner.objectType[3]`",
            ),
        ] {
            let (path, reason) = refusal(&modelled(members));

            assert_eq!(path, repeated);
            assert!(matches!(&reason, RefusalReason::RepeatedType { .. }), "{reason:?}");
        }
        assert_eq!(
            refusal(&modelled(r#"type: ["T", "T"]"#)).1.to_string(),
            "names `T` again, which the array already names"
        );
    }

    #[test]
    fn a_misspelled_member_is_a_sub_attribute_that_is_no_declaration() {
        for (attributes, key) in [
            (r#"t: { value: "{{ t }}", obsevedAt: "{{ time }}" }"#, "obsevedAt"),
            (r#"t: { value: "{{ t }}", ass: "number" }"#, "ass"),
        ] {
            let (path, reason) = refusal(&entity(attributes));
            assert_eq!(path, format!("`s.t.{key}`"));
            assert!(
                matches!(reason, RefusalReason::SubAttributeShape { found: JsonShape::String }),
                "{key}: {reason:?}"
            );
        }
        let (path, reason) = refusal(&entity(r#"g: { type: "GeoProperty", value: "{{ g }}", geomtry: { convert: "largest" } }"#));
        assert_eq!(path, "`s.g.geomtry`");
        assert!(matches!(
            reason,
            RefusalReason::MissingValueMember {
                kind: NgsiLdAttributeKind::Property,
                member: "value",
                ..
            }
        ));
    }

    #[test]
    fn a_member_of_another_type_is_refused_naming_the_table_of_the_type() {
        for (attributes, key, kind, table) in [
            (
                r#"g: { type: "GeoProperty", value: "{{ g }}", unitCode: "MTR" }"#,
                "g.unitCode",
                NgsiLdAttributeKind::GeoProperty,
                SpecificationTable::GeoProperty,
            ),
            (
                r#"r: { type: "Relationship", object: "urn:ngsi-ld:T:1", valueType: "x" }"#,
                "r.valueType",
                NgsiLdAttributeKind::Relationship,
                SpecificationTable::Relationship,
            ),
            (
                r#"p: { value: 1, objectType: "T" }"#,
                "p.objectType",
                NgsiLdAttributeKind::Property,
                SpecificationTable::Property,
            ),
            (
                r#"l: { type: "LanguageProperty", value: "{{ x }}" }"#,
                "l.value",
                NgsiLdAttributeKind::LanguageProperty,
                SpecificationTable::LanguageProperty,
            ),
        ] {
            let (path, reason) = refusal(&entity(attributes));
            assert_eq!(path, format!("`s.{key}`"));
            assert!(
                matches!(&reason, RefusalReason::NotAMember { kind: refused, table: named, .. } if *refused == kind && *named == table),
                "{key}: {reason:?}"
            );
        }
        assert_eq!(
            refusal(&entity(r#"g: { type: "GeoProperty", value: "{{ g }}", unitCode: "MTR" }"#))
                .1
                .to_string(),
            "is a `GeoProperty`, which has no `unitCode` (ETSI GS CIM 009 v1.9.1 Table 5.2.7-1)"
        );
    }

    #[test]
    fn a_system_generated_an_output_only_and_a_prohibited_member_are_refused() {
        let (path, reason) = refusal(&entity(r#"p: { value: 1, createdAt: "{{ c }}" }"#));
        assert_eq!(path, "`s.p.createdAt`");
        assert!(matches!(reason, RefusalReason::SystemGenerated));
        for member in ["previousValue", "entity"] {
            let (path, reason) = refusal(&entity(&format!(r"p: {{ value: 1, {member}: 0 }}")));
            assert_eq!(path, format!("`s.p.{member}`"));
            assert!(matches!(reason, RefusalReason::OutputOnly), "{member}");
        }
        assert!(matches!(refusal(&entity(r"p: { value: 1, ngsildproof: {} }")).1, RefusalReason::Proof));
    }

    #[test]
    fn an_unknown_type_a_missing_value_and_a_wrong_value_member_are_refused() {
        assert!(matches!(
            refusal(&entity(r#"p: { type: "Propety", value: 1 }"#)).1,
            RefusalReason::UnknownAttributeType { written } if written.as_ref() == "Propety"
        ));
        assert!(matches!(
            refusal(&entity(r#"p: { as: "number" }"#)).1,
            RefusalReason::MissingValueMember {
                kind: NgsiLdAttributeKind::Property,
                ..
            }
        ));
    }

    #[test]
    fn a_geometry_without_the_geometry_reading_and_a_reading_that_is_no_name_are_refused() {
        let (path, reason) = refusal(&entity(r#"p: { value: 1, geometry: { type: "Point" } }"#));
        assert_eq!(path, "`s.p.geometry`");
        assert!(matches!(reason, RefusalReason::GeometryWithoutGeometryReading));
        let (path, reason) = refusal(&entity(r"p: { value: 1, as: { value: 2 } }"));
        assert_eq!(path, "`s.p.as`");
        assert!(matches!(reason, RefusalReason::ReadingNotNamed));
    }

    #[test]
    fn sub_attributes_load_at_any_depth_and_beneath_a_relationship() {
        let accuracy = declaration(&entity(r#"t: { value: "{{ t }}", accuracy: { value: 0.5 } }"#), "t");
        assert_eq!(accuracy.sub_attributes().keys().map(ToString::to_string).collect::<Vec<_>>(), ["accuracy"]);

        let owner = declaration(
            &entity(r#"r: { type: "Relationship", object: "urn:ngsi-ld:T:1", since: { value: "{{ since }}" } }"#),
            "r",
        );
        assert_eq!(owner.sub_attributes()["since"].first().kind(), NgsiLdAttributeKind::Property);

        let deep = declaration(&entity(r"t: { value: 1, a: { value: 2, b: { value: 3, c: { value: 4 } } } }"), "t");
        let a = deep.sub_attributes()["a"].first();
        let b = a.sub_attributes()["b"].first();
        assert!(b.sub_attributes().contains_key("c"));
    }

    #[test]
    fn a_null_literal_is_refused() {
        let (path, reason) = refusal(&entity("p: { value: null }"));
        assert_eq!(path, "`s.p.value`");
        assert!(matches!(reason, RefusalReason::NullLiteral));
        let (path, reason) = refusal(&entity(r#"j: { type: "JsonProperty", json: { a: "{{ x }}", b: null } }"#));
        assert_eq!(path, "`s.j.json.b`");
        assert!(matches!(reason, RefusalReason::NullLiteral));
    }

    #[test]
    fn a_reading_a_type_does_not_admit_is_refused_naming_the_readings_it_admits() {
        for (attributes, reading, kind) in [
            (
                r#"l: { type: "ListProperty", valueList: "{{ l }}", as: "array" }"#,
                ReadingName::Array,
                NgsiLdAttributeKind::ListProperty,
            ),
            (
                r#"j: { type: "JsonProperty", json: "{{ j }}", as: "integer" }"#,
                ReadingName::Integer,
                NgsiLdAttributeKind::JsonProperty,
            ),
            (
                r#"r: { type: "Relationship", object: "urn:ngsi-ld:T:1", as: "string" }"#,
                ReadingName::String,
                NgsiLdAttributeKind::Relationship,
            ),
        ] {
            let reason = refusal(&entity(attributes)).1;
            assert!(
                matches!(&reason, RefusalReason::ReadingNotAdmitted { reading: refused, kind: of, .. } if *refused == reading && *of == kind),
                "{attributes}: {reason:?}"
            );
        }
        assert_eq!(
            refusal(&entity(r#"j: { type: "JsonProperty", json: "{{ j }}", as: "integer" }"#)).1.to_string(),
            "is `integer`, which a `JsonProperty` does not read; it reads `json`, `object` and `array`"
        );
        assert_eq!(
            refusal(&entity(r#"r: { type: "Relationship", object: "urn:ngsi-ld:T:1", as: "string" }"#))
                .1
                .to_string(),
            "is `string`, which a `Relationship` does not read; it reads no reading, so it takes no `as`"
        );
    }

    #[test]
    fn a_reading_beside_a_time_value_type_is_refused() {
        let (path, reason) = refusal(&entity(r#"p: { value: "{{ s }}", valueType: "DateTime", as: "string" }"#));
        assert_eq!(path, "`s.p.as`");
        assert!(matches!(reason, RefusalReason::ReadingWithTimeValueType));
    }

    #[test]
    fn a_time_value_type_on_a_type_holding_no_time_is_refused() {
        for (attributes, kind) in [
            (
                r#"g: { type: "GeoProperty", value: "{{ g }}", valueType: "DateTime" }"#,
                NgsiLdAttributeKind::GeoProperty,
            ),
            (
                r#"g: { type: "JsonProperty", json: "{{ g }}", valueType: "ngsi-ld:Date" }"#,
                NgsiLdAttributeKind::JsonProperty,
            ),
        ] {
            let (path, reason) = refusal(&entity(attributes));
            assert_eq!(path, "`s.g.valueType`");
            assert!(
                matches!(reason, RefusalReason::TimeValueTypeNotHeld { kind: refused, .. } if refused == kind),
                "{reason:?}"
            );
        }
    }

    #[test]
    fn a_time_value_type_reads_the_value_with_its_reader() {
        for (value_type, temporal) in [
            ("DateTime", TemporalValueType::DateTime),
            ("ngsi-ld:Date", TemporalValueType::Date),
            ("https://uri.etsi.org/ngsi-ld/Time", TemporalValueType::Time),
        ] {
            let AttributeDeclaration::Property(property) = declaration(&entity(&format!(r#"p: {{ value: "{{{{ s }}}}", valueType: "{value_type}" }}"#)), "p")
            else {
                panic!("a Property");
            };
            assert_eq!(
                property.value().reading(),
                PropertyConversion::One(ValueReading::Temporal(temporal)),
                "{value_type}"
            );
        }
    }

    #[test]
    fn a_value_keeps_its_type_unless_a_reading_is_declared() {
        let AttributeDeclaration::Property(kept) = declaration(&entity(r#"p: { value: "{{ t }}" }"#), "p") else {
            panic!("a Property");
        };
        assert_eq!(kept.value().reading(), PropertyConversion::One(ValueReading::AsRead));
        let AttributeDeclaration::Property(number) = declaration(&entity(r#"p: { value: "{{ t }}", as: "number" }"#), "p") else {
            panic!("a Property");
        };
        assert_eq!(number.value().reading(), PropertyConversion::One(ValueReading::Float));
    }

    #[test]
    fn a_geometry_directive_whose_conversion_cannot_run_or_whose_type_is_misspelled_is_refused() {
        let (path, reason) = refusal(&entity(
            r#"g: { type: "GeoProperty", value: "{{ g }}", geometry: { type: "Point", convert: "largest" } }"#,
        ));
        assert_eq!(path, "`s.g.geometry`");
        assert!(matches!(reason, RefusalReason::Geometry(_)));
        let (path, reason) = refusal(&entity(r#"g: { type: "GeoProperty", value: "{{ g }}", geometry: { type: "point" } }"#));
        assert_eq!(path, "`s.g.geometry.type`");
        assert!(matches!(reason, RefusalReason::GeometryType { written } if written.as_ref() == "point"));
    }

    #[test]
    fn a_language_map_key_that_is_no_language_tag_is_refused() {
        let (path, reason) = refusal(&entity(r#"l: { type: "LanguageProperty", languageMap: { "12": "{{ a }}" } }"#));
        assert_eq!(path, "`s.l.languageMap.12`");
        assert!(matches!(reason, RefusalReason::LanguageKey(_)));
    }

    #[test]
    fn instances_are_of_one_type_with_at_most_one_default_instance() {
        let loaded = declaration(
            &entity(r#"p: [{ value: 1, datasetId: "urn:ngsi-ld:D:a" }, { value: 2, datasetId: "urn:ngsi-ld:D:b" }]"#),
            "p",
        );
        assert_eq!(loaded.kind(), NgsiLdAttributeKind::Property);
        for attributes in [r"p: [{ value: 1 }, { value: 2 }]", r#"p: [{ value: 1 }, { value: 2, datasetId: "@none" }]"#] {
            let (path, reason) = refusal(&entity(attributes));
            assert_eq!(path, "`s.p`");
            assert!(matches!(reason, RefusalReason::SeveralDefaultInstances), "{attributes}");
        }
        assert!(matches!(
            refusal(&entity(
                r#"p: [{ value: 1, datasetId: "urn:ngsi-ld:D:a" }, { value: 2, datasetId: "urn:ngsi-ld:D:a" }]"#
            ))
            .1,
            RefusalReason::RepeatedDatasetId { .. }
        ));
        assert!(matches!(
            refusal(&entity(
                r#"p: [{ value: 1 }, { type: "Relationship", object: "urn:ngsi-ld:T:1", datasetId: "urn:ngsi-ld:D:a" }]"#
            ))
            .1,
            RefusalReason::MixedInstanceTypes { .. }
        ));
    }

    #[test]
    fn a_sub_attribute_declares_instances_too() {
        let reading = declaration(
            &entity(r#"t: { value: 1, accuracy: [{ value: 0.5, datasetId: "urn:ngsi-ld:D:a" }, { value: 0.7, datasetId: "urn:ngsi-ld:D:b" }] }"#),
            "t",
        );
        assert_eq!(reading.sub_attributes()["accuracy"].declarations().len(), 2);
    }

    #[test]
    fn a_template_reading_a_reserved_name_or_an_item_outside_an_element_is_refused() {
        for name in ["let", "request"] {
            let (path, reason) = refusal(&entity(&format!(r#"p: {{ value: "{{{{ {name}.x }}}}" }}"#)));
            assert_eq!(path, "`s.p.value`");
            assert!(
                matches!(reason, RefusalReason::ReservedTemplateName { name: reserved } if reserved == name),
                "{name}"
            );
        }
        let (path, reason) = refusal(&entity(r#"p: { value: "{{ item }}" }"#));
        assert_eq!(path, "`s.p.value`");
        assert!(matches!(reason, RefusalReason::ItemOutsideEach));
        assert!(loaded(&entity(r#"p: { value: "{{ this['ids'] }}" }"#)).is_ok());
        assert!(
            loaded(&entity(
                r#"l: { type: "ListRelationship", objectList: { each: "{{ c | tokens }}", object: "urn:ngsi-ld:L:{{ item }}" } }"#
            ))
            .is_ok()
        );
    }

    #[test]
    fn a_name_a_list_comprehension_or_a_loop_binds_is_the_template_s_own_and_reads_no_namespace() {
        for template in [
            "{{ [ h.x for h in rows ] }}",
            "{{ [ item.x for item in rows ] }}",
            "{% for item in this.rows %}{{ item.x }}{% endfor %}",
        ] {
            assert!(loaded(&entity(&format!(r#"p: {{ value: "{template}" }}"#))).is_ok(), "{template}");
        }
        assert!(loaded(&linked(r#"each: "{{ [ ids.x for ids in rows ] }}", id: "urn:ngsi-ld:A:{{ item }}""#)).is_ok());
    }

    #[test]
    fn item_read_outside_each_is_refused_beside_a_template_that_binds_item_in_a_list_comprehension() {
        let (path, reason) = refusal(&entity(r#"q: { value: "{{ [ item.x for item in rows ] }}" }, p: { value: "{{ item.x }}" }"#));

        assert_eq!(path, "`s.p.value`");
        assert_eq!(
            reason.to_string(),
            "reads `item`, which only the templates of an entity template with `each`, the templates of an attribute declaration with `each` but the `each` itself, and the `object` of an `objectList` element with `each` read; read a field of that name as `this['item']`"
        );
    }

    /// A document of two entity templates, `a` declaring `a_members` beside its `id` and `type`,
    /// and `b`, the one `a` may link to.
    fn linked(a_members: &str) -> String {
        format!(r#"{{ version: "v5", entities: {{ a: {{ type: "A", {a_members} }}, b: {{ id: "urn:ngsi-ld:B:{{{{ b }}}}", type: "B" }} }} }}"#)
    }

    #[test]
    fn every_template_but_an_id_and_an_each_reads_the_identifiers_of_any_label_its_own_included() {
        let document = loaded(&linked(
            r#"id: "urn:ngsi-ld:A:{{ a }}", scope: "/{{ ids.b | length }}", toB: { type: "Relationship", object: "{{ ids.b }}" }, self: { value: "{{ ids['a'] }}" }, all: { value: "{{ ids }}" }"#,
        ))
        .unwrap();

        assert_eq!(document.entities().len(), 2);
    }

    #[test]
    fn an_id_or_an_each_reading_ids_is_refused_naming_the_label() {
        let (path, reason) = refusal(&linked(r#"id: "urn:ngsi-ld:T:{{ ids.b }}""#));
        assert_eq!(path, "`a.id`");
        assert_eq!(
            reason.to_string(),
            "reads `ids.b`, but the identifiers `ids` holds are known only once every `each` and `id` is resolved, so neither reads them; read a field of that name as `this['ids']`"
        );

        let (path, reason) = refusal(&linked(r#"each: "{{ ids }}", id: "urn:ngsi-ld:A:{{ item }}""#));
        assert_eq!(path, "`a.each`");
        assert!(matches!(reason, RefusalReason::IdsBeforeIdentifiers { label: None }), "{reason:?}");
    }

    #[test]
    fn a_label_no_entity_template_is_declared_under_is_refused() {
        let (path, reason) = refusal(&linked(
            r#"id: "urn:ngsi-ld:A:{{ a }}", toB: { type: "Relationship", object: "{{ ids.nope }}" }"#,
        ));

        assert_eq!(path, "`a.toB.object`");
        assert!(
            matches!(&reason, RefusalReason::UnknownLabel { label } if label.as_ref() == "nope"),
            "{reason:?}"
        );
        assert_eq!(
            reason.to_string(),
            "reads `ids.nope`, but no entity template of the document is labelled `nope`"
        );
    }

    #[test]
    fn an_entity_template_with_each_reads_its_items_as_item_in_every_template_but_its_each() {
        let document = loaded(
            r#"{ version: "v5", entities: { m: {
                each: "{{ equipment | tokens }}",
                id: "urn:ngsi-ld:M:{{ item }}",
                type: "M",
                scope: "/{{ item }}",
                code: { value: "{{ item }}", observedAt: "{{ item }}" },
            } } }"#,
        )
        .unwrap();
        let template = &document.entities()[0];

        let each = template.each().as_ref().unwrap();
        assert_eq!(each.binding(), ItemBinding::Namespace);
        assert_eq!(each.items(), &ItemSource::Template(TemplateSource::new("{{ equipment | tokens }}")));

        let (path, reason) = refusal(r#"{ version: "v5", entities: { m: { each: "{{ item }}", id: "urn:ngsi-ld:M:1", type: "M" } } }"#);
        assert_eq!(path, "`m.each`");
        assert!(matches!(reason, RefusalReason::ItemInEach), "{reason:?}");
    }

    #[test]
    fn an_attribute_named_each_is_refused_as_a_directive_of_the_entity_template() {
        let (path, reason) = refusal(&entity(r#"each: { type: "Property", value: 1 }"#));

        assert_eq!(path, "`s.each`");
        assert!(matches!(reason, RefusalReason::EntityDirectiveName), "{reason:?}");
        assert!(matches!(refusal(&entity("each: 7")).1, RefusalReason::NotText { .. }));
    }

    #[test]
    fn a_literal_vocab_value_under_a_reading_is_held_in_its_normal_form_or_refused() {
        let AttributeDeclaration::VocabProperty(declared) =
            declaration(&entity(r#"v: { type: "VocabProperty", vocab: "HTTP://Example.org:80", as: "iri" }"#), "v")
        else {
            panic!("expected a VocabProperty");
        };
        let VocabPropertyValue::Terms { terms, .. } = declared.value() else {
            panic!("expected vocab terms");
        };
        assert!(matches!(terms.first(), VocabTemplate::Literal(term) if term.to_string() == "http://example.org/"));

        let (path, reason) = refusal(&entity(r#"v: { type: "VocabProperty", vocab: ["urn:ex:a", "scheduled"], as: "urn" }"#));
        assert_eq!(path, "`s.v.vocab[2]`");
        assert!(
            matches!(reason, RefusalReason::VocabLiteralUnread { required: RequiredValue::Urn }),
            "{reason:?}"
        );
    }

    #[test]
    fn the_date_filter_and_the_before_and_after_tests_compile_with_their_arguments() {
        let document = entity(
            r#"
            stamp: { value: "{{ t | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='Europe/Ljubljana') }}" },
            early: { value: "{{ a is before(other=b, inclusive=true) }}" },
            late: { value: "{% if a is after(other=b) %}late{% endif %}" },
            "#,
        );

        assert!(compile(&document, Path::new("m.json5"), &mut TemplateRunner::new()).is_ok());
    }

    /// The compile error of the document of one `Property` `p` whose value is `template`.
    fn compile_refusal(template: &str) -> TemplateCompileError {
        let document = entity(&format!(r#"p: {{ value: "{template}" }}"#));
        let Err(MappingError::UncompilableTemplate { source, .. }) = compile(&document, Path::new("m.json5"), &mut TemplateRunner::new()) else {
            panic!("expected `{template}` to be refused when the templates compile");
        };
        *source
    }

    #[test]
    fn a_date_shift_with_neither_shift_both_or_a_literal_no_record_can_shift_by_is_refused_at_load() {
        for (template, reason) in [
            ("{{ t | date_shift() }}", "gives neither `by` nor `seconds`"),
            ("{{ t | date_shift(by='PT1H', seconds=5) }}", "gives both `by` and `seconds`"),
            ("{{ t | date_shift(by='1h') }}", "gives `by` as `1h`, which is no ISO 8601 duration"),
            ("{{ t | date_shift(seconds=1.5) }}", "gives `seconds` as `1.5`, which is no whole number"),
        ] {
            let refusal = compile_refusal(template);
            assert!(matches!(refusal, TemplateCompileError::DateShiftArguments { .. }), "{template}: {refusal:?}");
            assert!(refusal.to_string().contains(reason), "{refusal}");
        }
        assert!(
            compile(
                &entity(r#"p: { value: "{{ t | date_shift(by=d) }}" }, q: { value: "{{ now() | date_shift(by='PT1H') }}" }"#),
                Path::new("m.json5"),
                &mut TemplateRunner::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn date_subtract_seconds_is_refused_as_a_v4_filter_naming_date_shift() {
        let refusal = compile_refusal("{{ t | date_subtract_seconds(seconds=20) }}");

        assert!(
            matches!(
                refusal,
                TemplateCompileError::V4OnlyFilter {
                    filter: V4Filter::DateSubtractSeconds,
                    ..
                }
            ),
            "{refusal:?}"
        );
        assert!(
            refusal
                .to_string()
                .contains("shift a time with `date_shift` instead, writing `seconds=N` as `seconds=-N`"),
            "{refusal}"
        );
    }

    #[test]
    fn a_time_filter_naming_an_unknown_zone_or_an_unparsable_format_is_refused_at_load_naming_the_template() {
        for (template, reason) in [
            (
                "{{ t | as_datetime(timezone='Europe/Wien') }}",
                "`as_datetime` in `{{ t | as_datetime(timezone='Europe/Wien') }}` gives `timezone` as `Europe/Wien`, which is no time zone of the IANA Time Zone Database",
            ),
            (
                "{{ t | as_time(format='%H:%K') }}",
                "`as_time` in `{{ t | as_time(format='%H:%K') }}` gives `format` as `%H:%K`, which the strftime syntax does not parse",
            ),
            (
                "{{ t | as_date(timezone='UTC') }}",
                "`as_date` in `{{ t | as_date(timezone='UTC') }}` takes no argument `timezone`",
            ),
        ] {
            let refusal = compile_refusal(template);
            assert!(matches!(refusal, TemplateCompileError::TimeFilterArguments { .. }), "{template}: {refusal:?}");
            assert_eq!(refusal.to_string(), reason);
        }
    }

    #[test]
    fn a_time_filter_with_valid_literals_or_arguments_read_from_the_record_loads() {
        let document = entity(
            r#"
            measured: { value: "{{ t | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}" },
            zoned: { value: "{{ t | as_datetime(timezone=zone, format=f) }}" },
            day: { value: "{{ d | as_date(format='%d.%m.%Y') }}" },
            clock: { value: "{{ c | as_time }}" },
            "#,
        );

        assert!(compile(&document, Path::new("m.json5"), &mut TemplateRunner::new()).is_ok());
    }

    #[test]
    fn a_json_decode_filter_is_refused_when_the_templates_compile_naming_as_json() {
        let document = entity(r#"p: { value: "{{ raw | json_decode }}" }"#);
        let Err(MappingError::UncompilableTemplate { source, .. }) = compile(&document, Path::new("m.json5"), &mut TemplateRunner::new()) else {
            panic!("expected `json_decode` to be refused");
        };
        assert!(matches!(
            *source,
            TemplateCompileError::V4OnlyFilter {
                filter: V4Filter::JsonDecode,
                ..
            }
        ));
        assert!(source.to_string().contains("`as_json`"), "{source}");
        assert!(
            compile(
                &entity(r#"p: { value: "{{ raw | as_json }}" }"#),
                Path::new("m.json5"),
                &mut TemplateRunner::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn a_literal_uri_that_is_no_uri_and_composite_literal_text_that_is_no_uri_text_are_refused() {
        let (path, reason) = refusal(r#"{ version: "v5", entities: { s: { id: "not a uri", type: "T" } } }"#);
        assert_eq!(path, "`s.id`");
        assert!(matches!(reason, RefusalReason::Uri(_)));
        let (path, reason) = refusal(r#"{ version: "v5", entities: { s: { id: "urn:ngsi-ld:T:a b{{ x }}", type: "T" } } }"#);
        assert_eq!(path, "`s.id`");
        assert!(matches!(reason, RefusalReason::Uri(_)));
    }

    #[test]
    fn a_refusal_names_the_document_the_declaration_and_the_reason() {
        let error = loaded(&entity(r#"g: { type: "GeoProperty", value: "{{ g }}", unitCode: "MTR" }"#)).unwrap_err();

        assert_eq!(
            error.to_string(),
            "The mapping document at 'm.json5' cannot load: `s.g.unitCode` is a `GeoProperty`, which has no `unitCode` (ETSI GS CIM 009 v1.9.1 Table 5.2.7-1)"
        );
    }

    /// The count of a station: its total, and one instance per vehicle type, each with its kind.
    const COUNT: &str = r#"count: [
        { value: "{{ total }}" },
        {
            each: "{{ types }}",
            value: "{{ item.n }}",
            datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}",
            kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:{{ item.t }}" },
        },
    ]"#;

    #[test]
    fn a_declaration_with_each_loads_as_one_instance_per_item_told_apart_by_the_dataset_id_it_renders() {
        let document = loaded(&entity(COUNT)).unwrap();
        let declarations = document.entities()[0].attributes()["count"].declarations();

        assert_eq!(declarations[0].each(), None);
        assert_eq!(declarations[1].each(), Some(&ItemSource::Template(TemplateSource::new("{{ types }}"))));
        let Some(DatasetIdDeclaration::Each { dataset_id, .. }) = declarations[1].qualifiers().dataset_id() else {
            panic!("expected the datasetId of an each, got {:?}", declarations[1].qualifiers().dataset_id());
        };
        assert_eq!(
            dataset_id,
            &UriTemplate::classify(&TemplateSource::new("urn:ngsi-ld:Dataset:{{ item.t }}"), TemplateNamespaces::Entities).unwrap()
        );
    }

    #[test]
    fn an_each_without_a_dataset_id_template_reading_item_is_refused_naming_the_declaration() {
        for dataset_id in [
            "",
            r#"datasetId: "urn:ngsi-ld:Dataset:bike","#,
            r#"datasetId: "@none","#,
            r#"datasetId: "urn:ngsi-ld:Dataset:{{ total }}","#,
        ] {
            let declaration = format!(r#"count: [{{ value: "{{{{ total }}}}" }}, {{ each: "{{{{ types }}}}", value: "{{{{ item.n }}}}", {dataset_id} }}]"#);
            let error = loaded(&entity(&declaration)).unwrap_err();
            let MappingError::Refused(refusal) = &error else {
                panic!("expected a refusal, got {error:?}");
            };

            assert_eq!(refusal.declaration.to_string(), "`s.count[2]`", "{dataset_id}");
            assert!(matches!(refusal.reason, RefusalReason::EachWithoutItemDatasetId), "{dataset_id}");
            assert!(
                error.to_string().contains("an `each` needs a `datasetId` template that reads `item`"),
                "{error}"
            );
        }
    }

    #[test]
    fn an_each_holding_anything_but_a_template_is_refused_naming_the_declaration() {
        for (each, found) in [
            ("{ value: 1 }", JsonShape::Object),
            ("7", JsonShape::Number),
            (r#"["{{ a }}"]"#, JsonShape::Array),
        ] {
            let (path, reason) = refusal(&entity(&format!(r#"count: {{ value: "{{{{ total }}}}", each: {each} }}"#)));

            assert_eq!(path, "`s.count`", "{each}");
            assert!(
                matches!(reason, RefusalReason::EachShape { found: refused } if refused == found),
                "{each}: {reason:?}"
            );
        }
    }

    #[test]
    fn every_attribute_type_takes_each_as_an_element_of_instances_or_its_whole_declaration_at_any_depth() {
        let item = r#"each: "{{ items }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.d }}""#;
        for declaration in [
            format!(r#"a: {{ {item}, value: "{{{{ item.v }}}}" }}"#),
            format!(r#"a: {{ {item}, type: "GeoProperty", value: "{{{{ item.g }}}}" }}"#),
            format!(r#"a: {{ {item}, type: "LanguageProperty", languageMap: {{ en: "{{{{ item.v }}}}" }} }}"#),
            format!(r#"a: {{ {item}, type: "VocabProperty", vocab: "{{{{ item.v }}}}" }}"#),
            format!(r#"a: {{ {item}, type: "ListProperty", valueList: "{{{{ item.v }}}}" }}"#),
            format!(r#"a: {{ {item}, type: "JsonProperty", json: "{{{{ item.v }}}}" }}"#),
            format!(r#"a: {{ {item}, type: "Relationship", object: "urn:ngsi-ld:T:{{{{ item.v }}}}" }}"#),
            format!(r#"a: {{ {item}, type: "ListRelationship", objectList: ["urn:ngsi-ld:T:{{{{ item.v }}}}"] }}"#),
            format!(r#"a: [{{ value: 1 }}, {{ {item}, value: "{{{{ item.v }}}}" }}]"#),
            format!(r#"a: {{ value: 1, b: {{ {item}, value: "{{{{ item.v }}}}" }} }}"#),
            format!(r#"a: {{ value: 1, b: [{{ value: 2 }}, {{ {item}, value: "{{{{ item.v }}}}" }}] }}"#),
        ] {
            assert!(loaded(&entity(&declaration)).is_ok(), "{declaration}");
        }
    }

    #[test]
    fn the_each_of_a_declaration_reads_the_item_of_its_entity_or_of_the_declaration_holding_it_and_no_other() {
        let (path, reason) = refusal(&entity(
            r#"c: { each: "{{ item.types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" }"#,
        ));
        assert_eq!(path, "`s.c.each`");
        assert!(matches!(reason, RefusalReason::ItemInEach), "{reason:?}");

        let per_station = r#"{ version: "v5", entities: { s: {
            each: "{{ stations }}",
            id: "urn:ngsi-ld:S:{{ item.id }}",
            type: "S",
            count: { each: "{{ item.counts }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" },
        } } }"#;
        assert!(loaded(per_station).is_ok());
        let parts = r#"count: {
            each: "{{ types }}",
            value: "{{ item.n }}",
            datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}",
            parts: { each: "{{ item.parts }}", value: "{{ item.k }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.p }}" },
        }"#;
        assert!(loaded(&entity(parts)).is_ok());
        let (path, reason) = refusal(&entity(r#"count: { value: "{{ total }}", note: { value: "{{ item.n }}" } }"#));
        assert_eq!(path, "`s.count.note.value`");
        assert!(matches!(reason, RefusalReason::ItemOutsideEach), "{reason:?}");
    }
}
