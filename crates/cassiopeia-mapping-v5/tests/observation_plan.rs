//! Which declarations of a mapping format v5 document are keyed by the `datasetId` each record
//! renders, and the instance each record names for them.

#[cfg(test)]
mod tests {
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        dataset_keyed_declaration::{DatasetKeyedDeclaration, DatasetKeyedIndex, KeyedTime},
        instance_key::InstanceKey,
        observation_slot::SlotIndex,
        observed_template::{ItemTemplateIndex, ObservedTemplateIndex},
        rendered_observations::{RenderedInstance, RenderedTime},
        template::{
            binding_reads::{ItemMember, NamespaceReads},
            input_reading::InputReading,
            runner::TemplateRunner,
            template_input::TemplateInput,
        },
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

        assert_eq!(
            plan.keyed(),
            [DatasetKeyedDeclaration::new(0, 0, KeyedTime::Record(ObservedTemplateIndex::new(0)))]
        );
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
                DatasetKeyedDeclaration::new(0, 0, KeyedTime::Record(ObservedTemplateIndex::new(0))),
                DatasetKeyedDeclaration::new(1, 0, KeyedTime::Record(ObservedTemplateIndex::new(0))),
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
        assert_eq!(
            plan.keyed(),
            [DatasetKeyedDeclaration::new(0, 1, KeyedTime::Record(ObservedTemplateIndex::new(1)))]
        );
    }

    /// The instance a record of `template` holding `record` names for its one keyed declaration.
    fn named(template: &CompiledEntityTemplate, runner: &TemplateRunner, record: &JsonValue) -> InstanceKey {
        let reading = InputReading::none();
        let observations = template.observe(&runner.resolver(), TemplateInput::new(record, &reading));
        let (times, instances, _) = observations.into_parts();
        assert_eq!(times.len(), 1);
        let [instance] = <[_; 1]>::try_from(instances).unwrap();
        assert_eq!(instance.keyed(), DatasetKeyedIndex::new(0));
        let (key, time) = instance.into_ranking();
        assert_eq!(time, RenderedTime::Record(ObservedTemplateIndex::new(0)));
        key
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
        let variables = InputReading::none();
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

    /// The count of a station: its total, observed at the record's time, and one instance per
    /// vehicle type, each observed at the time its item names.
    const COUNT: &str = r#"count: [
        { value: "{{ total }}", observedAt: "{{ time }}" },
        { each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}", observedAt: "{{ item.at }}" },
    ]"#;

    /// The instance `urn:ngsi-ld:Dataset:` followed by `name` names.
    fn dataset(name: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::Named(DatasetId::new(&format!("urn:ngsi-ld:Dataset:{name}")).unwrap()))
    }

    #[test]
    fn a_declaration_with_each_ranks_each_item_s_instance_by_the_time_its_own_observed_at_renders_for_the_item() {
        let mut runner = TemplateRunner::new();
        let template = template(COUNT, &mut runner);
        let plan = template.observation_plan();

        assert!(plan.is_temporal());
        assert_eq!(plan.templates().len(), 1);
        assert_eq!(plan.keyed(), [DatasetKeyedDeclaration::new(0, 1, KeyedTime::Item(ItemTemplateIndex::new(0)))]);
        assert_eq!(
            plan.item_template(ItemTemplateIndex::new(0)).map(|item| item.source().as_str()),
            Some("{{ item.at }}")
        );

        let record = json!({
            "total": 7,
            "time": "2026-11-26T10:00:00Z",
            "types": [{ "t": "bike", "at": "2026-11-26T09:00:00Z" }, { "t": "ebike" }, { "t": "bike", "at": "2026-11-26T08:00:00Z" }],
        });
        let reading = InputReading::none();
        let (times, instances, _) = template.observe(&runner.resolver(), TemplateInput::new(&record, &reading)).into_parts();

        assert_eq!(times.len(), 1);
        assert_eq!(
            instances.into_iter().map(RenderedInstance::into_ranking).collect::<Vec<_>>(),
            [
                (dataset("bike"), RenderedTime::Item(Some(json!("2026-11-26T09:00:00Z")))),
                (dataset("ebike"), RenderedTime::Item(Some(JsonValue::Null))),
                (dataset("bike"), RenderedTime::Item(Some(json!("2026-11-26T08:00:00Z")))),
            ]
        );
    }

    #[test]
    fn a_declaration_with_each_and_no_observed_at_follows_the_record_and_names_no_instance_to_rank() {
        let template = template(
            r#"count: { each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}", rate: { value: 1, observedAt: "{{ item.at }}" } }"#,
            &mut TemplateRunner::new(),
        );

        assert!(!template.observation_plan().is_temporal());
        assert_eq!(template.observation_plan().keyed(), []);
    }

    #[test]
    fn only_what_the_each_of_a_declaration_reads_of_the_entity_s_item_travels_with_its_records() {
        let document = r#"{ version: "v5", entities: { s: {
            each: "{{ stations }}",
            id: "urn:ngsi-ld:S:{{ item.id }}",
            type: "S",
            count: { each: "{{ item.counts }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}", kind: { type: "Relationship", object: "urn:ngsi-ld:K:{{ item.k }}" } },
        } } }"#;
        let (mapping, _) = compile(document, Path::new("m.json5"), &mut TemplateRunner::new()).unwrap();

        assert_eq!(
            mapping.entities()[0].binding_reads().item(),
            &NamespaceReads::Members([ItemMember::new("counts")].into_iter().collect())
        );
    }
}
