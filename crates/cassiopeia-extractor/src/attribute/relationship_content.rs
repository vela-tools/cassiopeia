use crate::attribute::resolution_context::ResolutionContext;
use cassiopeia_ir::{attribute_content::AttributeContent, instance_index::InstanceIndex, path_step::PathStep, relationship_path::RelationshipPath};
use cassiopeia_mapping::{
    document::{attribute_declaration::AttributeDeclaration, relationship_objects::RelationshipObjects, template_form::Compiled},
    instance_key::InstanceKey,
};
use cassiopeia_ngsi_ld::{
    entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri},
    value::types::Value,
};
use compact_str::CompactString;
use vec1::Vec1;

/// The value the relationship `declaration` writes of the `objects` its records gave it, in order: for
/// a `Relationship` the first object, as a top-level one keeps the object of its first record, or
/// every object when it declares several, and for a `ListRelationship` every object (ETSI GS CIM 009
/// v1.9.1 clauses 4.5.3 and 4.5.22, Table 5.2.6-1). `None` when the records gave none, and for a
/// declaration that is no relationship.
pub(crate) fn objects_value(declaration: &AttributeDeclaration<Compiled>, objects: &[NgsiLdUri]) -> Option<Value> {
    let text = |object: &NgsiLdUri| Value::String(CompactString::from(object.as_str()));
    match (declaration, objects) {
        (AttributeDeclaration::Relationship(relationship), objects) => match (relationship.object(), objects) {
            (RelationshipObjects::One(_) | RelationshipObjects::List(_), []) => None,
            (RelationshipObjects::One(_), [first, ..]) | (RelationshipObjects::List(_), [first]) => Some(text(first)),
            (RelationshipObjects::List(_), several) => Some(Value::Array(several.iter().map(text).collect())),
        },
        (AttributeDeclaration::ListRelationship(_), objects @ [_, ..]) => Some(Value::Array(objects.iter().map(text).collect())),
        (
            AttributeDeclaration::ListRelationship(_)
            | AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_),
            _,
        ) => None,
    }
}

