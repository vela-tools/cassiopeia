use crate::one_or_more::one_or_more;
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
use serde_json::Value as JsonValue;

/// The text of an entity's `type` or a relationship's `objectType`: one type written as itself, and
/// several as an array, each exactly as declared (ETSI GS CIM 009 v1.9.1 clauses 4.5.1 and 4.16).
pub(crate) fn print_types(types: &EntityTypes) -> JsonValue {
    one_or_more(types.types().iter().map(|type_name| JsonValue::String(type_name.as_str().to_owned())).collect())
}
