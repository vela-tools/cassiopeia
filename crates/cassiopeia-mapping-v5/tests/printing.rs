//! How a mapping document is printed as mapping format v5 text: the layout, every member of every
//! attribute type, and every value of the model reading v5 text never gives, which is refused naming
//! its declaration.

#[cfg(test)]
mod print_round_trip;

#[cfg(test)]
mod tests {
    use crate::print_round_trip::assert_prints_back;
    use cassiopeia_geometry::{policy::GeometryPolicy, target::GeometryTarget};
    use cassiopeia_mapping::{
        conversion::{
            list_conversion::ListConversion,
            property_conversion::PropertyConversion,
            value_reading::{IdentifierReading, ValueReading},
        },
        document::{
            attribute_declaration::{AttributeDeclaration, SubAttributes},
            attribute_instances::AttributeInstances,
            coordinate_reading::CoordinateReading,
            dataset_id_declaration::DatasetIdDeclaration,
            each_declaration::EachDeclaration,
            entity_label::EntityLabel,
            entity_template::EntityTemplate,
            geo_property_declaration::{GeoPropertyDeclaration, GeoPropertyValue},
            item_binding::ItemBinding,
            item_source::ItemSource,
            language_map_reading::LanguageMapReading,
            language_property_declaration::{LanguagePropertyDeclaration, LanguageValue},
            list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
            list_relationship_declaration::ListRelationshipDeclaration,
            mapping_document::MappingDocument,
            object_list_declaration::ObjectListDeclaration,
            property_declaration::{PropertyDeclaration, PropertyValue},
            qualifiers::{QualifierDeclaration, Qualifiers},
            structured_value::StructuredValue,
            template_form::Written,
            v4_declarer::V4Declarer,
            value_declaration::ValueDeclaration,
            vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
        },
        template::{
            TemplateSource,
            template_namespaces::TemplateNamespaces,
            uri::uri_template::{UriForm, UriTemplate},
        },
    };
    use cassiopeia_mapping_v5::{
        print::print,
        print_error::{PrintError, UnprintableConstruct},
        read::read,
    };
    use cassiopeia_ngsi_ld::{
        entity::{entity_types::EntityTypes, name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        value::types::TemporalValueType,
    };
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::path::Path;
    use vec1::vec1;

    /// The issue's example of a v4 mapping migrated to v5.
    const MIGRATED: &str = r#"{
    version: "v5",
    entities: {
        weatherObserved: {
            id: "urn:ngsi-ld:WeatherObserved:{{ station_id | ascii_id }}",
            type: "WeatherObserved",
            name: { value: "{{ name }}", as: "string" },
            temperature: { value: "{{ t }}", as: "number", observedAt: "{{ time }}", unitCode: "CEL" },
            refDevice: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device_id | ascii_id }}", objectType: "Device" },
            forecast: [
                { value: "{{ ecmwf }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:ecmwf" },
                { value: "{{ gfs }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:gfs" },
            ],
        },
    },
}
"#;

    /// The issue's example migrated with every idiomatic alternative applied.
    const IDIOMATIC: &str = r#"{
    version: "v5",
    entities: {
        weatherObserved: {
            id: "urn:ngsi-ld:WeatherObserved:{{ station_id }}",
            type: "WeatherObserved",
            name: { value: "{{ name }}" },
            temperature: { value: "{{ t }}", as: "number", observedAt: "{{ time }}", unitCode: "CEL" },
            refDevice: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device_id }}", objectType: "Device" },
            forecast: [
                { value: "{{ ecmwf }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:ecmwf" },
                { value: "{{ gfs }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:gfs" },
            ],
        },
    },
}
"#;

    /// `text` read as `m.json5`.
    fn loaded(text: &str) -> MappingDocument {
        read(text, Path::new("m.json5")).unwrap_or_else(|error| panic!("{error}"))
    }

    /// Asserts that `text`, read and printed, is `text` byte for byte, and prints back as itself.
    fn assert_reprinted(text: &str) {
        let document = loaded(text);

        assert_eq!(print(&document).unwrap(), text);
        assert_prints_back(&document);
    }

    /// A document of one entity template `s` holding `members`, written one to a line.
    fn entity(members: &[&str]) -> String {
        let lines = members.iter().flat_map(|member| ["            ", member, ",\n"]).collect::<String>();
        format!(
            "{{\n    version: \"v5\",\n    entities: {{\n        s: {{\n            id: \"urn:ngsi-ld:T:1\",\n            type: \"T\",\n{lines}        }},\n    }},\n}}\n"
        )
    }

    #[test]
    fn the_migrated_example_and_its_idiomatic_form_are_printed_byte_for_byte() {
        assert_reprinted(MIGRATED);
        assert_reprinted(IDIOMATIC);
    }

    #[test]
    fn a_key_that_is_no_identifier_is_quoted_and_an_identifier_is_not() {
        assert_reprinted(&entity(&[
            r#"temperature: { value: "{{ t }}" }"#,
            r#"name: {
                type: "LanguageProperty",
                languageMap: { "pt-BR": "{{ pt }}", en: "{{ en }}" },
            }"#,
        ]));
    }

    #[test]
    fn a_string_holding_a_quote_and_a_newline_is_escaped() {
        assert_reprinted(&entity(&[r#"note: { value: "say \"hi\"\nnow" }"#]));
    }

    #[test]
    fn numbers_keep_their_text() {
        assert_reprinted(&entity(&["ratio: { value: 1.5 }", "offset: { value: -3 }", "count: { value: 12345678901234 }"]));
    }

    #[test]
    fn an_empty_object_and_an_empty_array_of_a_json_payload_are_printed_as_written() {
        assert_reprinted(&entity(&[
            r#"empty: { type: "JsonProperty", json: {} }"#,
            r#"none: { type: "JsonProperty", json: [] }"#,
        ]));
    }

    #[test]
    fn the_type_of_the_one_data_model_followed_is_left_out() {
        assert_reprinted(
            r#"{
    version: "v5",
    entities: {
        w: { id: "urn:ngsi-ld:WeatherObserved:1", dataModel: "dataModel.Weather/WeatherObserved" },
    },
}
"#,
        );
    }

    #[test]
    fn a_type_beside_the_one_of_a_data_model_is_printed() {
        assert_reprinted(
            r#"{
    version: "v5",
    entities: {
        w: {
            id: "urn:ngsi-ld:WeatherObserved:1",
            type: ["Station", "WeatherObserved"],
            dataModel: "dataModel.Weather/WeatherObserved",
        },
    },
}
"#,
        );
    }

    #[test]
    fn every_member_of_a_property_is_printed_in_order() {
        assert_reprinted(&entity(&[r#"temperature: {
                value: "{{ t }}",
                as: "number",
                valueType: "xsd:double",
                datasetId: "urn:ngsi-ld:Dataset:a",
                observedAt: "{{ time }}",
                expiresAt: "{{ until }}",
                unitCode: "CEL",
                accuracy: {
                    value: 0.5,
                    method: { value: "{{ method }}" },
                },
            }"#]));
    }

    #[test]
    fn a_property_reading_a_time_writes_its_value_type_and_no_reading() {
        assert_reprinted(&entity(&[r#"due: { value: "{{ due }}", valueType: "DateTime" }"#]));
    }

    #[test]
    fn every_member_of_a_geo_property_is_printed() {
        assert_reprinted(&entity(&[r#"location: {
                type: "GeoProperty",
                value: "{{ area }}",
                geometry: { type: "Polygon", convert: "largest", winding: "keep", altitude: "drop" },
            }"#]));
    }

    #[test]
    fn a_language_property_is_printed_as_a_map_or_one_template() {
        assert_reprinted(&entity(&[
            r#"name: {
                type: "LanguageProperty",
                languageMap: {
                    "@none": "{{ name }}",
                    en: ["{{ a }}", "{{ b }}"],
                },
            }"#,
            r#"label: { type: "LanguageProperty", languageMap: "{{ labels }}" }"#,
        ]));
    }

    #[test]
    fn a_vocab_property_is_printed_as_a_literal_a_template_or_an_array() {
        assert_reprinted(&entity(&[
            r#"category: { type: "VocabProperty", vocab: "Station" }"#,
            r#"kind: { type: "VocabProperty", vocab: "{{ kind }}", as: "iri" }"#,
            r#"tags: {
                type: "VocabProperty",
                vocab: ["Station", "{{ tag }}"],
            }"#,
        ]));
    }

    #[test]
    fn a_list_property_and_a_json_property_are_printed_with_their_readings() {
        assert_reprinted(&entity(&[
            r#"readings: {
                type: "ListProperty",
                valueList: ["{{ a }}", "{{ b }}"],
                as: "number",
            }"#,
            r#"payload: { type: "JsonProperty", json: "{{ raw }}", as: "array" }"#,
        ]));
    }

    #[test]
    fn a_relationship_is_printed_with_one_object_a_list_or_an_object_type_array() {
        assert_reprinted(&entity(&[
            r#"owner: { type: "Relationship", object: "urn:ngsi-ld:Owner:{{ o | ascii_id }}" }"#,
            r#"parts: {
                type: "Relationship",
                object: ["urn:ngsi-ld:Part:1", "urn:ngsi-ld:Part:2"],
            }"#,
            r#"site: {
                type: "Relationship",
                object: "{{ ids.s }}",
                objectType: ["Site", "Place"],
            }"#,
        ]));
    }

    #[test]
    fn a_list_relationship_is_printed_as_a_template_elements_or_each() {
        assert_reprinted(&entity(&[
            r#"lines: { type: "ListRelationship", objectList: "{{ line_ids }}" }"#,
            r#"stops: {
                type: "ListRelationship",
                objectList: ["urn:ngsi-ld:Stop:1", "urn:ngsi-ld:Stop:2"],
            }"#,
            r#"codes: {
                type: "ListRelationship",
                objectList: { each: "{{ codes | tokens }}", object: "urn:ngsi-ld:Code:{{ item | ascii_id }}" },
            }"#,
        ]));
    }

    #[test]
    fn an_entity_template_is_printed_with_each_a_scope_list_an_expiry_and_its_data_models() {
        assert_reprinted(
            r#"{
    version: "v5",
    entities: {
        reading: {
            each: "{{ readings }}",
            id: "urn:ngsi-ld:WeatherObserved:{{ item.id | ascii_id }}",
            dataModel: ["dataModel.Weather/WeatherObserved", "dataModel.Environment/AirQualityObserved"],
            scope: ["/a", "/{{ b }}"],
            expiresAt: "{{ until }}",
            temperature: { value: "{{ item.t }}", as: "number" },
        },
    },
}
"#,
        );
    }

    fn name(text: &str) -> NameBuf {
        NameBuf::new(text).unwrap()
    }

    fn template(text: &str) -> TemplateSource {
        TemplateSource::new(text)
    }

    fn literal_uri(text: &str) -> UriTemplate {
        UriTemplate::new(UriForm::Literal(text.parse::<NgsiLdUri>().unwrap()), TemplateNamespaces::Entities)
    }

    /// A `Property` reading `value` as `reading`.
    fn property(value: ValueDeclaration<Written>, reading: PropertyConversion) -> AttributeDeclaration<Written> {
        AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(value, reading, GeometryPolicy::default()))
                .build(),
        )
    }

    /// A `Property` reading `{{ v }}` as text, carrying `qualifiers` and `sub_attributes`.
    fn qualified(qualifiers: Qualifiers<Written>, sub_attributes: SubAttributes<Written>) -> AttributeDeclaration<Written> {
        AttributeDeclaration::Property(
            PropertyDeclaration::builder()
                .value(PropertyValue::new(
                    ValueDeclaration::Structured(StructuredValue::Template(template("{{ v }}"))),
                    PropertyConversion::One(ValueReading::Text),
                    GeometryPolicy::default(),
                ))
                .qualifiers(qualifiers)
                .sub_attributes(sub_attributes)
                .build(),
        )
    }

    /// The entity template `s` of type `T` identified by `id` and holding `attribute` as `a`.
    fn entity_template(id: UriTemplate, attribute: AttributeDeclaration<Written>) -> EntityTemplate {
        EntityTemplate::builder()
            .id(id)
            .entity_type(EntityTypes::from(name("T")))
            .attributes(IndexMap::from([(name("a"), AttributeInstances::Single(Box::new(attribute)))]))
            .build()
    }

    /// The document of `template` labelled `s`, read under `namespaces`.
    fn document_of(namespaces: TemplateNamespaces, template: EntityTemplate) -> MappingDocument {
        MappingDocument::new(namespaces, IndexMap::from([(EntityLabel::new("s").unwrap(), template)]))
    }

    /// The document of one entity template `s` holding `attribute` as `a`.
    fn holding(attribute: AttributeDeclaration<Written>) -> MappingDocument {
        document_of(TemplateNamespaces::Entities, entity_template(literal_uri("urn:ngsi-ld:T:1"), attribute))
    }

    /// Where `document` is refused, and what for.
    fn refused(document: &MappingDocument) -> (String, UnprintableConstruct) {
        let PrintError { path, construct } = print(document).unwrap_err();
        (path.to_string(), construct)
    }

    fn at(path: &str, construct: UnprintableConstruct) -> (String, UnprintableConstruct) {
        (format!("`{path}`"), construct)
    }

    fn text_property() -> AttributeDeclaration<Written> {
        property(
            ValueDeclaration::Structured(StructuredValue::Template(template("{{ v }}"))),
            PropertyConversion::One(ValueReading::Text),
        )
    }

    #[test]
    fn the_parts_of_a_list_and_members_built_one_by_one_are_refused() {
        assert_eq!(
            refused(&holding(property(
                ValueDeclaration::Parts(Vec::new()),
                PropertyConversion::One(ValueReading::Text)
            ))),
            at("s.a.value", UnprintableConstruct::Parts)
        );
        assert_eq!(
            refused(&holding(property(
                ValueDeclaration::Members(IndexMap::new()),
                PropertyConversion::One(ValueReading::Object)
            ))),
            at("s.a.value", UnprintableConstruct::Members)
        );
    }

    #[test]
    fn items_of_tokens_and_items_read_as_positional_records_are_refused() {
        let tokens = AttributeDeclaration::ListRelationship(
            ListRelationshipDeclaration::builder()
                .object_list(ObjectListDeclaration::Each {
                    items: ItemSource::V4Tokens(vec1![template("{{ codes }}")]),
                    object: literal_uri("urn:ngsi-ld:T:1"),
                })
                .build(),
        );
        assert_eq!(refused(&holding(tokens)), at("s.a.objectList.each", UnprintableConstruct::V4Tokens));

        let positional = EntityTemplate::builder()
            .id(literal_uri("urn:ngsi-ld:T:1"))
            .entity_type(EntityTypes::from(name("T")))
            .each(Some(EachDeclaration::new(
                ItemSource::Template(template("{{ codes }}")),
                ItemBinding::PositionalRecord,
            )))
            .build();
        assert_eq!(
            refused(&document_of(TemplateNamespaces::Entities, positional)),
            at("s.each", UnprintableConstruct::PositionalRecord)
        );
    }

    #[test]
    fn a_synthetic_entity_a_v4_document_and_a_v4_uri_template_are_refused() {
        let declared = EntityTemplate::builder()
            .id(literal_uri("urn:ngsi-ld:T:1"))
            .entity_type(EntityTypes::from(name("T")))
            .declarer(Some(V4Declarer::new(EntityLabel::new("main").unwrap(), name("owner"), None)))
            .build();
        assert_eq!(
            refused(&document_of(TemplateNamespaces::Entities, declared)),
            at("s", UnprintableConstruct::V4Declarer)
        );

        assert_eq!(
            refused(&document_of(
                TemplateNamespaces::V4,
                entity_template(literal_uri("urn:ngsi-ld:T:1"), text_property())
            )),
            ("the document".to_owned(), UnprintableConstruct::V4Namespaces)
        );

        let v4_id = UriTemplate::new(UriForm::Whole(template("{{ id }}")), TemplateNamespaces::V4);
        assert_eq!(
            refused(&document_of(TemplateNamespaces::Entities, entity_template(v4_id, text_property()))),
            at("s.id", UnprintableConstruct::V4Namespaces)
        );
    }

    #[test]
    fn a_v4_dataset_id_vocab_language_map_and_coordinate_reading_are_refused() {
        let dataset_id = Qualifiers::new(
            Some(DatasetIdDeclaration::V4(QualifierDeclaration::new(
                ValueDeclaration::Structured(StructuredValue::Template(template("urn:ngsi-ld:Dataset:a"))),
                PropertyConversion::One(ValueReading::Text),
            ))),
            None,
            None,
        );
        assert_eq!(
            refused(&holding(qualified(dataset_id, SubAttributes::default()))),
            at("s.a.datasetId", UnprintableConstruct::V4DatasetId)
        );

        let vocab = AttributeDeclaration::VocabProperty(
            VocabPropertyDeclaration::builder()
                .value(VocabPropertyValue::V4 {
                    value: ValueDeclaration::Structured(StructuredValue::Template(template("{{ v }}"))),
                    reading: IdentifierReading::Iri,
                })
                .build(),
        );
        assert_eq!(refused(&holding(vocab)), at("s.a.vocab", UnprintableConstruct::V4Vocab));

        let language = AttributeDeclaration::LanguageProperty(
            LanguagePropertyDeclaration::builder()
                .value(LanguageValue::Whole(ValueDeclaration::Structured(StructuredValue::Template(template(
                    "{{ l }}",
                )))))
                .reading(LanguageMapReading::V4)
                .build(),
        );
        assert_eq!(refused(&holding(language)), at("s.a.languageMap", UnprintableConstruct::V4LanguageMap));

        let geo = AttributeDeclaration::GeoProperty(
            GeoPropertyDeclaration::builder()
                .value(GeoPropertyValue::new(
                    ValueDeclaration::Structured(StructuredValue::Template(template("{{ g }}"))),
                    GeometryTarget::Preserve,
                    GeometryPolicy::default(),
                    CoordinateReading::V4,
                ))
                .build(),
        );
        assert_eq!(refused(&holding(geo)), at("s.a", UnprintableConstruct::V4Coordinates));
    }

    #[test]
    fn a_qualifier_read_as_a_time_and_a_time_read_without_its_value_type_are_refused() {
        let observed_at = Qualifiers::new(
            None,
            Some(QualifierDeclaration::new(
                ValueDeclaration::Structured(StructuredValue::Template(template("{{ time }}"))),
                PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime)),
            )),
            None,
        );
        assert_eq!(
            refused(&holding(qualified(observed_at, SubAttributes::default()))),
            at("s.a.observedAt", UnprintableConstruct::QualifierReading)
        );

        assert_eq!(
            refused(&holding(property(
                ValueDeclaration::Structured(StructuredValue::Template(template("{{ due }}"))),
                PropertyConversion::One(ValueReading::Temporal(TemporalValueType::DateTime)),
            ))),
            at("s.a.valueType", UnprintableConstruct::TemporalWithoutValueType)
        );
    }

    #[test]
    fn a_text_literal_is_refused() {
        assert_eq!(
            refused(&holding(property(
                ValueDeclaration::Structured(StructuredValue::Literal(json!("x"))),
                PropertyConversion::One(ValueReading::Text)
            ))),
            at("s.a.value", UnprintableConstruct::Literal)
        );
    }

    #[test]
    fn a_sub_attribute_named_as_a_directive_and_an_attribute_named_as_a_member_of_the_entity_are_refused() {
        let sub_attributes = SubAttributes::from_iter([(name("as"), AttributeInstances::Single(Box::new(text_property())))]);
        assert_eq!(
            refused(&holding(qualified(Qualifiers::default(), sub_attributes))),
            at("s.a.as", UnprintableConstruct::SubAttributeName)
        );

        let each = EntityTemplate::builder()
            .id(literal_uri("urn:ngsi-ld:T:1"))
            .entity_type(EntityTypes::from(name("T")))
            .attributes(IndexMap::from([(name("each"), AttributeInstances::Single(Box::new(text_property())))]))
            .build();
        assert_eq!(
            refused(&document_of(TemplateNamespaces::Entities, each)),
            at("s.each", UnprintableConstruct::AttributeName)
        );
    }

    #[test]
    fn a_list_reading_each_item_as_it_is_is_refused() {
        let list = AttributeDeclaration::ListProperty(
            ListPropertyDeclaration::builder()
                .value(ListPropertyValue::new(
                    ValueDeclaration::Structured(StructuredValue::Template(template("{{ l }}"))),
                    ListConversion::Each(ValueReading::AsRead),
                    GeometryPolicy::default(),
                ))
                .build(),
        );
        assert_eq!(refused(&holding(list)), at("s.a.as", UnprintableConstruct::ItemReadAsIs));
    }
}
