//! Which declarations of a mapping format v5 document are keyed by the `datasetId` each record
//! renders, and the instance each record names for them.

#[cfg(test)]
mod tests {
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex},
        instance_key::InstanceKey,
        observation_slot::SlotIndex,
        observed_template::ObservedTemplateIndex,
        template::{run_variables::RunVariables, runner::TemplateRunner, template_input::TemplateInput},
    };
    use cassiopeia_mapping_v5::read::compile;
    use cassiopeia_ngsi_ld::entity::{dataset_id::DatasetId, dataset_reference::DatasetReference};
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{path::Path, sync::Arc};

    /// The one entity template of a document declaring `attributes`, a JSON5 object's members,
    /// compiled against `runner`.
    fn template(attributes: &str, runner: &mut TemplateRunner) -> Arc<CompiledEntityTemplate> {
        let document = format!(r#"{{ version: "v5", entities: {{ s: {{ id: "urn:ngsi-ld:T:{{{{ id }}}}", type: "T", {attributes} }} }} }}"#);
        let (mapping, _) = compile(&document, Path::new("m.json5"), runner).unwrap();
        Arc::clone(&mapping.entities()[0])
    }

    /// A forecast whose `temperature` names its dataset by the model each record names.
    const FORECAST: &str = r#"temperature: { value: "{{ t }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" }"#;

    #[test]
    fn an_observed_property_whose_dataset_id_is_a_template_is_keyed_by_the_dataset_each_record_renders() {
        let template = template(FORECAST, &mut TemplateRunner::new());
        let plan = template.observation_plan();

        assert_eq!(plan.keyed(), [DatasetKeyedDeclaration::new(0, 0, ObservedTemplateIndex::new(0))]);
        assert_eq!(plan.keyed_index(0, 0), Some(DatasetKeyedIndex::new(0)));
        assert_eq!(plan.keyed_index(0, 1), None);
        assert_eq!(plan.slot_templates(), []);
    }

    #[test]
    fn a_literal_dataset_id_and_an_unobserved_declaration_are_not_keyed_whatever_their_type() {
        let template = template(
            r#"literal: { value: "{{ a }}", datasetId: "urn:ngsi-ld:Dataset:a", observedAt: "{{ time }}" },
            unobserved: { value: "{{ b }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}" },
            literalLink: { type: "Relationship", object: "urn:ngsi-ld:T:{{ c }}", datasetId: "urn:ngsi-ld:Dataset:a", observedAt: "{{ time }}" },
            unobservedLink: { type: "Relationship", object: "urn:ngsi-ld:T:{{ c }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}" },
            literalLinks: { type: "ListRelationship", objectList: ["urn:ngsi-ld:T:{{ c }}"], datasetId: "urn:ngsi-ld:Dataset:a", observedAt: "{{ time }}" },
            unobservedLinks: { type: "ListRelationship", objectList: ["urn:ngsi-ld:T:{{ c }}"], datasetId: "urn:ngsi-ld:Dataset:{{ model }}" }"#,
            &mut TemplateRunner::new(),
        );

        assert_eq!(template.observation_plan().keyed(), []);
    }

    #[test]
    fn an_observed_relationship_or_list_relationship_whose_dataset_id_is_a_template_is_keyed_as_a_property_is() {
        let template = template(
            r#"link: { type: "Relationship", object: "urn:ngsi-ld:T:{{ c }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" },
            links: { type: "ListRelationship", objectList: ["urn:ngsi-ld:T:{{ c }}"], datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" }"#,
            &mut TemplateRunner::new(),
        );
        let plan = template.observation_plan();

        assert_eq!(
            plan.keyed(),
            [
                DatasetKeyedDeclaration::new(0, 0, ObservedTemplateIndex::new(0)),
                DatasetKeyedDeclaration::new(1, 0, ObservedTemplateIndex::new(0)),
            ]
        );
        assert_eq!(plan.keyed_index(0, 0), Some(DatasetKeyedIndex::new(0)));
        assert_eq!(plan.keyed_index(1, 0), Some(DatasetKeyedIndex::new(1)));
        assert_eq!(plan.slot_templates(), []);
    }

    #[test]
    fn a_keyed_instance_takes_no_slot_beside_an_instance_ranked_by_its_declaration() {
        let template = template(
            r#"temperature: [
                { value: "{{ ecmwf }}", datasetId: "urn:ngsi-ld:Dataset:ecmwf", observedAt: "{{ ta }}" },
                { value: "{{ other }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ tb }}" },
            ]"#,
            &mut TemplateRunner::new(),
        );
        let plan = template.observation_plan();

        assert_eq!(plan.slot_templates(), [ObservedTemplateIndex::new(0)]);
        let slots = plan.slots_of(0).unwrap();
        assert_eq!((slots.instance(0), slots.instance(1)), (Some(SlotIndex::new(0)), None));
        assert_eq!(plan.keyed(), [DatasetKeyedDeclaration::new(0, 1, ObservedTemplateIndex::new(1))]);
    }

    /// The instance a record of `template` holding `record` names for its one keyed declaration.
    fn named(template: &CompiledEntityTemplate, runner: &TemplateRunner, record: &JsonValue) -> InstanceKey {
        let variables = RunVariables::none();
        let observations = template.observe(&runner.resolver(), TemplateInput::new(record, &variables));
        let (times, instances) = observations.into_parts();
        assert_eq!(times.len(), 1);
        let [instance] = <[_; 1]>::try_from(instances).unwrap();
        assert_eq!(
            (instance.keyed(), instance.observed_at()),
            (DatasetKeyedIndex::new(0), ObservedTemplateIndex::new(0))
        );
        instance.into_key()
    }

    #[test]
    fn each_record_names_the_instance_its_dataset_id_renders() {
        let mut runner = TemplateRunner::new();
        let template = template(FORECAST, &mut runner);

        assert_eq!(
            named(&template, &runner, &json!({ "model": "gfs", "time": "2026-03-01T11:00:00Z" })),
            InstanceKey::Instance(DatasetReference::Named(DatasetId::new("urn:ngsi-ld:Dataset:gfs").unwrap()))
        );
        assert_eq!(
            named(&template, &runner, &json!({ "time": "2026-03-01T11:00:00Z" })),
            InstanceKey::Instance(DatasetReference::Default)
        );
        assert_eq!(named(&template, &runner, &json!({ "model": { "name": "gfs" } })), InstanceKey::Unwritable);
    }

    #[test]
    fn a_dataset_id_rendered_whole_as_none_names_the_default_instance() {
        let mut runner = TemplateRunner::new();
        let template = template(
            r#"temperature: { value: "{{ t }}", datasetId: "{{ dataset }}", observedAt: "{{ time }}" }"#,
            &mut runner,
        );

        assert_eq!(
            named(&template, &runner, &json!({ "dataset": "@none" })),
            InstanceKey::Instance(DatasetReference::Default)
        );
        assert_eq!(named(&template, &runner, &json!({ "dataset": "gfs model" })), InstanceKey::Unwritable);
    }

    /// The instance a record holding `record` names for the declaration of the attribute `name` of
    /// `template`, declared once, read off the declaration itself.
    fn named_by(template: &CompiledEntityTemplate, runner: &TemplateRunner, name: &str, record: &JsonValue) -> Option<InstanceKey> {
        let variables = RunVariables::none();
        let declaration = template.attributes().get(name).unwrap().declarations().first().unwrap();
        InstanceKey::named_by(declaration, &runner.resolver(), TemplateInput::new(record, &variables))
    }

    #[test]
    fn a_keyed_declaration_names_the_instance_its_record_renders_as_the_ranking_reads_it() {
        let mut runner = TemplateRunner::new();
        let template = template(FORECAST, &mut runner);

        for record in [
            json!({ "model": "gfs" }),
            json!({ "time": "2026-03-01T11:00:00Z" }),
            json!({ "model": { "name": "gfs" } }),
        ] {
            assert_eq!(
                named_by(&template, &runner, "temperature", &record),
                Some(named(&template, &runner, &record)),
                "{record}"
            );
        }
    }

    #[test]
    fn a_declaration_that_is_not_keyed_names_no_instance() {
        let mut runner = TemplateRunner::new();
        let template = template(
            r#"literal: { value: "{{ a }}", datasetId: "urn:ngsi-ld:Dataset:a", observedAt: "{{ time }}" },
            unobserved: { value: "{{ b }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}" },
            link: { type: "Relationship", object: "urn:ngsi-ld:T:{{ c }}", datasetId: "urn:ngsi-ld:Dataset:a", observedAt: "{{ time }}" }"#,
            &mut runner,
        );
        let record = json!({ "model": "gfs", "time": "2026-03-01T11:00:00Z" });

        for name in ["literal", "unobserved", "link"] {
            assert_eq!(named_by(&template, &runner, name, &record), None, "{name}");
        }
    }

    #[test]
    fn a_keyed_relationship_names_the_instance_its_record_renders_as_a_keyed_property_does() {
        let mut runner = TemplateRunner::new();
        let template = template(
            r#"link: { type: "Relationship", object: "urn:ngsi-ld:T:{{ c }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" },
            links: { type: "ListRelationship", objectList: ["urn:ngsi-ld:T:{{ c }}"], datasetId: "{{ dataset }}", observedAt: "{{ time }}" }"#,
            &mut runner,
        );

        let gfs = InstanceKey::Instance(DatasetReference::Named(DatasetId::new("urn:ngsi-ld:Dataset:gfs").unwrap()));
        assert_eq!(named_by(&template, &runner, "link", &json!({ "model": "gfs" })), Some(gfs));
        assert_eq!(
            named_by(&template, &runner, "links", &json!({ "dataset": "@none" })),
            Some(InstanceKey::Instance(DatasetReference::Default))
        );
        assert_eq!(
            named_by(&template, &runner, "links", &json!({ "dataset": "gfs model" })),
            Some(InstanceKey::Unwritable)
        );
    }
}
