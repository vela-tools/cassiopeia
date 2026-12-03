use crate::entity_losses::EntityLosses;
use cassiopeia_ir::sited_ref::SitedRef;
use cassiopeia_mapping::document::{attribute_declaration::AttributeDeclaration, dataset_id_declaration::DatasetIdDeclaration, template_form::Compiled};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttribute, attribute_path::AttributePath, dataset_id::DatasetId, dataset_reference::DatasetReference};

/// Whether the instances `declarations` declare render their `datasetId`s from URI templates, for
/// each record or for each item of an `each`, or name the default instance by `@none`, as mapping
/// format v5 declares them: such instances may resolve to one dataset in one record, and only the
/// first of them is written.
///
/// A mapping format v4 `datasetId` is read as text, and its instances are written as v4 writes
/// them, so they are never compared.
pub(crate) fn renders_datasets(declarations: &[AttributeDeclaration<Compiled>]) -> bool {
    declarations.iter().any(|declaration| {
        matches!(
            declaration.qualifiers().dataset_id(),
            Some(DatasetIdDeclaration::Uri(_) | DatasetIdDeclaration::Each { .. } | DatasetIdDeclaration::DefaultInstance)
        )
    })
}

/// The instances of the multi-attribute `attribute` builds the path of, with distinct `datasetId`s,
/// in order: an instance whose `datasetId` an earlier one already resolved to, or which is the
/// default instance beside an earlier default instance, is dropped and recorded under that path
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.5). The path is built only for a duplicate.
pub(crate) fn distinct_instances(attribute: &dyn Fn() -> AttributePath, instances: Vec<NgsiLdAttribute>, losses: EntityLosses<'_>) -> Vec<NgsiLdAttribute> {
    let mut seen: Vec<Option<DatasetId>> = Vec::with_capacity(instances.len());
    instances
        .into_iter()
        .filter(|instance| {
            let dataset = instance.dataset_id();
            if seen.iter().any(|earlier| earlier.as_ref() == dataset) {
                losses.sinks.duplicate_dataset_ids.record(
                    SitedRef::new(losses.site, &attribute()),
                    dataset.map_or(DatasetReference::DEFAULT_INSTANCE, DatasetId::as_str),
                );
                return false;
            }
            // The instance keeps its own `datasetId`; the list only remembers which were met.
            seen.push(dataset.cloned());
            true
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{distinct_instances::distinct_instances, qualifier_losses::QualifierLosses};
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_ngsi_ld::{
        entity::{
            attribute::{NgsiLdAttribute, property::NgsiLdProperty},
            attribute_path::AttributePath,
            dataset_id::DatasetId,
            name::NameBuf,
        },
        value::types::Value,
    };
    use pretty_assertions::assert_eq;

    fn instance(value: bool, dataset: Option<&str>) -> NgsiLdAttribute {
        let mut property = NgsiLdProperty::new(Value::Boolean(value));
        property.dataset_id = dataset.map(|dataset| DatasetId::new(dataset).unwrap());
        NgsiLdAttribute::Property(property)
    }

    #[test]
    fn a_later_instance_of_a_dataset_already_met_or_a_second_default_instance_is_dropped() {
        let losses = QualifierLosses::new();
        let kept = distinct_instances(
            &|| AttributePath::top_level(NameBuf::new("reading").unwrap()),
            vec![
                instance(true, Some("urn:ngsi-ld:D:a")),
                instance(false, None),
                instance(false, Some("urn:ngsi-ld:D:a")),
                instance(true, None),
                instance(true, Some("urn:ngsi-ld:D:b")),
            ],
            losses.of_entity(None),
        );

        assert_eq!(
            kept,
            vec![
                instance(true, Some("urn:ngsi-ld:D:a")),
                instance(false, None),
                instance(true, Some("urn:ngsi-ld:D:b"))
            ]
        );
        let recorded = BatchSink::from(losses.duplicate_dataset_ids).into_entries().collect::<Vec<_>>();
        assert_eq!(recorded[0].1.example.as_ref(), "urn:ngsi-ld:D:a");
    }
}
