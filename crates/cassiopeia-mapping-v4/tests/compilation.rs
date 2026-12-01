#[cfg(test)]
mod tests {
    use cassiopeia_mapping::{
        compiled::compiled_mapping::CompiledMapping,
        document::{attribute_declaration::AttributeDeclaration, structured_value::StructuredValue, value_declaration::ValueDeclaration},
        error::MappingError,
        source_reads::{SourceKey, SourceReads},
        template::{CompiledTemplate, TemplateSource, runner::TemplateRunner},
        template_site::TemplateSite,
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, error::NgsiLdError, name::NameBuf};
    use pretty_assertions::assert_eq;
    use std::{collections::BTreeSet, error::Error, path::Path};

    const ORIGIN: &str = "sensor.json5";

    /// A mapping document declaring `attributes`, with `identity` and `scope` members spliced in.
    fn document(identity: &str, scope: &str, attributes: &str) -> String {
        format!(r#"{{ version: "v4", dataModel: "Sensor", identity: {{ entityName: "{identity}" }}, {scope} attributes: {attributes} }}"#)
    }

    fn compiled(document: &str) -> Result<CompiledMapping, MappingError> {
        compile(document, Path::new(ORIGIN), &mut TemplateRunner::new()).map(|(mapping, _)| mapping)
    }

    /// The site and template of a rejection, after checking it names the document.
    fn rejection(document: &str) -> (TemplateSite, TemplateSource) {
        match compiled(document) {
            Err(MappingError::UncompilableTemplate { location, source }) => {
                assert_eq!(*location.root.document, *Path::new(ORIGIN));
                (location.site, source.template().clone())
            }
            other => panic!("expected an uncompilable template, got {other:?}"),
        }
    }

    /// The hint a rejection chains under its headline.
    fn hint(document: &str) -> String {
        let error = compiled(document).unwrap_err();

        error.source().expect("the hint is chained").to_string()
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    fn attribute(value: &str) -> TemplateSite {
        TemplateSite::Attribute(AttributePath::top_level(name(value)))
    }

    /// The site of the sub-attribute `sub_attributes` name, outermost first, beneath `root`.
    fn sub_attribute(root: &str, sub_attributes: &[&str]) -> TemplateSite {
        TemplateSite::Attribute(AttributePath::new(
            name(root),
            sub_attributes.iter().map(|value| name(value)).collect(),
            Vec::new(),
        ))
    }

    fn keys(names: &[&str]) -> SourceReads {
        SourceReads::Keys(names.iter().map(|name| SourceKey::new(name)).collect::<BTreeSet<SourceKey>>())
    }

    /// The compiled template an attribute `attribute_name` of the mapping's entity reads its value from,
    /// which is a Property declaring a template as its source.
    fn value_template<'a>(mapping: &'a CompiledMapping, attribute_name: &str) -> &'a CompiledTemplate {
        let AttributeDeclaration::Property(property) = mapping.entities()[0].attributes()[&name(attribute_name)].first() else {
            panic!("{attribute_name} is a Property");
        };
        let ValueDeclaration::Structured(StructuredValue::Template(template)) = property.value().value() else {
            panic!("{attribute_name} reads one template");
        };
        template
    }

    #[test]
    fn a_v4_template_still_shifts_a_time_with_date_subtract_seconds_and_with_date_shift() {
        let mapping = compiled(&document(
            "{{ id }}",
            "",
            r#"{ start: { source: "{{ end | date_subtract_seconds(seconds=20) }}" }, later: { source: "{{ end | date_shift(by='PT1H') }}" } }"#,
        ));

        assert!(mapping.is_ok(), "{mapping:?}");
    }

    #[test]
    fn a_mapping_whose_templates_all_parse_compiles_every_one() {
        let mapping = compiled(&document(
            "S-{{ id }}",
            r#"scope: "/{{ city }}","#,
            r#"{ temperature: { source: "{{ t | upper }}" } }"#,
        ))
        .unwrap();

        let entity = &mapping.entities()[0];
        assert!(entity.scope().is_some());
        assert!(matches!(value_template(&mapping, "temperature"), CompiledTemplate::Expression(_)));
    }

