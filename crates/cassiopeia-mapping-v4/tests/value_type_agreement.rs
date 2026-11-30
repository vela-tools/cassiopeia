#[cfg(test)]
mod tests {
    use cassiopeia_common::user_agent::UserAgent;
    use cassiopeia_mapping::{
        compiled::compiled_mapping::CompiledMapping,
        error::MappingError,
        template::runner::TemplateRunner,
        value_type_agreement::check_value_types,
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::{
        data_models::DataModels,
        entity::{context::ContextSource, entity_types::EntityTypes, name::NameBuf},
        typing::Typing,
        value::types::TemporalValueType,
    };
    use cassiopeia_value_type_expansion::{error::ExpansionError, value_type_expander::ValueTypeExpander};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{collections::HashMap, path::Path, sync::Arc};

    fn mapping(attributes: &str) -> CompiledMapping {
        let document = format!(
            r#"{{
                version: "v4",
                dataModel: "Alert",
                identity: {{ entityName: "Alert-{{{{ id }}}}" }},
                attributes: {attributes},
            }}"#
        );

        compile(&document, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap().0
    }

    fn checked(attributes: &str, contexts: &ContextSource) -> Result<(), MappingError> {
        let expander = ValueTypeExpander::new(&UserAgent::from("test".to_owned())).unwrap();

        check_value_types(&mapping(attributes), Path::new("sensor.json5"), &expander, contexts)
    }

    fn checked_under_core(attributes: &str) -> Result<(), MappingError> {
        checked(attributes, &ContextSource::None)
    }

    #[test]
    fn the_mapping_s_own_entity_is_checked_before_the_synthetic_entities_it_declares() {
        let attributes = r#"{
            operatedBy: {
                type: "Relationship",
                source: "{{ operator }}",
                target: { entity: "Operator" },
                syntheticEntity: {
                    dataModel: "Operator",
                    identity: { entityName: "{{ operator }}" },
                    attributes: { since: { source: "{{ since }}", transformation: "date", valueType: "DateTime" } },
                },
            },
            due: { source: "{{ due }}", transformation: "datetime", valueType: "Date" },
        }"#;

        let error = checked_under_core(attributes).expect_err("both entities contradict their transformation");

