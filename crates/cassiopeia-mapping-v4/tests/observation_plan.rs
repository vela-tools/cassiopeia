#[cfg(test)]
mod tests {
    use cassiopeia_mapping::{
        error::MappingError,
        observation_plan::ObservationPlan,
        observation_slot::{AttributeSlots, SlotIndex},
        observed_template::ObservedTemplateIndex,
        template::{TemplateSource, input_reading::InputReading, runner::TemplateRunner, template_input::TemplateInput},
        template_site::TemplateSite,
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::path::Path;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    /// A mapping format v4 document of a `Sensor` declaring `attributes`.
    fn document(attributes: &str) -> String {
        format!(r#"{{ version: "v4", dataModel: "Sensor", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {attributes} }}"#)
    }

    /// The observation plan of the entity template a `Sensor` mapping declaring `attributes` compiles
    /// to, with the runner its templates were compiled into.
    fn compiled_plan(attributes: &str) -> Result<(ObservationPlan, TemplateRunner), MappingError> {
        let mut runner = TemplateRunner::new();
        let (mapping, _) = compile(&document(attributes), Path::new("sensor.json5"), &mut runner)?;
        let plan = mapping.entities()[0].observation_plan().clone();
        Ok((plan, runner))
    }

    fn plan(attributes: &str) -> (ObservationPlan, TemplateRunner) {
        compiled_plan(attributes).unwrap()
    }

    fn sources(plan: &ObservationPlan) -> Vec<String> {
        plan.templates().iter().map(|template| template.source().to_string()).collect()
    }

    #[test]
    fn a_template_shared_by_two_attributes_is_one_template_and_no_slot() {
        let (plan, _) = plan(
            r#"{
                reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ time }}" } } },
                status: { source: "{{ s }}", properties: { observedAt: { source: "{{ time }}" } } },
            }"#,
        );

        assert!(plan.is_temporal());
        assert_eq!(sources(&plan), ["{{ time }}"]);
        assert_eq!(plan.templates()[0].attributes(), [name("reading"), name("status")]);
        assert_eq!(plan.slot_templates(), &[]);
        assert_eq!(plan.slots_of(0), None);
    }

    #[test]
    fn two_distinct_templates_rank_their_attributes_in_a_slot_each_and_leave_the_rest_unranked() {
        let (plan, _) = plan(
            r#"{
                reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ read_time }}" } } },
                status: { source: "{{ s }}", properties: { observedAt: { source: "{{ status_time }}" } } },
                name: { source: "{{ name }}" },
            }"#,
        );

        assert_eq!(sources(&plan), ["{{ read_time }}", "{{ status_time }}"]);
        assert_eq!(plan.slot_templates(), &[ObservedTemplateIndex::new(0), ObservedTemplateIndex::new(1)]);
        assert_eq!(plan.slots_of(0), Some(&AttributeSlots::new(Some(SlotIndex::new(0)), Vec::new())));
        assert_eq!(plan.slots_of(1), Some(&AttributeSlots::new(Some(SlotIndex::new(1)), Vec::new())));
        assert_eq!(plan.slots_of(2), Some(&AttributeSlots::new(None, Vec::new())));
    }

    #[test]
    fn each_instance_is_ranked_by_its_own_template_or_else_the_attribute_s() {
        let (plan, _) = plan(
            r#"{
                forecast: {
                    properties: { observedAt: { source: "{{ tc }}" } },
                    instances: [
                        { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:a" }, observedAt: { source: "{{ ta }}" } } },
                        { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:b" }, observedAt: { source: "{{ tb }}" } } },
                        { source: "{{ c }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:c" } } },
                    ],
                },
            }"#,
        );

        // Each instance carries the attribute's `observedAt` unless it declares its own, so the shared
        // template is met where the first instance inheriting it reads it.
        assert_eq!(sources(&plan), ["{{ ta }}", "{{ tb }}", "{{ tc }}"]);
        assert_eq!(
            plan.slot_templates(),
            &[ObservedTemplateIndex::new(0), ObservedTemplateIndex::new(1), ObservedTemplateIndex::new(2)]
        );
        assert_eq!(
            plan.slots_of(0),
            Some(&AttributeSlots::new(
                None,
                vec![Some(SlotIndex::new(0)), Some(SlotIndex::new(1)), Some(SlotIndex::new(2))]
            ))
        );
    }

    #[test]
    fn an_observed_at_declared_only_on_an_instance_makes_the_mapping_temporal() {
        let (plan, _) = plan(r#"{ reading: { instances: [{ source: "{{ a }}", properties: { observedAt: { source: "{{ ta }}" } } }] } }"#);

        assert!(plan.is_temporal());
        assert_eq!(sources(&plan), ["{{ ta }}"]);
        assert_eq!(plan.templates()[0].attributes(), [name("reading")]);
    }

    #[test]
    fn an_observed_at_declared_only_on_a_sub_attribute_is_one_template_and_no_slot() {
        let (plan, _) =
            plan(r#"{ reading: { source: "{{ r }}", properties: { accuracy: { source: "{{ a }}", properties: { observedAt: { source: "{{ ta }}" } } } } } }"#);

        assert!(plan.is_temporal());
        assert_eq!(sources(&plan), ["{{ ta }}"]);
        assert_eq!(plan.slot_templates(), &[]);
    }

    #[test]
    fn a_mapping_without_observed_at_is_not_temporal() {
        let (plan, _) = plan(r#"{ reading: { source: "{{ r }}" } }"#);

        assert!(!plan.is_temporal());
        assert_eq!(plan.templates().len(), 0);
    }

    #[test]
    fn one_template_written_twice_is_one_template() {
        let (plan, _) = plan(
            r#"{
                reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ time }}" } } },
                status: { instances: [{ source: "{{ s }}", properties: { observedAt: { source: "{{ time }}" } } }] },
            }"#,
        );

        assert_eq!(sources(&plan), ["{{ time }}"]);
        assert_eq!(plan.templates()[0].source(), &TemplateSource::new("{{ time }}"));
    }

    #[test]
    fn every_template_renders_once_per_record_and_a_failing_one_leaves_the_others_rendered() {
        let (plan, runner) = plan(
            r#"{
                reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ read_time }}" } } },
                status: { source: "{{ s }}", properties: { observedAt: { source: "{{ status_time | trim }}" } } },
            }"#,
        );
        let record = json!({"read_time": "2026-03-01T11:00:00Z", "status_time": null});

        let rendered = plan.observe(&runner.resolver(), TemplateInput::new(&record, &InputReading::none()));

        assert_eq!(rendered.len(), 2);
        assert_eq!(rendered[0].as_ref().ok(), Some(&json!("2026-03-01T11:00:00Z")));
        assert!(matches!(&rendered[1], Err(error) if error.location.site == TemplateSite::ObservedAt));
    }

    #[test]
    fn an_uncompilable_template_is_refused_naming_the_document() {
        let Err(error) = compiled_plan(r#"{ reading: { source: "{{ r }}", properties: { observedAt: { source: "{{ ts | upper " } } } }"#) else {
            panic!("the `observedAt` template is refused");
        };

        assert!(error.to_string().contains("sensor.json5"), "{error}");
    }
}
