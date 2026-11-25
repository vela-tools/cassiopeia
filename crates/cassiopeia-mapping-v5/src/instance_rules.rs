use crate::reader::Reader;
use cassiopeia_mapping::{
    document::{attribute_declaration::AttributeDeclaration, dataset_id_declaration::DatasetIdDeclaration, template_form::Written},
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::uri::uri_template::UriForm,
};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;

/// Checks the instances of the multi-attribute at `path` (ETSI GS CIM 009 v1.9.1 clause 4.5.5):
/// every instance is of one type, at most one is the default instance by declaration, without
/// `datasetId` or with `@none`, and no two declare one literal `datasetId`.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) naming the
/// rule the instances break.
pub(crate) fn check_instances(reader: &Reader<'_>, path: &DeclarationPath, instances: &[AttributeDeclaration<Written>]) -> Result<()> {
    let Some(first) = instances.first() else {
        return Ok(());
    };
    if let Some(other) = instances.iter().find(|instance| instance.kind() != first.kind()) {
        return Err(reader.refuse(
            path,
            RefusalReason::MixedInstanceTypes {
                first: first.kind(),
                other: other.kind(),
            },
        ));
    }
    let defaults = instances
        .iter()
        .filter(|instance| matches!(instance.qualifiers().dataset_id(), None | Some(DatasetIdDeclaration::DefaultInstance)))
        .count();
    if defaults > 1 {
        return Err(reader.refuse(path, RefusalReason::SeveralDefaultInstances));
    }
    let mut literals: Vec<&NgsiLdUri> = Vec::with_capacity(instances.len());
    for instance in instances {
        let Some(DatasetIdDeclaration::Uri(template)) = instance.qualifiers().dataset_id() else {
            continue;
        };
        let UriForm::Literal(dataset_id) = template.form() else {
            continue;
        };
        if literals.contains(&dataset_id) {
            return Err(reader.refuse(
                path,
                RefusalReason::RepeatedDatasetId {
                    dataset_id: dataset_id.as_str().into(),
                },
            ));
        }
        literals.push(dataset_id);
    }
    Ok(())
}
