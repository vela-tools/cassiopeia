//! What a v4 mapping migrates to in mapping format v5, and what the migration lists about it.

#[cfg(test)]
mod tests {
    use cassiopeia_mapping::error::MappingError;
    use cassiopeia_mapping_v4::migration::{
        migrate::migrate,
        migrated_mapping::{MigratedMapping, Migration},
        migration_error::MigrationError,
        migration_finding::FindingKind,
        migration_style::MigrationStyle,
    };
    use cassiopeia_mapping_v5::read::read;
    use pretty_assertions::assert_eq;
    use std::path::Path;

    /// The issue's example of a v4 mapping.
    const EXAMPLE: &str = r#"{
        version: "v4",
        dataModel: "WeatherObserved",
        identity: { entityName: "{{ station_id }}" },
        attributes: {
            name: { source: "{{ name }}" },
            temperature: {
                source: "{{ t }}",
                transformation: "float",
                properties: {
                    observedAt: { source: "{{ time }}", transformation: "datetime" },
                    unitCode: { source: "CEL" },
                },
            },
            refDevice: { type: "Relationship", source: "{{ device_id }}", target: { entity: "Device" } },
            forecast: {
                transformation: "float",
                instances: [
                    { source: "{{ ecmwf }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:ecmwf" } } },
                    { source: "{{ gfs }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:gfs" } } },
                ],
            },
        },
    }"#;

    /// The issue's example migrated.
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

    /// `document` migrated as `style` says.
    fn migrated_as(document: &str, style: MigrationStyle) -> MigratedMapping {
        match migrate(document, Path::new("m.json5"), style).unwrap_or_else(|error| panic!("{error}")) {
            Migration::Migrated(migrated) => migrated,
            Migration::AlreadyV5 => panic!("{document} is v4"),
        }
    }

    /// `document` migrated exactly.
    fn migrated(document: &str) -> MigratedMapping {
        migrated_as(document, MigrationStyle::Exact)
    }

    /// The findings of `migrated`, each as its kind and its path.
    fn findings(migrated: &MigratedMapping) -> Vec<(&'static str, String)> {
        migrated
            .findings()
            .iter()
            .map(|finding| (finding.kind().word(), finding.path().to_string()))
            .collect()
    }

    fn found(kind: &'static str, path: &str) -> (&'static str, String) {
        (kind, path.to_owned())
    }

    /// A document of type `T` whose entity is named by `entity_name`, declaring no attribute.
    fn named(entity_name: &str) -> String {
        format!(r#"{{ version: "v4", dataModel: "T", identity: {{ entityName: "{entity_name}" }}, attributes: {{}} }}"#)
    }

    /// A `Sensor` document declaring `attributes`, its entity named by `{{ id }}`.
    fn sensor(attributes: &str) -> String {
        format!(r#"{{ version: "v4", dataModel: "Sensor", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {attributes} }}"#)
    }

    /// A `dataModel.Weather/WeatherObserved` document whose `refDevice` declares a synthetic entity
    /// of the data model `data_model`.
    fn weather_with_synthetic(data_model: &str) -> String {
        format!(
            r#"{{ version: "v4", dataModel: "dataModel.Weather/WeatherObserved", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {{ refDevice: {{ type: "Relationship", syntheticEntity: {{ dataModel: "{data_model}", identity: {{ entityName: "{{{{ d }}}}" }}, attributes: {{}} }} }} }} }}"#
        )
    }

    /// Asserts that the text of `migrated` holds `expected`.
    fn assert_holds(migrated: &MigratedMapping, expected: &str) {
        assert!(migrated.text().contains(expected), "{expected}\nnot in\n{}", migrated.text());
    }

    #[test]
    fn one_plain_reference_names_the_entity_through_an_ascii_id_filter_with_no_finding() {
        let migrated = migrated(&named("{{ station_id }}"));

        assert_holds(&migrated, r#"id: "urn:ngsi-ld:T:{{ station_id | ascii_id }}""#);
        assert_eq!(findings(&migrated), []);
    }

    #[test]
    fn a_reference_among_literal_text_keeps_the_filter_section_and_suggests_the_plain_template() {
        let migrated = migrated(&named("Station-{{ station_id }}"));

        assert_holds(
            &migrated,
            r#"id: "urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ station_id | safe }}{% endfilter %}""#,
        );
        assert_eq!(findings(&migrated), [found("rewritten", "`t.id`")]);
        let FindingKind::Rewritten { idiomatic: Some(idiomatic) } = migrated.findings()[0].kind() else {
            panic!("a rewritten identifier suggests its plain template");
        };
        assert!(idiomatic.starts_with("`urn:ngsi-ld:T:Station-{{ station_id }}`"), "{idiomatic}");
    }

    #[test]
    fn a_template_the_engine_renders_keeps_the_filter_section_with_every_expression_safe() {
        let migrated = migrated(&named("{% if a %}{{ a }}{% else %}{{ b | lower }}{% endif %}"));

        assert_holds(
            &migrated,
            r#"id: "urn:ngsi-ld:T:{% filter ascii_id %}{% if a %}{{ a | safe }}{% else %}{{ b | lower | safe }}{% endif %}{% endfilter %}""#,
        );
        assert_eq!(findings(&migrated), [found("rewritten", "`t.id`")]);
    }

    #[test]
    fn a_literal_is_cleaned_now_and_one_keeping_no_letter_or_digit_keeps_its_filter_section_with_no_finding() {
        let literal = migrated(&named("Owner 1"));
        assert_holds(&literal, r#"id: "urn:ngsi-ld:T:Owner1""#);
        assert_eq!(findings(&literal), []);

        let placeholder = migrated(&named("--"));
        assert_holds(&placeholder, r#"id: "urn:ngsi-ld:T:{% filter ascii_id %}--{% endfilter %}""#);
        assert_eq!(findings(&placeholder), []);
    }

    #[test]
    fn literal_text_keeping_no_letter_or_digit_is_kept_cleaned_beside_the_filtered_reference() {
        assert_holds(&migrated(&named(".{{ x }}")), r#"id: "urn:ngsi-ld:T:{{ x | ascii_id }}""#);
        assert_holds(&migrated(&named("-{{ x }}")), r#"id: "urn:ngsi-ld:T:-{{ x | ascii_id }}""#);
    }

    #[test]
    fn a_qualified_data_model_is_written_without_a_type_and_an_unqualified_one_as_the_type() {
        let qualified = migrated(r#"{ version: "v4", dataModel: "dataModel.UrbanMobility/GtfsStop", identity: { entityName: "{{ id }}" }, attributes: {} }"#);
        assert_holds(&qualified, r#"dataModel: "dataModel.UrbanMobility/GtfsStop""#);
        assert!(!qualified.text().contains("type:"), "{}", qualified.text());
        assert_eq!(findings(&qualified), []);

        let unqualified = migrated(r#"{ version: "v4", dataModel: "Gauge", identity: { entityName: "{{ id }}" }, attributes: {} }"#);
        assert_holds(&unqualified, r#"type: "Gauge""#);
        assert!(!unqualified.text().contains("dataModel"), "{}", unqualified.text());
        assert_eq!(findings(&unqualified), []);
    }

    #[test]
    fn each_property_reading_is_written_as_its_as_or_its_time_value_type() {
        let migrated = migrated(&sensor(
            r#"{
                name: { source: "{{ n }}" },
                label: { source: "{{ l }}", transformation: "string" },
                f: { source: "{{ f }}", transformation: "float" },
                i: { source: "{{ i }}", transformation: "int" },
                b: { source: "{{ b }}", transformation: "bool" },
                due: { source: "{{ d }}", transformation: "datetime", valueType: "ngsi-ld:DateTime" },
                at: { source: "{{ a }}", transformation: "datetime" },
            }"#,
        ));

        for line in [
            r#"name: { value: "{{ n }}", as: "string" }"#,
            r#"label: { value: "{{ l }}", as: "string" }"#,
            r#"f: { value: "{{ f }}", as: "number" }"#,
            r#"i: { value: "{{ i }}", as: "integer" }"#,
            r#"b: { value: "{{ b }}", as: "boolean" }"#,
            r#"due: { value: "{{ d }}", valueType: "ngsi-ld:DateTime" }"#,
            r#"at: { value: "{{ a }}", valueType: "DateTime" }"#,
        ] {
            assert_holds(&migrated, line);
        }
        assert_eq!(findings(&migrated), [found("rewritten", "`sensor.name`")]);
    }

    #[test]
    fn a_geometry_is_built_from_its_directive_and_coordinates_from_a_bare_array_or_a_point() {
        let polygon = migrated(&sensor(
            r#"{ location: { type: "GeoProperty", source: "{{ g }}", transformation: "polygon", geometry: { convert: "largest" } } }"#,
        ));
        assert_holds(&polygon, r#"geometry: { type: "Polygon", convert: "largest" },"#);
        assert_eq!(findings(&polygon), []);

        let point = migrated(&sensor(r#"{ position: { source: ["{{ lon }}", "{{ lat }}"], transformation: "point" } }"#));
        assert_holds(
            &point,
            "            position: {\n                value: [\"{{ lon }}\", \"{{ lat }}\"],\n                as: \"geometry\",\n                geometry: { type: \"Point\" },\n            },",
        );
        assert_eq!(findings(&point), []);

        let geo_point = migrated(&sensor(
            r#"{ location: { type: "GeoProperty", source: ["{{ lon }}", "{{ lat }}"], transformation: "point" } }"#,
        ));
        assert_holds(
            &geo_point,
            "                value: {\n                    type: \"Point\",\n                    coordinates: [\"{{ lon }}\", \"{{ lat }}\"],\n                },\n                geometry: { type: \"Point\" },",
        );
        assert_eq!(findings(&geo_point), []);
    }

    #[test]
    fn a_vocab_json_and_language_property_without_a_transformation_take_their_default_readings() {
        let migrated = migrated(&sensor(
            r#"{
                category: { type: "VocabProperty", source: "{{ c }}" },
                raw: { type: "JsonProperty", source: "{{ r }}" },
                label: { type: "LanguageProperty", source: "{{ l }}", transformation: "object" },
            }"#,
        ));

        assert_holds(&migrated, r#"category: { type: "VocabProperty", vocab: "{{ c }}", as: "iri" }"#);
        assert_holds(&migrated, r#"raw: { type: "JsonProperty", json: "{{ r }}" }"#);
        assert_holds(&migrated, r#"label: { type: "LanguageProperty", languageMap: "{{ l }}" }"#);
        assert_eq!(findings(&migrated), []);
    }

    #[test]
    fn properties_become_members_and_sub_attributes_and_a_time_qualifier_reads_no_transformation() {
        let migrated = migrated(&sensor(
            r#"{
                t: {
                    source: "{{ t }}",
                    transformation: "float",
                    properties: {
                        observedAt: { source: "{{ time }}", transformation: "datetime" },
                        unitCode: { source: "CEL" },
                        accuracy: { source: "0.5" },
                    },
                },
            }"#,
        ));

        assert_holds(&migrated, r#"observedAt: "{{ time }}","#);
        assert_holds(&migrated, r#"unitCode: "CEL","#);
        assert_holds(&migrated, r#"accuracy: { value: "0.5", as: "string" },"#);
        assert_eq!(findings(&migrated), [found("rewritten", "`sensor.t.accuracy`")]);
    }

    #[test]
    fn nested_mappings_are_a_structured_value_each_member_read_by_its_filter() {
        let exact = migrated(&sensor(
            r#"{ obj: { transformation: "object", mappings: { a: { source: "{{ x }}", transformation: "integer" } } } }"#,
        ));
        assert_holds(
            &exact,
            "                value: { a: \"{{ x | as_integer }}\" },\n                as: \"object\",",
        );
        assert_eq!(findings(&exact), []);

        let listed = migrated(&sensor(
            r#"{ obj: { transformation: "object", mappings: { b: { type: "ListProperty", source: "{{ y }}" } } } }"#,
        ));
        assert_holds(&listed, r#"value: { b: "{{ y }}" },"#);
        assert_eq!(findings(&listed), [found("changed", "`sensor.obj.value.b`")]);
    }

    #[test]
    fn a_member_read_as_a_time_is_read_by_the_time_filter_of_its_reading() {
        let timed = migrated(&sensor(
            r#"{
                obj: {
                    transformation: "object",
                    mappings: {
                        at: { source: "{{ a }}", transformation: "datetime" },
                        day: { source: "{{ d }}", transformation: "date" },
                        clock: { source: "{{ c | trim }}", transformation: "time" },
                        stamp: { source: "at {{ a }}", transformation: "datetime" },
                    },
                },
            }"#,
        ));

        assert_holds(&timed, r#"at: "{{ a | as_datetime }}""#);
        assert_holds(&timed, r#"day: "{{ d | as_date }}""#);
        assert_holds(&timed, r#"clock: "{{ c | trim | as_time }}""#);
        assert_holds(&timed, r#"stamp: "at {{ a }}""#);
        assert_eq!(findings(&timed), [found("changed", "`sensor.obj.value.stamp`")]);
    }

    #[test]
    fn instances_copy_the_shared_keys_and_an_instance_s_own_entries_win() {
        let migrated = migrated(&sensor(
            r#"{
                forecast: {
                    transformation: "float",
                    properties: { unitCode: { source: "CEL" }, observedAt: { source: "{{ tc }}" } },
                    instances: [
                        { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:a" }, observedAt: { source: "{{ ta }}" } } },
                        { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:b" } } },
                    ],
                },
            }"#,
        ));

        assert_holds(
            &migrated,
            r#"{ value: "{{ a }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:a", observedAt: "{{ ta }}", unitCode: "CEL" },"#,
        );
        assert_holds(
            &migrated,
            r#"{ value: "{{ b }}", as: "number", datasetId: "urn:ngsi-ld:Dataset:b", observedAt: "{{ tc }}", unitCode: "CEL" },"#,
        );
        assert_eq!(findings(&migrated), []);
    }

    #[test]
    fn each_further_default_instance_and_repeated_dataset_id_is_listed_at_its_own_instance() {
        let migrated = migrated(&sensor(
            r#"{
                forecast: {
                    transformation: "float",
                    instances: [
                        { source: "{{ a }}" },
                        { source: "{{ b }}" },
                        { source: "{{ c }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:x" } } },
                        { source: "{{ d }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:x" } } },
                        { source: "{{ e }}" },
                    ],
                },
            }"#,
        ));

        assert_eq!(
            findings(&migrated),
            [
                found("changed", "`sensor.forecast[2]`"),
                found("changed", "`sensor.forecast[4]`"),
                found("changed", "`sensor.forecast[5]`"),
            ]
        );
    }

    #[test]
    fn a_relationship_object_is_the_target_s_identifier_and_a_list_source_is_joined_first() {
        let plain = migrated(&sensor(
            r#"{ owner: { type: "Relationship", source: "{{ b }}", target: { entity: "Building" } } }"#,
        ));
        assert_holds(
            &plain,
            r#"owner: { type: "Relationship", object: "urn:ngsi-ld:Building:{{ b | ascii_id }}", objectType: "Building" }"#,
        );
        assert_eq!(findings(&plain), []);

        let joined = migrated(&sensor(
            r#"{ owner: { type: "Relationship", source: ["B-", "{{ b }}"], target: { entity: "Building" } } }"#,
        ));
        assert_holds(
            &joined,
            r#"object: "urn:ngsi-ld:Building:{% filter ascii_id %}B-{{ b | safe }}{% endfilter %}""#,
        );
        assert_eq!(findings(&joined), [found("rewritten", "`sensor.owner.object`")]);
    }

    #[test]
    fn a_list_relationship_reads_the_tokens_of_one_reference_and_joins_any_other_source() {
        let tokens = migrated(&sensor(
            r#"{ lines: { type: "ListRelationship", source: "{{ codes }}", target: { entity: "Line" } } }"#,
        ));
        assert_holds(
            &tokens,
            r#"objectList: { each: "{{ codes | tokens }}", object: "urn:ngsi-ld:Line:{{ item | ascii_id }}" },"#,
        );
        assert_eq!(findings(&tokens), []);

        let joined = migrated(&sensor(
            r#"{ lines: { type: "ListRelationship", source: ["{{ a }}", "{{ b }}"], target: { entity: "Line" } } }"#,
        ));
        assert_holds(&joined, r#"each: "{{ a }}{{ b }}""#);
        assert_eq!(findings(&joined), [found("changed", "`sensor.lines.objectList.each`")]);
    }

    #[test]
    fn a_synthetic_entity_on_a_relationship_is_a_peer_its_relationship_links_to() {
        let migrated = migrated(&sensor(
            r#"{
                owner: {
                    type: "Relationship",
                    syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ owner_id }}" }, attributes: {} },
                },
            }"#,
        ));

        assert_holds(
            &migrated,
            r#"owner: { id: "urn:ngsi-ld:Organization:{{ owner_id | ascii_id }}", type: "Organization" },"#,
        );
        assert_holds(&migrated, r#"owner: { type: "Relationship", object: "{{ ids.owner }}" },"#);
        assert!(
            migrated.text().find("owner: { id").unwrap() < migrated.text().find("sensor: {").unwrap(),
            "{}",
            migrated.text()
        );
        assert_eq!(findings(&migrated), []);
    }

    #[test]
    fn a_synthetic_entity_on_a_list_relationship_is_a_peer_per_token_reading_it_as_the_item() {
        let migrated = migrated(&sensor(
            r#"{
                lines: {
                    type: "ListRelationship",
                    source: "{{ codes }}",
                    target: { entity: "Line" },
                    syntheticEntity: { dataModel: "Line", identity: { entityName: "{{ this[0] }}" }, attributes: {} },
                },
            }"#,
        ));

        assert_holds(
            &migrated,
            r#"lines: { each: "{{ codes | tokens }}", id: "urn:ngsi-ld:Line:{{ item | ascii_id }}", type: "Line" },"#,
        );
        assert_holds(
            &migrated,
            r#"lines: { type: "ListRelationship", objectList: "{{ ids.lines }}", objectType: "Line" },"#,
        );
        assert_eq!(findings(&migrated), []);
    }

    #[test]
    fn a_gating_source_and_target_fold_into_the_peer_s_id_as_a_guard() {
        let migrated = migrated(&sensor(
            r#"{
                owner: {
                    type: "Relationship",
                    source: "{{ owner_id }}",
                    target: { entity: "Organization" },
                    syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ owner_id }}" }, attributes: {} },
                },
            }"#,
        ));

        assert_holds(&migrated, r#"id: "{% if owner_id is defined"#);
        assert_holds(&migrated, r#"%}urn:ngsi-ld:Organization:{{ ((owner_id)) | ascii_id }}{% endif %}""#);
        assert_eq!(findings(&migrated), [found("rewritten", "`owner.id`")]);
        let cause = migrated.findings()[0].cause();
        assert!(cause.contains("`expander-id-absent` for each record the guard refuses"), "{cause}");
    }

    #[test]
    fn a_gated_peer_s_idiomatic_id_leaves_out_the_guard_and_the_ascii_id_filter_of_its_one_reference() {
        let document = sensor(
            r#"{
                owner: {
                    type: "Relationship",
                    source: "{{ owner_id }}",
                    target: { entity: "Organization" },
                    syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ owner_id }}" }, attributes: {} },
                },
            }"#,
        );

        let exact = migrated(&document);
        let FindingKind::Rewritten { idiomatic: Some(idiomatic) } = exact.findings()[0].kind() else {
            panic!("a gated peer's `id` suggests its idiomatic form");
        };
        assert!(idiomatic.starts_with("`urn:ngsi-ld:Organization:{{ owner_id }}`, where"), "{idiomatic}");
        assert!(
            idiomatic.contains("written for every record") && idiomatic.contains("`ascii_id` drops"),
            "{idiomatic}"
        );

        let applied = migrated_as(&document, MigrationStyle::Idiomatic);
        assert_holds(&applied, r#"owner: { id: "urn:ngsi-ld:Organization:{{ owner_id }}", type: "Organization" },"#);
        assert_eq!(findings(&applied), [found("applied", "`owner.id`"), found("applied", "`sensor.id`")]);
    }

    #[test]
    fn a_synthetic_entity_on_a_property_is_dropped() {
        let migrated = migrated(&sensor(
            r#"{
                temperature: {
                    source: "{{ t }}",
                    transformation: "float",
                    syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ o }}" }, attributes: {} },
                },
            }"#,
        ));

        assert_eq!(findings(&migrated), [found("dropped", "`temperature`")]);
        assert!(!migrated.text().contains("Organization"), "{}", migrated.text());
    }

    #[test]
    fn a_label_taken_by_the_main_entity_is_numbered_for_the_peer_and_a_name_is_spelled_as_a_label() {
        let numbered = migrated(
            r#"{
                version: "v4",
                dataModel: "Owner",
                identity: { entityName: "{{ id }}" },
                attributes: {
                    owner: {
                        type: "Relationship",
                        syntheticEntity: { dataModel: "Person", identity: { entityName: "{{ p }}" }, attributes: {} },
                    },
                },
            }"#,
        );
        assert_holds(&numbered, "        owner_2: {");
        assert_holds(&numbered, "        owner: {");
        assert_holds(&numbered, r#"object: "{{ ids.owner_2 }}""#);

        let spelled = migrated(&sensor(
            r#"{
                "ex:hasOwner": {
                    type: "Relationship",
                    syntheticEntity: { dataModel: "Person", identity: { entityName: "{{ p }}" }, attributes: {} },
                },
            }"#,
        ));
        assert_holds(&spelled, "        ex_hasOwner: {");
        assert_holds(&spelled, r#""ex:hasOwner": { type: "Relationship", object: "{{ ids.ex_hasOwner }}" },"#);
    }

    #[test]
    fn a_list_source_read_as_text_is_joined_by_a_guarded_template() {
        let migrated = migrated(&sensor(r#"{ address: { source: ["{{ street }}", " ", "{{ number }}"] } }"#));

        assert_holds(
            &migrated,
            r#"{% if (street is defined and street is not none and street != \"\") or (number is defined"#,
        );
        assert_eq!(
            findings(&migrated),
            [found("rewritten", "`sensor.address.value`"), found("rewritten", "`sensor.address`")]
        );
    }

    #[test]
    fn template_text_is_written_under_the_namespaces_of_v5() {
        let migrated = migrated(&sensor(
            r#"{
                raw: { type: "JsonProperty", source: "{{ context }}" },
                field: { source: "{{ ids }}", transformation: "string" },
                cast: { type: "JsonProperty", source: "{{ cast | json_decode | length }}" },
            }"#,
        ));

        assert_holds(&migrated, r#"raw: { type: "JsonProperty", json: "{{ this }}" }"#);
        assert_holds(&migrated, r#"field: { value: "{{ this['ids'] }}", as: "string" }"#);
        assert_holds(&migrated, r#"cast: { type: "JsonProperty", json: "{{ cast | as_json | length }}" }"#);
        assert_eq!(findings(&migrated), []);
    }

    #[test]
    fn a_misspelled_key_is_dropped() {
        let migrated = migrated(&sensor(r#"{ temperature: { source: "{{ t }}", transformaton: "float" } }"#));

        assert_eq!(
            findings(&migrated),
            [found("dropped", "`temperature`"), found("rewritten", "`sensor.temperature`")]
        );
    }

    #[test]
    fn an_observed_declaration_s_templated_dataset_id_is_changed_and_distinct_observed_at_templates_are_not() {
        let instance = migrated(&sensor(
            r#"{ forecast: { transformation: "float", instances: [{ source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:{{ model }}" }, observedAt: { source: "{{ t }}" } } }] } }"#,
        ));
        assert_eq!(findings(&instance), [found("changed", "`sensor.forecast`")]);

        let single = migrated(&sensor(
            r#"{ forecast: { source: "{{ a }}", transformation: "float", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:{{ model }}" }, observedAt: { source: "{{ t }}" } } } }"#,
        ));
        assert_eq!(findings(&single), [found("changed", "`sensor.forecast`")]);

        let unobserved = migrated(&sensor(
            r#"{ forecast: { transformation: "float", instances: [{ source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:{{ model }}" } } }] } }"#,
        ));
        assert_eq!(findings(&unobserved), []);

        let observed = migrated(&sensor(
            r#"{
                a: { source: "{{ a }}", transformation: "float", properties: { observedAt: { source: "{{ ta }}" } } },
                b: { source: "{{ b }}", transformation: "float", properties: { observedAt: { source: "{{ tb }}" } } },
            }"#,
        ));
        assert_eq!(findings(&observed), []);
    }

    /// Whether `migrated` lists a declaration whose templated `datasetId` v5 keys its instances by.
    fn lists_a_keyed_dataset_id(migrated: &MigratedMapping) -> bool {
        migrated.findings().iter().any(|finding| {
            finding
                .cause()
                .contains("the `datasetId` is a template and the declaration has an `observedAt` of its own")
        })
    }

    #[test]
    fn an_observed_relationship_s_templated_dataset_id_is_changed_as_a_property_s_is() {
        for (kind, source) in [("Relationship", "{{ b }}"), ("ListRelationship", "{{ codes }}")] {
            let observed = migrated(&sensor(&format!(
                r#"{{ link: {{ type: "{kind}", source: "{source}", target: {{ entity: "Building" }}, properties: {{ datasetId: {{ source: "urn:ngsi-ld:Dataset:{{{{ model }}}}" }}, observedAt: {{ source: "{{{{ t }}}}" }} }} }} }}"#
            )));
            assert!(lists_a_keyed_dataset_id(&observed), "{kind} {:?}", findings(&observed));

            let unobserved = migrated(&sensor(&format!(
                r#"{{ link: {{ type: "{kind}", source: "{source}", target: {{ entity: "Building" }}, properties: {{ datasetId: {{ source: "urn:ngsi-ld:Dataset:{{{{ model }}}}" }} }} }} }}"#
            )));
            assert!(!lists_a_keyed_dataset_id(&unobserved), "{kind} {:?}", findings(&unobserved));

            let literal = migrated(&sensor(&format!(
                r#"{{ link: {{ type: "{kind}", source: "{source}", target: {{ entity: "Building" }}, properties: {{ datasetId: {{ source: "urn:ngsi-ld:Dataset:gfs" }}, observedAt: {{ source: "{{{{ t }}}}" }} }} }} }}"#
            )));
            assert!(!lists_a_keyed_dataset_id(&literal), "{kind} {:?}", findings(&literal));
        }
    }

    #[test]
    fn a_file_with_comments_is_reported_as_losing_them() {
        let migrated = migrated(&format!("// What the mapping shows.\n{}", named("{{ id }}")));

        assert_eq!(findings(&migrated), [found("dropped", "the document")]);
    }

    #[test]
    fn a_date_subtract_seconds_becomes_date_shift_with_seconds_negated_and_its_entity_is_changed() {
        let shifted = migrated(&sensor(
            r#"{
                start: { source: "{{ end | date_subtract_seconds(seconds=900) }}" },
                stamp: { source: "{{ end | date_subtract_seconds }}" },
                back: { source: "{{ end | date_subtract_seconds(seconds=gap) }}" },
            }"#,
        ));

        assert_holds(&shifted, "{{ end | date_shift(seconds=-900) }}");
        assert_holds(&shifted, "{{ end | date_shift(seconds=0) }}");
        assert_holds(&shifted, "{{ end | date_shift(seconds=-(gap)) }}");
        assert!(!shifted.text().contains("date_subtract_seconds"), "{}", shifted.text());
        assert_eq!(
            findings(&shifted),
            [
                found("rewritten", "`sensor.start`"),
                found("rewritten", "`sensor.stamp`"),
                found("rewritten", "`sensor.back`"),
                found("changed", "`sensor`"),
            ]
        );
        assert!(shifted.findings()[3].cause().contains("append a `Z`"), "{}", shifted.findings()[3].cause());
        assert!(read(shifted.text(), Path::new("m.json5")).is_ok());
    }

    #[test]
    fn a_peer_per_token_reading_the_record_or_any_peer_ranking_by_observed_at_is_changed() {
        let reading = migrated(&sensor(
            r#"{
                lines: {
                    type: "ListRelationship",
                    source: "{{ codes }}",
                    target: { entity: "Line" },
                    syntheticEntity: { dataModel: "Line", identity: { entityName: "{{ this[0] }}" }, attributes: { name: { source: "{{ name }}", transformation: "string" } } },
                },
            }"#,
        ));
        assert_eq!(findings(&reading), [found("changed", "`lines`")]);

        let ranked = migrated(&sensor(
            r#"{
                owner: {
                    type: "Relationship",
                    syntheticEntity: {
                        dataModel: "Organization",
                        identity: { entityName: "{{ o }}" },
                        attributes: { t: { source: "{{ t }}", transformation: "float", properties: { observedAt: { source: "{{ time }}" } } } },
                    },
                },
            }"#,
        ));
        assert_eq!(findings(&ranked), [found("changed", "`owner`")]);
    }

    #[test]
    fn a_peer_following_other_data_models_than_the_document_s_own_entity_is_changed_and_one_of_the_same_is_exact() {
        for data_model in ["dataModel.Device/Device", "Device"] {
            let migrated = migrated(&weather_with_synthetic(data_model));
            assert_eq!(findings(&migrated), [found("changed", "`refDevice`")], "{data_model}");
            assert!(migrated.findings()[0].cause().contains("`@context`"), "{}", migrated.findings()[0].cause());
        }

        let same = migrated(&weather_with_synthetic("dataModel.Weather/WeatherObserved"));
        assert_eq!(findings(&same), []);
    }

    #[test]
    fn a_list_property_reading_a_time_gains_its_value_type_and_a_number_read_from_parts_is_changed() {
        let times = migrated(&sensor(
            r#"{ times: { type: "ListProperty", source: "{{ ts }}", transformation: "datetime" } }"#,
        ));
        assert_holds(&times, r#"times: { type: "ListProperty", valueList: "{{ ts }}", valueType: "DateTime" }"#);
        assert_eq!(findings(&times), [found("changed", "`sensor.times`")]);

        let number = migrated(&sensor(r#"{ f: { source: ["{{ a }}", "{{ b }}"], transformation: "float" } }"#));
        assert_eq!(findings(&number), [found("changed", "`sensor.f.value`")]);
    }

    #[test]
    fn a_sub_attribute_v5_reads_as_a_directive_or_a_value_without_a_source_is_left_out() {
        let directive = migrated(&sensor(
            r#"{ t: { source: "{{ t }}", transformation: "float", properties: { as: { source: "x", transformation: "string" } } } }"#,
        ));
        assert_eq!(findings(&directive), [found("changed", "`sensor.t.as`")]);

        let sourceless = migrated(&sensor(r#"{ empty: { transformation: "float" } }"#));
        assert_eq!(findings(&sourceless), [found("dropped", "`sensor.empty.value`")]);
        assert!(!sourceless.text().contains("empty"), "{}", sourceless.text());
    }

    #[test]
    fn an_empty_object_or_array_a_value_literal_holds_or_is_left_with_is_left_out_and_a_payload_keeps_it() {
        let empty = migrated(&sensor(r#"{ emptyObject: { source: {}, transformation: "object" } }"#));
        assert_eq!(findings(&empty), [found("changed", "`sensor.emptyObject.value`")]);
        assert!(!empty.text().contains("emptyObject"), "{}", empty.text());

        let nulls = migrated(&sensor(r#"{ nulls: { source: { a: null }, transformation: "object" } }"#));
        assert_eq!(
            findings(&nulls),
            [found("changed", "`sensor.nulls.value.a`"), found("dropped", "`sensor.nulls.value`")]
        );
        assert!(!nulls.text().contains("nulls"), "{}", nulls.text());

        let nested = migrated(&sensor(r#"{ nested: { source: { a: 1, b: { c: [] } }, transformation: "object" } }"#));
        assert_eq!(
            findings(&nested),
            [found("changed", "`sensor.nested.value.b.c`"), found("dropped", "`sensor.nested.value.b`")]
        );
        assert_holds(&nested, "value: { a: 1 },");

        let payload = migrated(&sensor(r#"{ raw: { type: "JsonProperty", source: {} } }"#));
        assert_holds(&payload, r#"raw: { type: "JsonProperty", json: {} }"#);
        assert_eq!(findings(&payload), []);
    }

    #[test]
    fn nested_mappings_left_with_no_member_are_dropped_whatever_type_holds_them() {
        for (attribute, path) in [
            (
                r#"{ link: { transformation: "object", mappings: { r: { type: "Relationship", source: "{{ r }}", target: { entity: "Device" } } } } }"#,
                "`sensor.link.value`",
            ),
            (
                r#"{ link: { type: "JsonProperty", transformation: "object", mappings: { r: { type: "Relationship", source: "{{ r }}", target: { entity: "Device" } } } } }"#,
                "`sensor.link.json`",
            ),
        ] {
            let migrated = migrated(&sensor(attribute));
            assert_eq!(findings(&migrated).last(), Some(&found("dropped", path)), "{attribute}");
            assert!(!migrated.text().contains("link"), "{}", migrated.text());
        }
    }

    #[test]
    fn a_language_map_whose_every_entry_is_left_out_is_dropped() {
        let migrated = migrated(&sensor(r#"{ label: { type: "LanguageProperty", languageMap: { en: { source: null } } } }"#));

        assert_eq!(
            findings(&migrated),
            [
                found("dropped", "`sensor.label.languageMap.en`"),
                found("dropped", "`sensor.label.languageMap`")
            ]
        );
        assert!(!migrated.text().contains("label"), "{}", migrated.text());
    }

    #[test]
    fn a_data_model_of_a_repository_smart_data_models_does_not_publish_becomes_the_type_alone() {
        let migrated = migrated(r#"{ version: "v4", dataModel: "acme.Sensors/Thing", identity: { entityName: "{{ id }}" }, attributes: {} }"#);

        assert_holds(&migrated, r#"type: "Thing""#);
        assert!(!migrated.text().contains("dataModel"), "{}", migrated.text());
        assert_eq!(findings(&migrated), [found("changed", "`thing.dataModel`")]);
        assert!(
            migrated.findings()[0].cause().contains("`acme.Sensors/Thing`"),
            "{}",
            migrated.findings()[0].cause()
        );
    }

    #[test]
    fn a_relationship_of_a_synthetic_entity_is_dropped() {
        let migrated = migrated(&sensor(
            r#"{
                owner: {
                    type: "Relationship",
                    syntheticEntity: {
                        dataModel: "Organization",
                        identity: { entityName: "{{ o }}" },
                        attributes: { site: { type: "Relationship", source: "{{ s }}", target: { entity: "Site" } } },
                    },
                },
            }"#,
        ));

        assert_eq!(findings(&migrated), [found("dropped", "`owner.site`")]);
    }

    #[test]
    fn the_example_migrates_byte_for_byte_and_its_idiomatic_form_lists_each_alternative_applied() {
        let exact = migrated(EXAMPLE);
        assert_eq!(exact.text(), MIGRATED);
        assert_eq!(findings(&exact), [found("rewritten", "`weatherObserved.name`")]);
        assert_eq!(exact.exact(), 5);
        assert!(!exact.changes_output());

        let idiomatic = migrated_as(EXAMPLE, MigrationStyle::Idiomatic);
        assert_eq!(idiomatic.text(), IDIOMATIC);
        assert_eq!(
            findings(&idiomatic),
            [
                found("applied", "`weatherObserved.id`"),
                found("applied", "`weatherObserved.name`"),
                found("applied", "`weatherObserved.refDevice.object`"),
            ]
        );
        assert!(idiomatic.changes_output());
    }

    #[test]
    fn a_v5_document_is_already_migrated_and_a_refused_v4_document_gives_its_refusal() {
        assert_eq!(
            migrate(
                r#"{ version: "v5", entities: { s: { id: "urn:ngsi-ld:T:1", type: "T" } } }"#,
                Path::new("m.json5"),
                MigrationStyle::Exact
            )
            .unwrap(),
            Migration::AlreadyV5
        );
        assert!(matches!(
            migrate(&sensor(r#"{ id: { source: "{{ id }}" } }"#), Path::new("m.json5"), MigrationStyle::Exact),
            Err(MigrationError::Mapping(MappingError::ReservedAttributeName { .. }))
        ));
    }

    #[test]
    fn the_migrated_example_reads_back_as_v5_and_changes_no_output() {
        let migrated = migrated(EXAMPLE);

        assert!(read(migrated.text(), Path::new("m.json5")).is_ok());
        assert!(!migrated.changes_output());
        assert_eq!(migrated.count_of(&FindingKind::Rewritten { idiomatic: None }), 1);
    }
}
