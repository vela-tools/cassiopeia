use crate::{finding::finding, lowering::document_lowering::lower, mapping::Mapping};
use cassiopeia_mapping::{
    compiled::compiled_mapping::CompiledMapping,
    document::mapping_document::MappingDocument,
    error::Result,
    mapping_finding::MappingFinding,
    template::runner::TemplateRunner,
};
use std::path::Path;

/// Reads a mapping format v4 document held in memory into a mapping document of the model, with
/// everything loading it found and kept loading past. `origin` names the document in error messages.
///
/// The document is parsed and checked as v4 checks it: its keys without effect taken out, its
/// reserved names, the placement of its instances and value types, and the conversion of every
/// declaration. It is then lowered into the model (see the lowering module), which drops every
/// construct the specification defines nowhere. Each key without effect and each dropped construct
/// is one finding.
///
/// # Errors
/// Returns the [`MappingError`](cassiopeia_mapping::error::MappingError) the document is refused
/// with when it cannot be parsed or a check refuses it.
pub fn read(content: &str, origin: &Path) -> Result<(MappingDocument, Vec<MappingFinding>)> {
    let mapping = Mapping::from_json5(content, origin)?;
    let (document, dropped) = lower(&mapping)?;
    let findings = mapping.ignored_keys().iter().chain(&dropped).map(finding).collect();
    Ok((document, findings))
}

/// Reads a mapping format v4 document held in memory (see [`read`]) and compiles every template of
/// the mapping document it lowers to against `runner`.
///
/// # Errors
/// Returns the [`MappingError`](cassiopeia_mapping::error::MappingError) of [`read`], or of the
/// first template that cannot be compiled.
pub fn compile(content: &str, origin: &Path, runner: &mut TemplateRunner) -> Result<(CompiledMapping, Vec<MappingFinding>)> {
    let (document, findings) = read(content, origin)?;
    Ok((CompiledMapping::compile(&document, origin, runner)?, findings))
}

#[cfg(test)]
mod tests {
    use crate::read::read;
    use cassiopeia_common::user_agent::UserAgent;
    use cassiopeia_diagnostic::code::mapping_code::MappingCode;
    use cassiopeia_mapping::{
        compiled::compiled_mapping::CompiledMapping,
        error::MappingError,
        observation_slot::{AttributeSlots, SlotIndex},
        source_reads::{SourceKey, SourceReads},
        template::runner::TemplateRunner,
        template_site::TemplateSite,
        value_type_agreement::check_value_types,
    };
    use cassiopeia_ngsi_ld::{entity::context::ContextSource, value::types::TemporalValueType};
    use cassiopeia_value_type_expansion::value_type_expander::ValueTypeExpander;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{collections::BTreeSet, path::Path};

    /// A `Sensor` document declaring `attributes`, its entity named by `{{ id }}`.
    fn sensor(attributes: &str) -> String {
        format!(r#"{{ version: "v4", dataModel: "Sensor", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {attributes} }}"#)
    }

    /// `document` read and compiled.
    fn compiled(document: &str) -> Result<CompiledMapping, MappingError> {
        let (document, _) = read(document, Path::new("sensor.json5"))?;
        CompiledMapping::compile(&document, Path::new("sensor.json5"), &mut TemplateRunner::new())
    }

    fn keys(names: &[&str]) -> SourceReads {
        SourceReads::Keys(names.iter().map(|name| SourceKey::new(name)).collect::<BTreeSet<SourceKey>>())
    }

    #[test]
    fn every_observed_at_reading_a_template_is_named_by_the_attribute_it_qualifies() {
        let mapping = compiled(&sensor(
            r#"{
                reading: {
                    source: "{{ r }}",
                    properties: {
                        observedAt: { source: "{{ time }}", transformation: "datetime" },
                        accuracy: { source: "{{ a }}", properties: { observedAt: { source: "{{ time }}" } } },
                    },
                },
                status: { source: "{{ s }}", properties: { observedAt: { source: "{{ status_time }}" } } },
                name: { source: "{{ name }}" },
            }"#,
        ))
        .unwrap();
        let attributes: Vec<Vec<String>> = mapping.entities()[0]
            .observation_plan()
            .templates()
            .iter()
            .map(|template| template.attributes().iter().map(ToString::to_string).collect())
            .collect();

        assert!(mapping.is_temporal());
        assert_eq!(attributes, [vec!["reading", "reading"], vec!["status"]]);
    }