    #[test]
    fn an_attribute_source_with_a_syntax_error_is_rejected_naming_the_document_and_the_attribute() {
        let document = document("S-{{ id }}", "", r#"{ temperature: { source: "{{ t | upper " } }"#);

        assert_eq!(rejection(&document), (attribute("temperature"), TemplateSource::new("{{ t | upper ")));
        let message = compiled(&document).unwrap_err().to_string();
        assert!(message.contains(ORIGIN));
        assert!(message.contains("temperature"));
    }

    #[test]
    fn an_attribute_source_with_an_unclosed_conditional_is_rejected() {
        let document = document("S-{{ id }}", "", r#"{ temperature: { source: "{% if t %}{{ t | upper }}" } }"#);

        assert_eq!(
            rejection(&document),
            (attribute("temperature"), TemplateSource::new("{% if t %}{{ t | upper }}"))
        );
    }

    #[test]
    fn an_attribute_source_with_an_unclosed_field_reference_is_rejected_naming_the_document_and_the_attribute() {
        let document = document("S-{{ id }}", "", r#"{ stationName: { source: "Station-{{ id" } }"#);

        assert_eq!(rejection(&document), (attribute("stationName"), TemplateSource::new("Station-{{ id")));
        let message = compiled(&document).unwrap_err().to_string();
        assert!(message.contains(ORIGIN));
        assert!(message.contains("stationName"));
    }

    #[test]
    fn an_entity_name_with_an_unclosed_field_reference_is_rejected() {
        let document = document("S-{{ id", "", "{}");

        assert_eq!(rejection(&document), (TemplateSite::EntityName, TemplateSource::new("S-{{ id")));
    }

    #[test]
    fn an_attribute_source_with_an_unfiltered_unclosed_conditional_is_rejected() {
        let document = document("S-{{ id }}", "", r#"{ temperature: { source: "{%if t%}{{ t }}" } }"#);

        assert_eq!(rejection(&document), (attribute("temperature"), TemplateSource::new("{%if t%}{{ t }}")));
    }

    #[test]
    fn an_attribute_source_with_an_unregistered_filter_is_rejected() {
        let document = document("S-{{ id }}", "", r#"{ temperature: { source: "{{ t | no_such_filter }}" } }"#);

        assert_eq!(rejection(&document).0, attribute("temperature"));
    }

    #[test]
    fn a_list_source_entry_with_a_syntax_error_is_rejected() {
        let document = document("S-{{ id }}", "", r#"{ refs: { source: ["{{ a }}", "{{ b | upper "] } }"#);

        assert_eq!(rejection(&document), (attribute("refs"), TemplateSource::new("{{ b | upper ")));
    }

    #[test]
    fn an_entity_name_with_a_syntax_error_is_rejected() {
        let document = document("S-{{ id | upper ", "", "{}");

        assert_eq!(rejection(&document), (TemplateSite::EntityName, TemplateSource::new("S-{{ id | upper ")));
    }

    #[test]
    fn a_scope_with_a_syntax_error_is_rejected() {
        let document = document("S-{{ id }}", r#"scope: "/{{ city | lower ","#, "{}");

        assert_eq!(rejection(&document), (TemplateSite::Scope, TemplateSource::new("/{{ city | lower ")));
    }

    /// The reason a mapping with an unwritable literal scope is refused, after checking the refusal
    /// names the document and the `scope` member.
    fn unwritable_scope(document: &str) -> NgsiLdError {
        match compiled(document) {
            Err(MappingError::UnwritableScope { location, source }) => {
                assert_eq!(*location.root.document, *Path::new(ORIGIN));
                assert_eq!(location.site, TemplateSite::Scope);
                source
            }
            other => panic!("expected an unwritable scope, got {other:?}"),
        }
    }

    #[test]
    fn a_literal_ngsi_ld_null_scope_is_rejected_naming_the_document_and_the_scope() {
        let document = document("S-{{ id }}", r#"scope: "urn:ngsi-ld:null","#, "{}");

        assert!(matches!(unwritable_scope(&document), NgsiLdError::NullScope));
        assert!(compiled(&document).unwrap_err().to_string().contains(ORIGIN));
        assert_eq!(hint(&document), NgsiLdError::NullScope.to_string());
    }

    #[test]
    fn a_literal_ngsi_ld_null_in_a_scope_list_is_rejected() {
        let document = document("S-{{ id }}", r#"scope: ["/Madrid", "urn:ngsi-ld:null"],"#, "{}");

        assert!(matches!(unwritable_scope(&document), NgsiLdError::NullScope));
    }

    #[test]
    fn a_literal_malformed_scope_is_rejected_as_illegal() {
        let document = document("S-{{ id }}", r#"scope: "/Madrid Centro","#, "{}");

        assert!(matches!(unwritable_scope(&document), NgsiLdError::InvalidScope { rejected } if &*rejected == "/Madrid Centro"));
    }

    #[test]
    fn a_literal_illegal_entry_in_a_scope_list_is_rejected_quoting_that_entry_alone() {
        let document = document("S-{{ id }}", r#"scope: ["/Ljubljana", "/Novo-mesto"],"#, "{}");

        assert!(matches!(unwritable_scope(&document), NgsiLdError::InvalidScope { rejected } if &*rejected == "/Novo-mesto"));
    }

    #[test]
    fn a_synthetic_entity_s_literal_illegal_scope_is_rejected() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ owner: { type: "Relationship", source: "{{ id }}", target: { entity: "Organization" }, syntheticEntity: { dataModel: "Organization", identity: { entityName: "O-{{ id }}" }, scope: "/Novo-mesto", attributes: {} } } }"#,
        );

        assert!(matches!(unwritable_scope(&document), NgsiLdError::InvalidScope { rejected } if &*rejected == "/Novo-mesto"));
    }

    #[test]
    fn a_synthetic_entity_s_literal_ngsi_ld_null_scope_is_rejected() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ owner: { type: "Relationship", source: "{{ id }}", target: { entity: "Organization" }, syntheticEntity: { dataModel: "Organization", identity: { entityName: "O-{{ id }}" }, scope: "urn:ngsi-ld:null", attributes: {} } } }"#,
        );

        assert!(matches!(unwritable_scope(&document), NgsiLdError::NullScope));
    }

    #[test]
    fn a_literal_legal_scope_and_an_empty_literal_scope_compile() {
        for scope in [r#"scope: "/Madrid/Gardens","#, r#"scope: "","#] {
            assert!(compiled(&document("S-{{ id }}", scope, "{}")).is_ok(), "{scope}");
        }
    }

    #[test]
    fn a_scope_template_that_may_resolve_to_the_ngsi_ld_null_compiles() {
        assert!(compiled(&document("S-{{ id }}", r#"scope: "{{ s }}","#, "{}")).is_ok());
    }

    #[test]
    fn an_expires_at_with_a_syntax_error_is_rejected_naming_the_site() {
        let document = document("S-{{ id }}", r#"expiresAt: "{{ until | lower ","#, "{}");

        assert_eq!(rejection(&document), (TemplateSite::ExpiresAt, TemplateSource::new("{{ until | lower ")));
        assert!(compiled(&document).unwrap_err().to_string().contains("expiresAt"));
    }

    #[test]
    fn the_expires_at_source_is_read() {
        let mapping = compiled(&document(
            "{{ id }}",
            r#"expiresAt: "{{ until }}","#,
            r#"{ t: { source: "{{ temperature }}" } }"#,
        ))
        .unwrap();

        assert_eq!(mapping.entities()[0].source_reads(), &keys(&["id", "temperature", "until"]));
        assert!(mapping.entities()[0].expires_at().is_some());
    }

    #[test]
    fn a_scope_list_entry_with_a_syntax_error_is_rejected() {
        let document = document("S-{{ id }}", r#"scope: ["/Ljubljana", "/{% if zone %}{{ zone | lower }}"],"#, "{}");

        assert_eq!(rejection(&document).0, TemplateSite::Scope);
    }

    #[test]
    fn a_nested_mapping_with_a_syntax_error_is_reported_as_a_member_of_its_attribute() {
        let document = document("S-{{ id }}", "", r#"{ address: { mappings: { city: { source: "{{ city | upper " } } } }"#);

        assert_eq!(
            rejection(&document).0,
            TemplateSite::Attribute(AttributePath::new(name("address"), Vec::new(), vec![name("city")]))
        );
    }

    #[test]
    fn a_property_with_a_syntax_error_is_reported_under_its_path_from_the_attribute() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ temperature: { source: "{{ t }}", properties: { unitCode: { source: "{{ u | upper " } } } }"#,
        );

        assert_eq!(rejection(&document).0, sub_attribute("temperature", &["unitCode"]));
        assert!(compiled(&document).unwrap_err().to_string().contains("attribute `temperature.unitCode`"));
    }

    #[test]
    fn a_property_of_a_relationship_with_a_syntax_error_is_reported_under_its_path_from_the_relationship() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ hasLeadActor: { type: "Relationship", source: "{{ actor }}", target: { entity: "Person" }, properties: { castSize: { source: "{{ n | lower " } } } }"#,
        );

        assert_eq!(rejection(&document).0, sub_attribute("hasLeadActor", &["castSize"]));
    }

    #[test]
    fn a_sub_attribute_two_levels_down_with_a_syntax_error_is_reported_under_its_whole_path() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ temperature: { source: "{{ t }}", properties: { accuracy: { source: "{{ a }}", properties: { level: { source: "{{ l | upper " } } } } } }"#,
        );

        assert_eq!(rejection(&document).0, sub_attribute("temperature", &["accuracy", "level"]));
    }

    #[test]
    fn a_compiled_observed_at_qualifier_remembers_its_path_from_the_attribute() {
        let mapping = compiled(&document(
            "S-{{ id }}",
            "",
            r#"{ temperature: { source: "{{ t }}", properties: { observedAt: { source: "{{ at | upper }}" } } } }"#,
        ))
        .unwrap();

        let AttributeDeclaration::Property(temperature) = mapping.entities()[0].attributes()[&name("temperature")].first() else {
            panic!("temperature is a Property");
        };
        let observed_at = temperature.qualifiers().observed_at().as_ref().expect("the attribute declares an observedAt");
        let ValueDeclaration::Structured(StructuredValue::Template(CompiledTemplate::Expression(template))) = observed_at.value() else {
            panic!("expected one typed Tera template");
        };
        assert_eq!(template.origin.location.site, sub_attribute("temperature", &["observedAt"]));
    }

    #[test]
    fn a_property_of_an_instance_with_a_syntax_error_is_reported_under_the_attribute_declaring_the_instance() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ temperature: { instances: [{ source: "{{ a }}", properties: { unitCode: { source: "{{ u | upper " } } }] } }"#,
        );