/// The content the relationship `declaration`, the one at `instance` among the declarations of the
/// top-level attribute `name` when it declares several, gives the attribute for the record `ctx`
/// reads: the objects its instance of the dataset the record names holds, or `None` when the
/// record gave it no object.
///
/// A declaration keyed by the `datasetId` each record renders gives one instance per dataset its
/// records named, and the expander minted the objects of each under the dataset its record named
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.5), so the record's own dataset reads them back. A record whose
/// `datasetId` names no dataset has its objects minted under the attribute, as has any declaration
/// not keyed, which can only be an instance of an attribute another of whose declarations is keyed:
/// under the position it holds among them, or under the attribute alone when it is the only one.
pub(crate) fn relationship_content(
    ctx: &ResolutionContext,
    name: &NameBuf,
    instance: Option<InstanceIndex>,
    declaration: &AttributeDeclaration<Compiled>,
) -> Option<AttributeContent> {
    let objects = match InstanceKey::named_by(declaration, ctx.resolver, ctx.input) {
        Some(InstanceKey::Instance(dataset)) => {
            // The path owns the name, which is only borrowed from the mapping's declaration.
            let step = match instance {
                None => PathStep::new(name.clone()),
                Some(index) => PathStep::of_instance(name.clone(), index),
            };
            ctx.relationships
                .nested()
                .as_ref()?
                .get(&RelationshipPath::from_steps(Vec1::new(step.in_dataset(dataset))))?
        }
        Some(InstanceKey::Unwritable) | None => match instance {
            None => ctx.relationships.top_level().get(name)?,
            Some(index) => ctx.relationships.instances().as_ref()?.get(name)?.get(&index)?,
        },
    };
    objects_value(declaration, objects).map(AttributeContent::Value)
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute::{
            relationship_content::{objects_value, relationship_content},
            resolution_context::ResolutionContext,
        },
        dropped_attributes::DroppedAttributes,
    };
    use cassiopeia_ir::{
        attribute_content::AttributeContent,
        entity_relationships::EntityRelationships,
        instance_index::InstanceIndex,
        path_step::PathStep,
        relationship_key::RelationshipKey,
        relationship_path::RelationshipPath,
    };
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        template::{input_reading::InputReading, runner::TemplateRunner, template_input::TemplateInput},
    };
    use cassiopeia_mapping_v5::read::compile;
    use cassiopeia_ngsi_ld::{
        entity::{dataset_reference::DatasetReference, name::NameBuf, ngsi_ld_uri::NgsiLdUri},
        value::types::Value,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{path::Path, sync::Arc};
    use vec1::vec1;

    /// The entity every relationship of these tests belongs to.
    fn entity() -> NgsiLdUri {
        "urn:ngsi-ld:Station:S1".parse().unwrap()
    }

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    fn uri(value: &str) -> NgsiLdUri {
        value.parse().unwrap()
    }

    fn text(value: &str) -> Value {
        Value::String(value.into())
    }

    /// The entity template of a v5 document declaring `attributes`, a JSON5 object's members.
    fn template(attributes: &str, runner: &mut TemplateRunner) -> Arc<CompiledEntityTemplate> {
        let document = format!(r#"{{ version: "v5", entities: {{ s: {{ id: "urn:ngsi-ld:T:{{{{ id }}}}", type: "T", {attributes} }} }} }}"#);
        let (mapping, _) = compile(&document, Path::new("m.json5"), runner).unwrap();
        Arc::clone(&mapping.entities()[0])
    }

    const KEYED: &str = r#"link: { type: "Relationship", object: "urn:ngsi-ld:D:{{ d }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" },
        links: { type: "ListRelationship", objectList: ["urn:ngsi-ld:D:{{ d }}"], datasetId: "{{ dataset }}", observedAt: "{{ time }}" },
        several: { type: "Relationship", object: ["urn:ngsi-ld:D:{{ d }}", "urn:ngsi-ld:D:{{ e }}"], datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" }"#;

    /// The path of the instance of `attribute` the dataset `dataset` names.
    fn in_dataset(attribute: &str, dataset: &str) -> RelationshipPath {
        RelationshipPath::from_steps(vec1![PathStep::new(name(attribute)).in_dataset(DatasetReference::read(dataset).unwrap())])
    }

    /// What the declaration of `attribute` of the document `attributes` gives for `record`, read
    /// with the objects `minted`.
    fn content(attributes: &str, attribute: &str, record: &JsonValue, minted: Vec<(RelationshipKey, Vec<NgsiLdUri>)>) -> Option<AttributeContent> {
        let mut runner = TemplateRunner::new();
        let template = template(attributes, &mut runner);
        let resolver = runner.resolver();
        let (relationships, dropped, variables) = (
            minted.into_iter().collect::<EntityRelationships>(),
            DroppedAttributes::new(),
            InputReading::none(),
        );
        let entity = entity();
        let ctx = ResolutionContext::new(TemplateInput::new(record, &variables), &resolver, &relationships, &dropped, &entity, None, None);
        let (attribute, instances) = template.attributes().get_key_value(attribute).unwrap();

        relationship_content(&ctx, attribute, None, instances.first())
    }

    #[test]
    fn a_relationship_writes_its_first_object_and_a_list_relationship_every_object() {
        let mut runner = TemplateRunner::new();
        let template = template(KEYED, &mut runner);
        let declaration = |attribute: &str| template.attributes().get(attribute).unwrap().first();
        let objects = [uri("urn:ngsi-ld:D:1"), uri("urn:ngsi-ld:D:2")];

        assert_eq!(objects_value(declaration("link"), &objects), Some(text("urn:ngsi-ld:D:1")));
        assert_eq!(
            objects_value(declaration("links"), &objects),
            Some(Value::Array(vec![text("urn:ngsi-ld:D:1"), text("urn:ngsi-ld:D:2")]))
        );
        assert_eq!(
            objects_value(declaration("several"), &objects),
            Some(Value::Array(vec![text("urn:ngsi-ld:D:1"), text("urn:ngsi-ld:D:2")]))
        );
        assert_eq!(objects_value(declaration("several"), &objects[..1]), Some(text("urn:ngsi-ld:D:1")));
        for attribute in ["link", "links", "several"] {
            assert_eq!(objects_value(declaration(attribute), &[]), None, "{attribute}");
        }
    }

    #[test]
    fn a_keyed_relationship_reads_the_objects_minted_under_the_dataset_its_record_names() {
        let minted = vec![
            (
                RelationshipKey::Path(in_dataset("link", "urn:ngsi-ld:Dataset:ecmwf")),
                vec![uri("urn:ngsi-ld:D:1")],
            ),
            (
                RelationshipKey::Path(in_dataset("link", "urn:ngsi-ld:Dataset:gfs")),
                vec![uri("urn:ngsi-ld:D:2")],
            ),
        ];

        assert_eq!(
            content(KEYED, "link", &json!({ "model": "gfs" }), minted.clone()),
            Some(AttributeContent::Value(text("urn:ngsi-ld:D:2")))
        );
        assert_eq!(content(KEYED, "link", &json!({ "model": "icon" }), minted), None);
    }

    #[test]
    fn a_keyed_list_relationship_reads_every_object_minted_under_its_dataset_and_nothing_under_a_dataset_none_was_minted_for() {
        let minted = vec![(
            RelationshipKey::Path(in_dataset("links", "urn:ngsi-ld:Dataset:a")),
            vec![uri("urn:ngsi-ld:D:1"), uri("urn:ngsi-ld:D:1"), uri("urn:ngsi-ld:D:2")],
        )];

        assert_eq!(
            content(KEYED, "links", &json!({ "dataset": "urn:ngsi-ld:Dataset:a" }), minted.clone()),
            Some(AttributeContent::Value(Value::Array(vec![
                text("urn:ngsi-ld:D:1"),
                text("urn:ngsi-ld:D:1"),
                text("urn:ngsi-ld:D:2")
            ])))
        );
        assert_eq!(content(KEYED, "links", &json!({ "dataset": "@none" }), minted), None);
    }

    #[test]
    fn a_keyed_relationship_whose_dataset_id_names_no_dataset_reads_the_objects_minted_under_its_attribute() {
        let minted = vec![
            (
                RelationshipKey::Path(in_dataset("links", "urn:ngsi-ld:Dataset:a")),
                vec![uri("urn:ngsi-ld:D:1")],
            ),
            (RelationshipKey::Path(RelationshipPath::flat(name("links"))), vec![uri("urn:ngsi-ld:D:2")]),
        ];

        assert_eq!(
            content(KEYED, "links", &json!({ "dataset": "gfs model" }), minted),
            Some(AttributeContent::Value(Value::Array(vec![text("urn:ngsi-ld:D:2")])))
        );
    }

    #[test]
    fn an_instance_beside_a_keyed_one_reads_the_objects_minted_under_its_position() {
        let mut runner = TemplateRunner::new();
        let template = template(
            r#"link: [
                { type: "Relationship", object: "urn:ngsi-ld:D:{{ d }}", datasetId: "urn:ngsi-ld:Dataset:gfs" },
                { type: "Relationship", object: "urn:ngsi-ld:D:{{ d }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ time }}" },
            ]"#,
            &mut runner,
        );
        let resolver = runner.resolver();
        let minted: EntityRelationships = [
            (
                RelationshipKey::Instance {
                    attribute: name("link"),
                    index: InstanceIndex::from(0),
                },
                vec![uri("urn:ngsi-ld:D:1")],
            ),
            (
                RelationshipKey::Path(RelationshipPath::from_steps(vec1![
                    PathStep::of_instance(name("link"), InstanceIndex::from(1)).in_dataset(DatasetReference::read("urn:ngsi-ld:Dataset:ecmwf").unwrap())
                ])),
                vec![uri("urn:ngsi-ld:D:2")],
            ),
        ]
        .into_iter()
        .collect();
        let (record, variables, dropped) = (json!({ "model": "ecmwf" }), InputReading::none(), DroppedAttributes::new());
        let entity = entity();
        let ctx = ResolutionContext::new(TemplateInput::new(&record, &variables), &resolver, &minted, &dropped, &entity, None, None);
        let (link, instances) = template.attributes().get_key_value("link").unwrap();

        let read = |index: usize| relationship_content(&ctx, link, Some(InstanceIndex::from(index)), &instances.declarations()[index]);

        assert_eq!(read(0), Some(AttributeContent::Value(text("urn:ngsi-ld:D:1"))));
        assert_eq!(read(1), Some(AttributeContent::Value(text("urn:ngsi-ld:D:2"))));
    }
}
