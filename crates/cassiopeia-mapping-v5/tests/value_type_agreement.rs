//! How the `valueType`s of a mapping format v5 document agree with the values their attributes read,
//! once expanded against the `@context` the entities are written with.

#[cfg(test)]
mod print_round_trip;

#[cfg(test)]
mod tests {
    use crate::print_round_trip::assert_prints_back;
    use cassiopeia_common::user_agent::UserAgent;
    use cassiopeia_mapping::{
        compiled::compiled_mapping::CompiledMapping,
        error::MappingError,
        template::runner::TemplateRunner,
        value_type_agreement::check_value_types,
    };
    use cassiopeia_mapping_v5::read::{compile, read};
    use cassiopeia_ngsi_ld::{
        data_models::DataModels,
        entity::{attribute::NgsiLdAttributeKind, context::ContextSource, entity_types::EntityTypes, name::NameBuf},
        typing::Typing,
        value::types::TemporalValueType,
    };
    use cassiopeia_value_type_expansion::value_type_expander::ValueTypeExpander;
    use serde_json::json;
    use std::{collections::HashMap, path::Path, sync::Arc};

    /// A document of one `Alert` entity template declaring `attributes`, a JSON5 object's members,
    /// checked to print back as itself.
    fn mapping(attributes: &str) -> CompiledMapping {
        let document = format!(r#"{{ version: "v5", entities: {{ alert: {{ id: "urn:ngsi-ld:Alert:{{{{ id }}}}", type: "Alert", {attributes} }} }} }}"#);
        assert_prints_back(&read(&document, Path::new("test.json5")).unwrap());
        compile(&document, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap().0
    }

    /// `attributes` checked against a `@context` that maps the term `Due` to the core `DateTime`.
    fn checked_with_due(attributes: &str) -> Result<(), MappingError> {
        let context = serde_json::from_value(json!({ "Due": "https://uri.etsi.org/ngsi-ld/DateTime" })).unwrap();
        let contexts = ContextSource::PerTyping(HashMap::from([(
            Arc::new(Typing::new(EntityTypes::from(NameBuf::new("Alert").unwrap()), DataModels::default())),
            context,
        )]));
        let expander = ValueTypeExpander::new(&UserAgent::from("test".to_owned())).unwrap();
        check_value_types(&mapping(attributes), Path::new("station.json5"), &expander, &contexts)
    }

    #[test]
    fn a_time_value_type_in_a_core_spelling_reads_its_value_as_that_time() {
        for spelling in ["DateTime", "ngsi-ld:DateTime", "https://uri.etsi.org/ngsi-ld/DateTime"] {
            assert!(
                checked_with_due(&format!(r#"due: {{ value: "{{{{ d }}}}", valueType: "{spelling}" }}"#)).is_ok(),
                "{spelling}"
            );
        }
    }

    #[test]
    fn a_term_the_context_expands_to_a_time_is_refused_naming_the_spellings_that_read_one() {
        let error = checked_with_due(r#"due: { value: "{{ d }}", valueType: "Due" }"#).unwrap_err();

        assert!(
            matches!(&error, MappingError::TimeValueTypeSpelling { attribute, named: TemporalValueType::DateTime, .. } if attribute.attribute.to_string() == "due"),
            "{error:?}"
        );
        assert!(
            error
                .to_string()
                .starts_with("Attribute `alert.due` in the mapping document at 'station.json5' declares `valueType: \"Due\"`"),
            "{error}"
        );
        assert!(error.to_string().contains("`ngsi-ld:DateTime`"), "{error}");
        assert!(!error.to_string().contains("transformation"), "{error}");
    }

    #[test]
    fn a_term_the_context_expands_to_a_time_on_a_type_holding_none_is_refused_naming_the_type() {
        let error = checked_with_due(r#"track: { type: "GeoProperty", value: "{{ g }}", valueType: "Due" }"#).unwrap_err();

        assert!(
            matches!(
                &error,
                MappingError::TimeValueTypeNotHeld {
                    kind: NgsiLdAttributeKind::GeoProperty,
                    named: TemporalValueType::DateTime,
                    ..
                }
            ),
            "{error:?}"
        );
    }
}