        assert_eq!(rejection(&document).0, sub_attribute("temperature", &["unitCode"]));
    }

    #[test]
    fn a_language_map_entry_with_a_syntax_error_is_reported_under_its_attribute() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ name: { type: "LanguageProperty", languageMap: { en: { source: "{{ en | upper " } } } }"#,
        );

        assert_eq!(rejection(&document).0, attribute("name"));
    }

    #[test]
    fn an_instance_source_with_a_syntax_error_is_reported_under_its_attribute() {
        let document = document("S-{{ id }}", "", r#"{ temperature: { instances: [{ source: "{{ a | float " }] } }"#);

        assert_eq!(rejection(&document), (attribute("temperature"), TemplateSource::new("{{ a | float ")));
    }

    #[test]
    fn a_synthetic_entity_template_with_a_syntax_error_is_rejected() {
        let document = document(
            "S-{{ id }}",
            "",
            r#"{ owner: { type: "Relationship", source: "{{ id }}", target: { entity: "Organization" }, syntheticEntity: { dataModel: "Organization", identity: { entityName: "O-{{ id | upper " }, attributes: {} } } }"#,
        );

        assert_eq!(rejection(&document), (TemplateSite::EntityName, TemplateSource::new("O-{{ id | upper ")));
    }

    #[test]
    fn an_attribute_source_with_a_hyphenated_name_is_rejected_naming_the_attribute_and_the_token() {
        let document = document("S-{{ id }}", "", r#"{ stationId: { source: "{{ station-id }}" } }"#);

        assert_eq!(rejection(&document), (attribute("stationId"), TemplateSource::new("{{ station-id }}")));
        assert!(compiled(&document).unwrap_err().to_string().contains("stationId"));
        assert_eq!(
            hint(&document),
            "`station-id` in `{{ station-id }}` is ambiguous: write `this['station-id']` to read the field, or `station - id` to subtract"
        );
    }

    #[test]
    fn an_attribute_source_with_a_non_ascii_name_in_an_expression_is_rejected_suggesting_the_bracketed_spelling() {
        let document = document("S-{{ id }}", "", r#"{ time: { source: "{{ čas | upper }}" } }"#);

        assert_eq!(rejection(&document), (attribute("time"), TemplateSource::new("{{ čas | upper }}")));
        assert_eq!(
            hint(&document),
            "`čas` in `{{ čas | upper }}` is not a name Tera can read: write `this['čas']` to read the field"
        );
    }

    #[test]
    fn an_attribute_source_with_a_lone_non_ascii_name_compiles_to_a_direct_lookup() {
        let mapping = compiled(&document("S-{{ id }}", "", r#"{ time: { source: "{{ čas }}" } }"#)).unwrap();

        assert!(matches!(value_template(&mapping, "time"), CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "čas"));
    }

    #[test]
    fn an_entity_name_with_a_hyphenated_name_is_rejected_naming_the_identity() {
        let document = document("{{ station-id }}", "", "{}");

        assert_eq!(rejection(&document), (TemplateSite::EntityName, TemplateSource::new("{{ station-id }}")));
        assert!(compiled(&document).unwrap_err().to_string().contains("identity.entityName"));
    }

    #[test]
    fn a_compiled_tera_template_remembers_the_document_and_the_attribute_declaring_it() {
        let mapping = compiled(&document("S-{{ id }}", "", r#"{ temperature: { source: "{{ t | upper }}" } }"#)).unwrap();

        let CompiledTemplate::Expression(template) = value_template(&mapping, "temperature") else {
            panic!("expected one typed Tera template");
        };
        assert_eq!(*template.origin.location.root.document, *Path::new(ORIGIN));
        assert_eq!(template.origin.location.site, attribute("temperature"));
    }

    #[test]
    fn the_identity_scope_and_attribute_sources_are_all_read() {
        let mapping = compiled(&document(
            "{{ id }}",
            r#"scope: "/{{ region }}","#,
            r#"{ t: { source: "{{ temperature }}" }, location: { type: "GeoProperty", source: ["{{ lon }}", "{{ lat }}"], transformation: "point" } }"#,
        ))
        .unwrap();

        assert_eq!(mapping.entities()[0].source_reads(), &keys(&["id", "lat", "lon", "region", "temperature"]));
    }

    #[test]
    fn properties_observed_at_and_nested_mappings_are_read() {
        let mapping = compiled(&document(
            "{{ id }}",
            "",
            r#"{
                t: { source: "{{ temperature }}", properties: { observedAt: { source: "{{ ts }}" }, unitCode: { source: "CEL" } } },
                address: { type: "Property", mappings: { city: { source: "{{ town }}" } } },
            }"#,
        ))
        .unwrap();

        assert_eq!(mapping.entities()[0].source_reads(), &keys(&["id", "temperature", "town", "ts"]));
    }

    #[test]
    fn relationship_sources_and_every_instance_source_are_read() {
        let mapping = compiled(&document(
            "{{ id }}",
            "",
            r#"{
                owner: { type: "Relationship", source: "{{ owner_id }}", target: { entity: "Organization" } },
                servesAirport: {
                    type: "Relationship",
                    target: { entity: "Airport" },
                    instances: [
                        { source: "{{ departure }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:{{ leg }}" } } },
                        { source: "{{ arrival }}" },
                    ],
                },
            }"#,
        ))
        .unwrap();

        assert_eq!(mapping.entities()[0].source_reads(), &keys(&["arrival", "departure", "id", "leg", "owner_id"]));
    }
}
