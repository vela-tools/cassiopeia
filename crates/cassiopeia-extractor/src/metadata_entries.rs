//! What an attribute's metadata holds, flattened for assertions: each qualifier it carries, by the
//! member it is, then each sub-attribute, by name.

use cassiopeia_ir::attribute_metadata::AttributeMetadata;
use cassiopeia_ngsi_ld::{entity::attribute_qualifier::AttributeQualifier, value::types::Value};
use serde_json::Value as JsonValue;

/// The qualifiers `metadata` carries, each with the member it is, in the order a writer emits them.
fn qualifiers(metadata: &AttributeMetadata) -> impl Iterator<Item = (AttributeQualifier, &Value)> {
    let qualifiers = metadata.qualifiers();
    [
        (AttributeQualifier::DatasetId, qualifiers.dataset_id()),
        (AttributeQualifier::ObservedAt, qualifiers.observed_at()),
        (AttributeQualifier::ExpiresAt, qualifiers.expires_at()),
        (AttributeQualifier::UnitCode, qualifiers.unit_code()),
    ]
    .into_iter()
    .filter_map(|(qualifier, value)| value.as_ref().map(|value| (qualifier, value)))
}

/// The name of every qualifier `metadata` carries, then of every sub-attribute.
pub(crate) fn entry_names(metadata: &AttributeMetadata) -> Vec<String> {
    qualifiers(metadata)
        .map(|(qualifier, _)| qualifier.to_string())
        .chain(metadata.sub_attributes().keys().map(ToString::to_string))
        .collect()
}

/// Every qualifier `metadata` carries, then every sub-attribute with a plain value, by name, as
/// JSON.
pub(crate) fn entries(metadata: &AttributeMetadata) -> Vec<(String, JsonValue)> {
    qualifiers(metadata)
        .map(|(qualifier, value)| (qualifier.to_string(), serde_json::to_value(value).unwrap()))
        .chain(
            metadata
                .sub_attributes()
                .iter()
                .filter_map(|(key, sub)| sub.value().as_value().map(|value| (key.to_string(), serde_json::to_value(value).unwrap()))),
        )
        .collect()
}
