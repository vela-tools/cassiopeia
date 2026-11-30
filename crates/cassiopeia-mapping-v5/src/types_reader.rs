use crate::{reader::Reader, template_text::has_template_syntax};
use cassiopeia_mapping::{
    error::{MappingError, Result},
    refusal::{declaration_path::DeclarationPath, json_shape::JsonShape, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, type_name::TypeName};
use serde_json::Value as JsonValue;
use vec1::Vec1;

/// The types at `path`, an entity's `type` or a relationship's `objectType`: a type name or an IRI,
/// or an array of them, written exactly as declared (ETSI GS CIM 009 v1.9.1 clauses 4.5.1 and 4.16).
///
/// # Errors
/// Returns [`MappingError::Refused`] for a value that is no type, a template, a type an array names
/// twice, and an empty array.
pub(crate) fn read_types(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<EntityTypes> {
    let types = match value {
        JsonValue::Array(items) => {
            let mut types: Vec<TypeName> = Vec::with_capacity(items.len());
            for (index, item) in items.into_iter().enumerate() {
                let item_path = path.element(index);
                let type_name = read_type(reader, &item_path, item)?;
                if types.contains(&type_name) {
                    return Err(reader.refuse(&item_path, RefusalReason::RepeatedType { type_name }));
                }
                types.push(type_name);
            }
            types
        }
        single @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
            vec![read_type(reader, path, single)?]
        }
    };
    Vec1::try_from_vec(types)
        .map(EntityTypes::from)
        .map_err(|_| reader.refuse(path, RefusalReason::EmptyTypes))
}

/// The one type at `path`.
fn read_type(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<TypeName, MappingError> {
    let JsonValue::String(text) = value else {
        return Err(reader.refuse(
            path,
            RefusalReason::NotText {
                found: JsonShape::from(&value),
            },
        ));
    };
    if has_template_syntax(&text) {
        return Err(reader.refuse(path, RefusalReason::TemplatedType));
    }
    TypeName::new(&text).map_err(|source| reader.refuse(path, RefusalReason::InvalidType(source)))
}
