use crate::{
    attribute_reader::Partition,
    reader::Reader,
    template_text::{TemplateRole, template, uri_template},
};
use cassiopeia_mapping::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    document::{
        dataset_id_declaration::DatasetIdDeclaration,
        item_source::ItemSource,
        qualifiers::{QualifierDeclaration, Qualifiers},
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
    },
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, value_type::ValueType};

/// The members of a declaration read besides its value member.
pub(crate) struct ReadMembers {
    /// The `datasetId`, `observedAt` and `expiresAt`.
    pub(crate) qualifiers: Qualifiers<Written>,
    /// The `valueType`.
    pub(crate) value_type: Option<ValueType>,
    /// The `unitCode` of a `Property`.
    pub(crate) unit_code: Option<QualifierDeclaration<Written>>,
}

/// Reads the qualifiers, `valueType` and `unitCode` the declaration at `path` declares, taking them
/// out of `partition`: the members every type, or its own type, takes besides its value member.
///
/// A `datasetId` is a URI template, or `@none` for the default instance (clause 4.5.5.1), and the
/// `datasetId` of a declaration with `each` a URI template reading `item`, which tells the instance
/// of each item apart (clause 4.5.5); `observedAt`, `expiresAt` and `unitCode` are templates, read
/// as text and judged where they are written.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a member
/// that is no text, a `datasetId` that can never render a URI, the `datasetId` of a declaration with
/// `each` that renders no item's, and a `valueType` that is none.
pub(crate) fn read_members(reader: &Reader<'_>, path: &DeclarationPath, partition: &mut Partition) -> Result<ReadMembers> {
    let dataset_id = match partition.each.take() {
        Some(items) => Some(each_dataset_id(reader, path, partition, items)?),
        None => partition
            .take("datasetId")
            .map(|value| {
                let member_path = path.key("datasetId");
                let text = reader.text(&member_path, value)?;
                if text == DatasetReference::DEFAULT_INSTANCE {
                    Ok(DatasetIdDeclaration::DefaultInstance)
                } else {
                    uri_template(reader, &member_path, text, TemplateRole::Member).map(DatasetIdDeclaration::Uri)
                }
            })
            .transpose()?,
    };
    let observed_at = text_member(reader, path, partition, "observedAt")?;
    let expires_at = text_member(reader, path, partition, "expiresAt")?;
    let unit_code = text_member(reader, path, partition, "unitCode")?;
    let value_type = partition
        .take("valueType")
        .map(|value| {
            let member_path = path.key("valueType");
            let text = reader.text(&member_path, value)?;
            ValueType::new(text).map_err(|source| reader.refuse(&member_path, RefusalReason::ValueType(source)))
        })
        .transpose()?;
    Ok(ReadMembers {
        qualifiers: Qualifiers::new(dataset_id, observed_at, expires_at),
        value_type,
        unit_code,
    })
}

/// The `datasetId` of the declaration at `path`, whose `each` gives its items from `items`: a URI
/// template that reads `item`, since it is the only member that tells the instance of one item from
/// another's (ETSI GS CIM 009 v1.9.1 clause 4.5.5). One that is missing, `@none`, literal, or reads
/// no `item` would name one instance for every item, so it is refused, naming the declaration.
fn each_dataset_id(reader: &Reader<'_>, path: &DeclarationPath, partition: &mut Partition, items: TemplateSource) -> Result<DatasetIdDeclaration<Written>> {
    let refused = || reader.refuse(path, RefusalReason::EachWithoutItemDatasetId);
    let value = partition.take("datasetId").ok_or_else(refused)?;
    let member_path = path.key("datasetId");
    let text = reader.text(&member_path, value)?;
    if text == DatasetReference::DEFAULT_INSTANCE {
        return Err(refused());
    }
    let dataset_id = uri_template(reader, &member_path, text, TemplateRole::Member)?;
    if dataset_id.binding_reads().item().is_empty() {
        return Err(refused());
    }
    Ok(DatasetIdDeclaration::Each {
        items: ItemSource::Template(items),
        dataset_id,
    })
}

/// The member `key` of the declaration at `path`, a template read as text.
fn text_member(reader: &Reader<'_>, path: &DeclarationPath, partition: &mut Partition, key: &str) -> Result<Option<QualifierDeclaration<Written>>> {
    partition
        .take(key)
        .map(|value| {
            let member_path = path.key(key);
            let text = reader.text(&member_path, value)?;
            let source = template(reader, &member_path, text, TemplateRole::Member)?;
            Ok(QualifierDeclaration::new(
                ValueDeclaration::Structured(StructuredValue::Template(source)),
                PropertyConversion::One(ValueReading::Text),
            ))
        })
        .transpose()
}
