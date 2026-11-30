use crate::document::{member_name::MemberName, template_form::TemplateForm};
use derive_where::derive_where;
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// A structured value declaration: a template, a literal, or an object or an array of structured
/// values, which is what a mapping format v5 value, and every member or item of one, is declared as.
///
/// The parts of a list and a value built member by member, which mapping format v4 declares a whole
/// value with, are never a member or an item of a structure, so they are no variant here but of the
/// [`ValueDeclaration`](crate::document::value_declaration::ValueDeclaration) holding one.
#[derive_where(Debug, Clone, PartialEq)]
pub enum StructuredValue<F: TemplateForm> {
    /// One template, whose resolved value is the member or item.
    Template(F::Template),
    /// A literal that is not text, taken as it is.
    Literal(JsonValue),
    /// A JSON object whose members are structured values, in declaration order.
    Object(IndexMap<MemberName, StructuredValue<F>>),
    /// A JSON array whose items are structured values, in order.
    Array(Vec<StructuredValue<F>>),
}
