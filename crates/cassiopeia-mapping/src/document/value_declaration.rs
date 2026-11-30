use crate::document::{member_declaration::MemberDeclaration, structured_value::StructuredValue, template_form::TemplateForm};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use derive_more::From;
use derive_where::derive_where;
use indexmap::IndexMap;

/// What an attribute's value is read from: a structured value, as mapping format v5 declares every
/// value, the parts of a list, or a structure built member by member.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(From)]
pub enum ValueDeclaration<F: TemplateForm> {
    /// A template, a literal, or an object or array of structured values (see [`StructuredValue`]).
    /// A member or item that resolves to nothing is left out, and an object or array left with none
    /// is nothing.
    #[from]
    Structured(StructuredValue<F>),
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