    #[test]
    fn one_distinct_template_has_no_slots_and_an_instance_s_own_overrides_the_shared_one() {
        let shared = compiled(&sensor(
            r#"{
                reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ time }}" } } },
                status: { source: "{{ s }}", properties: { observedAt: { source: "{{ time }}" } } },
            }"#,
        ))
        .unwrap();
        assert_eq!(shared.entities()[0].observation_plan().slot_templates(), &[]);

        let overridden = compiled(&sensor(
            r#"{
                forecast: {
                    properties: { observedAt: { source: "{{ tc }}" } },
                    instances: [
                        { source: "{{ a }}", properties: { observedAt: { source: "{{ ta }}" } } },
                        { source: "{{ b }}" },
                    ],
                },
            }"#,
        ))
        .unwrap();
        let plan = overridden.entities()[0].observation_plan();
        assert_eq!(
            plan.templates().iter().map(|template| template.source().to_string()).collect::<Vec<_>>(),
            ["{{ ta }}", "{{ tc }}"]
        );
        assert_eq!(
            plan.slots_of(0),
            Some(&AttributeSlots::new(None, vec![Some(SlotIndex::new(0)), Some(SlotIndex::new(1))]))
        );
    }

    #[test]
    fn a_template_reads_its_own_keys_a_peer_reads_its_own_and_the_record_whole_reads_everything() {
        let mapping = compiled(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ id }}" },
                scope: "/{{ city }}",
                expiresAt: "{{ until }}",
                attributes: {
                    temperature: { source: "{{ t }}", properties: { observedAt: { source: "{{ ts }}" } } },
                    owner: {
                        type: "Relationship",
                        source: "{{ owner_id }}",
                        target: { entity: "Organization" },
                        syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ owner_id }}" }, attributes: { name: { source: "{{ owner_name }}" } } },
                    },
                },
            }"#,
        )
        .unwrap();
        let [peer, main] = mapping.entities() else {
            panic!("a peer and the document's entity");
        };

        assert_eq!(main.source_reads(), &keys(&["city", "id", "owner_id", "t", "ts", "until"]));
        assert_eq!(peer.source_reads(), &keys(&["owner_id", "owner_name"]));
        assert_eq!(
            compiled(&sensor(r#"{ raw: { type: "JsonProperty", source: "{{ context }}" } }"#))
                .unwrap()
                .entities()[0]
                .source_reads(),
            &SourceReads::Everything
        );
    }

    #[test]
    fn the_tokens_a_list_relationship_s_peers_are_built_from_are_no_read_of_the_declaring_template() {
        let mapping = compiled(&sensor(
            r#"{
                lines: {
                    type: "ListRelationship",
                    source: "{{ codes }}",
                    target: { entity: "Line" },
                    syntheticEntity: { dataModel: "Line", identity: { entityName: "{{ this[0] }}" }, attributes: {} },
                },
            }"#,
        ))
        .unwrap();
        let [_, main] = mapping.entities() else {
            panic!("a peer and the document's entity");
        };

        assert_eq!(main.source_reads(), &keys(&["id"]));
    }

    #[test]
    fn a_template_that_cannot_be_compiled_is_refused_naming_its_site() {
        let observed = compiled(&sensor(
            r#"{ temperature: { source: "{{ t }}", properties: { observedAt: { source: "{{ ts | upper " } } } }"#,
        ))
        .unwrap_err();
        assert!(matches!(&observed, MappingError::UncompilableTemplate { location, .. } if location.site == TemplateSite::ObservedAt));
        assert!(observed.to_string().contains("sensor.json5"));

        let named = compiled(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "{{ id | upper " }, attributes: {} }"#).unwrap_err();
        assert!(matches!(&named, MappingError::UncompilableTemplate { location, .. } if location.site == TemplateSite::EntityName));

        let scope =
            compiled(r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "{{ id }}" }, scope: "urn:ngsi-ld:null", attributes: {} }"#).unwrap_err();
        assert!(matches!(&scope, MappingError::UnwritableScope { location, .. } if location.site == TemplateSite::Scope));
    }

    /// What checking the value types of `attributes` against the `@context` `contexts` give finds.
    fn value_types_under(attributes: &str, contexts: &ContextSource) -> Result<(), MappingError> {
        let expander = ValueTypeExpander::new(&UserAgent::from("test".to_owned())).unwrap();
        check_value_types(&compiled(&sensor(attributes)).unwrap(), Path::new("sensor.json5"), &expander, contexts)
    }

    /// What checking the value types of `attributes` against the core `@context` finds.
    fn value_types(attributes: &str) -> Result<(), MappingError> {
        value_types_under(attributes, &ContextSource::None)
    }

    #[test]
    fn a_language_property_s_value_type_is_only_lang_string() {
        assert!(value_types(r#"{ label: { type: "LanguageProperty", source: "{{ l }}", valueType: "langString" } }"#).is_ok());
        assert!(matches!(
            value_types(r#"{ label: { type: "LanguageProperty", source: "{{ l }}", valueType: "String" } }"#),
            Err(MappingError::LanguagePropertyValueType { attribute, .. }) if attribute.attribute.to_string() == "label"
        ));
    }

    #[test]
    fn a_value_type_contradicting_a_time_reading_is_refused_naming_both() {
        let error = value_types(r#"{ due: { source: "{{ due }}", transformation: "datetime", valueType: "Date" } }"#).unwrap_err();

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
    fn a_time_value_type_without_a_time_reading_is_refused_naming_the_reading_to_add() {
        let error = value_types(r#"{ reading: { source: "{{ r }}", properties: { takenAt: { source: "{{ t }}", valueType: "DateTime" } } } }"#).unwrap_err();

        assert!(matches!(&error, MappingError::TimeValueTypeWithoutTransformation { attribute, .. } if attribute.attribute.to_string() == "reading.takenAt"));
        assert!(error.to_string().ends_with(r#"add `transformation: "datetime"`"#), "{error}");
    }

    #[test]
    fn a_value_type_expanding_to_no_iri_is_refused_naming_it() {
        let context = serde_json::from_value(json!({"Anonymous": "_:b0"})).unwrap();

        assert!(matches!(
            value_types_under(r#"{ shape: { source: "{{ s }}", valueType: "Anonymous" } }"#, &ContextSource::Static(context)),
            Err(MappingError::UnexpandableValueType { attribute, .. }) if attribute.attribute.to_string() == "shape"
        ));
    }

    #[test]
    fn each_refusal_reads_as_it_always_has() {
        let refused = |document: &str| read(document, Path::new("m.json5")).map(|_| ()).unwrap_err().to_string();

        assert_eq!(
            refused(&sensor(r#"{ id: { source: "{{ id }}" } }"#)),
            "Attribute `id` takes a name NGSI-LD reserves: every entity carries a member named `id` (ETSI GS CIM 009 v1.9.1 clause 4.5.1), so rename the attribute"
        );
        assert!(
            refused(&sensor(
                r#"{ t: { source: "{{ t }}", properties: { accuracy: { instances: [{ source: "{{ a }}" }] } } } }"#
            ))
            .starts_with("Attribute `t.accuracy` declares `instances`, which only a top-level attribute can")
        );
        assert_eq!(
            refused(&sensor(
                r#"{ owner: { type: "Relationship", source: "{{ o }}", target: { entity: "Person" }, valueType: "Text" } }"#
            )),
            "Attribute `owner` is a `Relationship`, which has no `valueType`; the type of its target is `objectType`, written from `target.entity`, so remove the `valueType`"
        );
        assert!(
            refused(&sensor(r#"{ location: { type: "GeoProperty", source: "{{ g }}", transformation: "float" } }"#))
                .starts_with(r#"Attribute `location` (GeoProperty, read from a `source`) cannot take `transformation: "float"`"#)
        );
        assert_eq!(refused("{ version: "), "Failed to parse the mapping document at 'm.json5'");
    }

    #[test]
    fn every_key_without_effect_is_a_finding_counted_under_its_code() {
        let (_, findings) = read(
            &sensor(r#"{ temperature: { source: "{{ t }}", transformaton: "float" }, location: { type: "GeoProperty", source: "{{ g }}", properties: { unitCode: { source: "MTR" } } } }"#),
            Path::new("m.json5"),
        )
        .unwrap();

        assert_eq!(
            findings
                .iter()
                .map(|finding| (finding.code(), finding.attribute().to_string(), finding.cause().clone()))
                .collect::<Vec<_>>(),
            [
                (
                    MappingCode::V4UnknownKey,
                    "temperature".to_owned(),
                    "`temperature` declares `transformaton`, which it does not read: correct the key or remove it".to_owned()
                ),
                (
                    MappingCode::V4KeyWithoutEffect,
                    "location".to_owned(),
                    "`location` declares a `unitCode`, which only a Property carries (ETSI GS CIM 009 v1.9.1 Table 5.2.5-1), so it is not written: remove it"
                        .to_owned()
                ),
            ]
        );
    }
}