        assert!(matches!(
            &error,
            MappingError::ValueTypeContradictsTransformation { attribute, .. } if attribute.attribute.to_string() == "due"
        ));
    }

    #[test]
    fn a_time_value_type_matching_its_transformation_loads_whichever_way_it_is_spelt() {
        for spelling in ["DateTime", "ngsi-ld:DateTime", "https://uri.etsi.org/ngsi-ld/DateTime"] {
            let attributes = format!(r#"{{ due: {{ source: "{{{{ due }}}}", transformation: "datetime", valueType: "{spelling}" }} }}"#);

            assert!(checked_under_core(&attributes).is_ok(), "{spelling}");
        }
        assert!(checked_under_core(r#"{ day: { source: "{{ day }}", transformation: "date", valueType: "Date" } }"#).is_ok());
        assert!(checked_under_core(r#"{ at: { source: "{{ at }}", transformation: "time", valueType: "Time" } }"#).is_ok());
    }

    #[test]
    fn a_value_type_contradicting_a_time_transformation_is_refused_naming_both() {
        let error = checked_under_core(r#"{ due: { source: "{{ due }}", transformation: "datetime", valueType: "Date" } }"#)
            .expect_err("Date is not what datetime writes");

        assert!(matches!(
            &error,
            MappingError::ValueTypeContradictsTransformation { attribute, implied: TemporalValueType::DateTime, .. } if attribute.attribute.to_string() == "due"
        ));
        assert_eq!(
            error.to_string(),
            r#"Attribute `due` in the mapping document at 'sensor.json5' declares `valueType: "Date"`, but `transformation: "datetime"` produces a `DateTime`; declare `DateTime` or remove the `valueType`"#
        );
    }

    #[test]
    fn a_value_type_that_is_no_time_beside_a_time_transformation_is_refused() {
        let error =
            checked_under_core(r#"{ due: { source: "{{ due }}", transformation: "time", valueType: "PostalAddress" } }"#).expect_err("a time is written");

        assert!(matches!(
            error,
            MappingError::ValueTypeContradictsTransformation {
                implied: TemporalValueType::Time,
                ..
            }
        ));
    }

    #[test]
    fn a_time_value_type_on_a_value_not_read_as_a_time_is_refused_naming_the_transformation_to_add() {
        let error = checked_under_core(r#"{ due: { source: "{{ due }}", valueType: "ngsi-ld:DateTime" } }"#).expect_err("the text is not read as a time");

        assert!(matches!(
            &error,
            MappingError::TimeValueTypeWithoutTransformation {
                named: TemporalValueType::DateTime,
                ..
            }
        ));
        assert!(error.to_string().ends_with(r#"add `transformation: "datetime"`"#), "{error}");
    }

    #[test]
    fn a_value_type_naming_no_time_on_any_other_transformation_loads() {
        assert!(checked_under_core(r#"{ address: { source: "{{ address }}", valueType: "PostalAddress" } }"#).is_ok());
        assert!(checked_under_core(r#"{ price: { source: "{{ price }}", transformation: "float", valueType: "xsd:decimal" } }"#).is_ok());
    }

    #[test]
    fn a_language_property_value_type_expanding_to_lang_string_loads() {
        for spelling in ["langString", "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString"] {
            let attributes = format!(r#"{{ name: {{ type: "LanguageProperty", source: "{{{{ name }}}}", valueType: "{spelling}" }} }}"#);

            assert!(checked_under_core(&attributes).is_ok(), "{spelling}");
        }
    }

    #[test]
    fn a_language_property_value_type_other_than_lang_string_is_refused() {
        let error = checked_under_core(r#"{ name: { type: "LanguageProperty", source: "{{ name }}", valueType: "String" } }"#).expect_err("only langString");

        assert!(matches!(&error, MappingError::LanguagePropertyValueType { attribute, .. } if attribute.attribute.to_string() == "name"));
        assert!(error.to_string().contains("table 5.2.32-1"));
    }

    #[test]
    fn an_instance_value_type_is_checked_against_the_shared_transformation() {
        let error = checked_under_core(
            r#"{
                due: {
                    transformation: "datetime",
                    instances: [
                        { source: "{{ a }}", valueType: "DateTime" },
                        { source: "{{ b }}", valueType: "Time" },
                    ],
                },
            }"#,
        )
        .expect_err("the second instance contradicts the transformation");

        assert!(matches!(&error, MappingError::ValueTypeContradictsTransformation { value_type, .. } if value_type.as_str() == "Time"));
    }

    #[test]
    fn a_sub_attribute_value_type_is_checked_under_its_path() {
        let error = checked_under_core(r#"{ reading: { source: "{{ r }}", properties: { takenAt: { source: "{{ t }}", valueType: "Date" } } } }"#)
            .expect_err("the sub-attribute's text is not read as a date");

        assert!(matches!(&error, MappingError::TimeValueTypeWithoutTransformation { attribute, .. } if attribute.attribute.to_string() == "reading.takenAt"));
    }

    #[test]
    fn a_value_type_on_a_sub_attribute_of_an_instance_is_checked_under_its_path() {
        let error = checked_under_core(
            r#"{
                reading: {
                    instances: [{ source: "{{ r }}", properties: { takenAt: { source: "{{ t }}", valueType: "Time" } } }],
                },
            }"#,
        )
        .expect_err("the instance's sub-attribute text is not read as a time");

        assert!(matches!(&error, MappingError::TimeValueTypeWithoutTransformation { attribute, .. } if attribute.attribute.to_string() == "reading.takenAt"));
    }

    #[test]
    fn a_list_of_times_agrees_with_the_value_type_its_items_have() {
        assert!(checked_under_core(r#"{ slots: { type: "ListProperty", source: "{{ slots }}", transformation: "time", valueType: "Time" } }"#).is_ok());
    }

    #[test]
    fn a_value_type_contradicting_the_items_of_a_list_of_times_is_refused() {
        let error = checked_under_core(r#"{ slots: { type: "ListProperty", source: "{{ slots }}", transformation: "time", valueType: "DateTime" } }"#)
            .expect_err("each item is a Time, which the valueList's valueType types");

        assert!(matches!(
            error,
            MappingError::ValueTypeContradictsTransformation {
                implied: TemporalValueType::Time,
                ..
            }
        ));
    }

    #[test]
    fn a_time_value_type_on_a_list_whose_items_are_not_read_as_times_is_refused() {
        let error =
            checked_under_core(r#"{ slots: { type: "ListProperty", source: "{{ slots }}", valueType: "Time" } }"#).expect_err("the items are kept as read");

        assert!(matches!(
            error,
            MappingError::TimeValueTypeWithoutTransformation {
                named: TemporalValueType::Time,
                ..
            }
        ));
    }

    #[test]
    fn a_user_context_term_mapped_to_a_time_data_type_names_that_data_type() {
        let context = serde_json::from_value(json!({"Due": "https://uri.etsi.org/ngsi-ld/DateTime"})).unwrap();
        let contexts = ContextSource::PerTyping(HashMap::from([(
            Arc::new(Typing::new(EntityTypes::from(NameBuf::new("Alert").unwrap()), DataModels::default())),
            context,
        )]));

        let error = checked(r#"{ due: { source: "{{ due }}", valueType: "Due" } }"#, &contexts).expect_err("Due names a DateTime under this context");

        assert!(matches!(
            error,
            MappingError::TimeValueTypeWithoutTransformation {
                named: TemporalValueType::DateTime,
                ..
            }
        ));
    }

    #[test]
    fn a_value_type_expanding_to_no_iri_is_refused_naming_its_attribute() {
        let context = serde_json::from_value(json!({"Anonymous": "_:b0"})).unwrap();

        let error =
            checked(r#"{ shape: { source: "{{ s }}", valueType: "Anonymous" } }"#, &ContextSource::Static(context)).expect_err("a blank node is no datatype");

        assert!(
            matches!(&error, MappingError::UnexpandableValueType { attribute, source, .. } if attribute.attribute.to_string() == "shape" && matches!(**source, ExpansionError::NotAnIri { .. }))
        );
    }

    #[test]
    fn a_value_type_inside_a_synthetic_entity_is_checked_too() {
        let error = checked_under_core(
            r#"{
                site: {
                    type: "Relationship",
                    source: "{{ id }}",
                    target: { entity: "Site" },
                    syntheticEntity: {
                        dataModel: "Site",
                        identity: { entityName: "Site-{{ id }}" },
                        attributes: { openedOn: { source: "{{ opened }}", transformation: "date", valueType: "DateTime" } },
                    },
                },
            }"#,
        )
        .expect_err("date writes a Date");

        assert!(matches!(&error, MappingError::ValueTypeContradictsTransformation { attribute, .. } if attribute.attribute.to_string() == "openedOn"));
    }

    #[test]
    fn a_mapping_declaring_no_value_type_is_not_expanded() {
        let contexts = ContextSource::Static(serde_json::from_value(json!("http://127.0.0.1:9/unreachable.jsonld")).unwrap());

        assert!(checked(r#"{ temperature: { source: "{{ t }}", transformation: "float" } }"#, &contexts).is_ok());
    }

    #[test]
    fn a_context_that_cannot_be_loaded_refuses_the_mapping() {
        let contexts = ContextSource::Static(serde_json::from_value(json!("http://127.0.0.1:9/unreachable.jsonld")).unwrap());

        let error = checked(r#"{ address: { source: "{{ a }}", valueType: "PostalAddress" } }"#, &contexts).expect_err("the context cannot be loaded");

        assert!(
            matches!(&error, MappingError::UnexpandableValueType { attribute, source, .. } if attribute.attribute.to_string() == "address" && matches!(**source, ExpansionError::Expansion(_)))
        );
    }
}
