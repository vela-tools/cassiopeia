use crate::attribute::resolution_context::ResolutionContext;
use cassiopeia_ir::instance_name::InstanceName;
use cassiopeia_mapping::{
    document::{attribute_declaration::AttributeDeclaration, template_form::Compiled},
    each_items::each_items,
    instance_key::InstanceKey,
    template::item_position::ItemPosition,
};
use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf};
use serde_json::Value as JsonValue;

/// The separator of the URIs the `datasetId` query parameter of the NGSI-LD API lists (ETSI GS CIM
/// 009 v1.9.1 clauses 6.4.3.2, 6.5.3.1 and 6.18.3.2).
const DATASET_ID_SEPARATOR: char = ',';

/// One instance the declarations of an attribute give against one record: the declaration, at its
/// position among them, and the item of its `each` the instance is rendered for, if it has one.
pub(crate) struct DeclaredInstance<'d> {
    /// The position of the declaration among the attribute's declarations.
    pub(crate) index: usize,
    /// The declaration.
    pub(crate) declaration: &'d AttributeDeclaration<Compiled>,
    /// The item, for a declaration with `each`.
    pub(crate) item: Option<DeclaredItem>,
}

/// The item of a declaration's `each` one instance is rendered for.
pub(crate) struct DeclaredItem {
    /// Where the item stands among the items, which names a template failure that costs its
    /// instance.
    pub(crate) position: ItemPosition,
    /// The item, bound as `item` to every template of the declaration but its `each`.
    pub(crate) value: JsonValue,
    /// The instance the item's `datasetId` names.
    pub(crate) key: InstanceKey,
}

/// The instances the declarations of the attribute `name` give against the record `ctx` reads, in
/// order: one for each declaration the context selects, or, for a declaration with `each`, one for
/// each item whose instance it admits, in the order of the items (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.5).
///
/// An `each` that fails to render gives no instance, and the failure is recorded under the attribute,
/// so the attribute's other declarations are still resolved. An item whose `datasetId` holds a comma
/// gives no instance either: no consumer could select it by its `datasetId`, so it is recorded as
/// dropped.
pub(crate) fn declared_instances<'d>(ctx: &ResolutionContext, name: &NameBuf, declarations: &'d [AttributeDeclaration<Compiled>]) -> Vec<DeclaredInstance<'d>> {
    let mut instances = Vec::with_capacity(declarations.len());
    for (index, declaration) in declarations.iter().enumerate() {
        if !ctx.instances.selects(index) {
            continue;
        }
        let Some(items) = declaration.each() else {
            instances.push(DeclaredInstance {
                index,
                declaration,
                item: None,
            });
            continue;
        };
        let items = match each_items(ctx.resolver, items, ctx.input) {
            Ok(items) => items,
            Err(error) => {
                // The key owns the name, which is only borrowed from the mapping's declaration.
                ctx.dropped.templates.record(&ctx.sited(InstanceName::of_each(name.clone())), ctx.entity, error);
                continue;
            }
        };
        for (position, value) in items {
            let Some(key) = InstanceKey::named_by(declaration, ctx.resolver, ctx.input.with_item(&value)) else {
                continue;
            };
            if !ctx.instances.admits(index, key.dataset()) || is_unselectable(ctx, name, key.dataset()) {
                continue;
            }
            instances.push(DeclaredInstance {
                index,
                declaration,
                item: Some(DeclaredItem { position, value, key }),
            });
        }
    }
    instances
}

/// Whether the instance of the declaration `name` that names `dataset` is one no consumer could
/// select, since its `datasetId` holds the comma the `datasetId` query parameter separates URIs
/// with, which is then recorded as dropped.
pub(crate) fn is_unselectable(ctx: &ResolutionContext, name: &NameBuf, dataset: Option<&DatasetReference>) -> bool {
    match dataset {
        Some(dataset) if dataset.as_str().contains(DATASET_ID_SEPARATOR) => {
            ctx.dropped.comma_dataset_ids.record(ctx.path_of(name), dataset.as_str());
            true
        }
        Some(_) | None => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::{
        declared_instances::declared_instances,
        resolution_fixture::{Resolution, name},
    };
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_ir::instance_name::{InstanceName, InstancePart};
    use cassiopeia_mapping::{instance_key::InstanceKey, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The count of each vehicle type, one instance per item of `types`.
    const PER_TYPE: &str = r#"[{ value: "{{ total }}" }, { each: "{{ types }}", value: "{{ item.n }}", datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}" }]"#;

    /// The position of an item, the item, and the instance it names.
    type Listed = (ItemPosition, JsonValue, InstanceKey);

    /// The declaration, the position of the item and the instance it names of each instance the
    /// attribute of `resolution` gives.
    fn listed(resolution: &Resolution) -> Vec<(usize, Option<Listed>)> {
        declared_instances(&resolution.context(), &name("value"), resolution.declarations())
            .into_iter()
            .map(|instance| (instance.index, instance.item.map(|item| (item.position, item.value, item.key))))
            .collect()
    }

    /// The instance the dataset `urn:ngsi-ld:Dataset:` followed by `name` names.
    fn dataset(name: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::read(&format!("urn:ngsi-ld:Dataset:{name}")).unwrap())
    }

    #[test]
    fn a_declaration_without_each_gives_one_instance_and_one_with_each_one_per_item_naming_its_dataset() {
        let resolution = Resolution::v5(PER_TYPE, json!({ "total": 7, "types": [{ "t": "bike" }, null, { "t": "ebike" }] }));

        assert_eq!(
            listed(&resolution),
            [
                (0, None),
                (1, Some((ItemPosition::of_index(0), json!({ "t": "bike" }), dataset("bike")))),
                (1, Some((ItemPosition::of_index(2), json!({ "t": "ebike" }), dataset("ebike")))),
            ]
        );
    }

    #[test]
    fn an_each_that_fails_to_render_gives_no_instance_and_is_recorded_under_the_attribute_s_each() {
        let resolution = Resolution::v5(
            r#"[{ value: "{{ total }}" }, { each: "{{ e | split(pat=',') }}", value: "{{ item }}", datasetId: "urn:ngsi-ld:Dataset:{{ item }}" }]"#,
            json!({ "total": 7, "e": 7 }),
        );

        assert_eq!(listed(&resolution), [(0, None)]);
        let failed: Vec<InstanceName> = BatchSink::from(resolution.dropped.templates)
            .into_entries()
            .map(|(unresolved, _)| unresolved.declaration.into_declaration())
            .collect();
        assert_eq!(failed.iter().map(InstanceName::part).collect::<Vec<_>>(), [InstancePart::EachItems]);
    }

    #[test]
    fn an_item_whose_dataset_id_holds_a_comma_gives_no_instance_and_is_recorded() {
        let resolution = Resolution::v5(PER_TYPE, json!({ "total": 7, "types": [{ "t": "a,b" }, { "t": "c" }] }));

        assert_eq!(
            listed(&resolution),
            [(0, None), (1, Some((ItemPosition::of_index(1), json!({ "t": "c" }), dataset("c"))))]
        );
        let dropped: Vec<(String, String)> = BatchSink::from(resolution.dropped.comma_dataset_ids)
            .into_entries()
            .map(|(attribute, record)| (attribute.to_string(), record.example.to_string()))
            .collect();
        assert_eq!(dropped, [("value".to_owned(), "urn:ngsi-ld:Dataset:a,b".to_owned())]);
    }
}
