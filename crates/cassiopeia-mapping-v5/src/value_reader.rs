use crate::{
    reader::Reader,
    template_text::{TemplateRole, template},
};
use cassiopeia_mapping::{
    document::{member_name::MemberName, template_form::Written, value_declaration::ValueDeclaration},
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// Reads the value declaration at `path`: a template, a literal that keeps its JSON type, an object
/// whose members are value declarations, or an array of them. Text is a template, and text with no
/// template syntax renders as itself.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a `null`
/// literal, which NGSI-LD admits only to delete an attribute (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.0), and for a template reading a reserved name.
pub(crate) fn read_value(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue, scope: TemplateRole) -> Result<ValueDeclaration<Written>> {
    Ok(match value {
        JsonValue::Null => return Err(reader.refuse(path, RefusalReason::NullLiteral)),
        JsonValue::String(text) => ValueDeclaration::Template(template(reader, path, text, scope)?),
        literal @ (JsonValue::Bool(_) | JsonValue::Number(_)) => ValueDeclaration::Literal(literal),
        JsonValue::Object(members) => ValueDeclaration::Object(
            members
                .into_iter()
                .map(|(member, value)| {
                    let declaration = read_value(reader, &path.key(&member), value, scope)?;
                    Ok((MemberName::from(member), declaration))
                })
                .collect::<Result<IndexMap<MemberName, ValueDeclaration<Written>>>>()?,
        ),
        JsonValue::Array(items) => ValueDeclaration::Array(
            items
                .into_iter()
                .enumerate()
                .map(|(index, item)| read_value(reader, &path.element(index), item, scope))
                .collect::<Result<Vec<ValueDeclaration<Written>>>>()?,
        ),
    })
}
