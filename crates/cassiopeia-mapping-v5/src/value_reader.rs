use crate::{
    reader::Reader,
    template_text::{TemplateRole, template},
};
use cassiopeia_mapping::{
    document::{member_name::MemberName, structured_value::StructuredValue, template_form::Written, value_declaration::ValueDeclaration},
    error::Result,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// What a literal empty object or array is where a value declaration stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmptyLiteral {
    /// Nothing, which no record changes, so it is refused: the value of a `Property`, a
    /// `GeoProperty` or a `ListProperty`, and any member or item of it, gives no value when it is an
    /// empty object or array, as one read from a record gives none.
    Refused,
    /// The empty object or array itself, which a `JsonProperty` keeps as built, since its payload is
    /// never interpreted (ETSI GS CIM 009 v1.9.1 clause 4.5.24.2).
    Kept,
}

/// Reads the value declaration at `path`: a template, a literal that keeps its JSON type, an object
/// whose members are value declarations, or an array of them. Text is a template, and text with no
/// template syntax renders as itself. A literal empty object or array, at any depth, is what `empty`
/// says it is.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a `null`
/// literal, which NGSI-LD admits only to delete an attribute (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.0), for a literal empty object or array `empty` refuses, and for a template reading a
/// reserved name.
pub(crate) fn read_value(
    reader: &Reader<'_>,
    path: &DeclarationPath,
    value: JsonValue,
    scope: TemplateRole,
    empty: EmptyLiteral,
) -> Result<ValueDeclaration<Written>> {
    read_structured(reader, path, value, scope, empty).map(ValueDeclaration::from)
}

/// Reads the value declaration at `path` by the rules of [`read_value`], as the member or item of
/// a structure it may be.
///
/// # Errors
/// Returns the refusals of [`read_value`].
fn read_structured(
    reader: &Reader<'_>,
    path: &DeclarationPath,
    value: JsonValue,
    scope: TemplateRole,
    empty: EmptyLiteral,
) -> Result<StructuredValue<Written>> {
    Ok(match value {
        JsonValue::Null => return Err(reader.refuse(path, RefusalReason::NullLiteral)),
        JsonValue::String(text) => StructuredValue::Template(template(reader, path, text, scope)?),
        literal @ (JsonValue::Bool(_) | JsonValue::Number(_)) => StructuredValue::Literal(literal),
        JsonValue::Object(members) if members.is_empty() && empty == EmptyLiteral::Refused => return Err(reader.refuse(path, RefusalReason::EmptyLiteral)),
        JsonValue::Array(items) if items.is_empty() && empty == EmptyLiteral::Refused => return Err(reader.refuse(path, RefusalReason::EmptyLiteral)),
        JsonValue::Object(members) => StructuredValue::Object(
            members
                .into_iter()
                .map(|(member, value)| {
                    let declaration = read_structured(reader, &path.key(&member), value, scope, empty)?;
                    Ok((MemberName::from(member), declaration))
                })
                .collect::<Result<IndexMap<MemberName, StructuredValue<Written>>>>()?,
        ),
        JsonValue::Array(items) => StructuredValue::Array(
            items
                .into_iter()
                .enumerate()
                .map(|(index, item)| read_structured(reader, &path.element(index), item, scope, empty))
                .collect::<Result<Vec<StructuredValue<Written>>>>()?,
        ),
    })
}
