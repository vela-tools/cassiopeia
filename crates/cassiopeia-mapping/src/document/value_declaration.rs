use crate::document::{member_declaration::MemberDeclaration, member_name::MemberName, template_form::TemplateForm};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use derive_where::derive_where;
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// What an attribute's value is read from: a template, a literal, a structure of value declarations,
/// the parts of a list, or a structure built member by member.
#[derive_where(Debug, Clone, PartialEq)]
pub enum ValueDeclaration<F: TemplateForm> {
    /// One template, whose resolved value is the value read.
    Template(F::Template),
    /// A literal that is not text, taken as it is.
    Literal(JsonValue),
    /// A JSON object whose members are value declarations, in declaration order. A member that
    /// resolves to nothing is left out, and an object left with no member is nothing.
    Object(IndexMap<MemberName, ValueDeclaration<F>>),
    /// A JSON array whose items are value declarations, in order. An item that resolves to nothing
    /// is left out, and an array left with no item is nothing.
    Array(Vec<ValueDeclaration<F>>),
    /// The parts of a list, each resolved and joined into the value as its reading joins them, or
    /// nothing at all when the list is empty, which reads no value.
    ///
    /// Exists for mapping format v4 only, whose `source` may be a list of parts or absent, and is
    /// removed with it.
    Parts(Vec<F::Part>),
    /// An object built member by member, each member read as its own declaration.
    ///
    /// Exists for mapping format v4 only, whose nested `mappings` declare members this way, and is
    /// removed with it.
    Members(IndexMap<NameBuf, MemberDeclaration<F>>),
}
