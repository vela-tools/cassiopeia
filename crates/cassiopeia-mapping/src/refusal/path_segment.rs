use crate::document::{entity_label::EntityLabel, member_name::MemberName};
use derive_more::Display;

/// One step of the path to a declaration in a mapping document.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum PathSegment {
    /// The entity template of a label.
    #[display("{_0}")]
    Label(EntityLabel),
    /// A key of the object the path has reached.
    #[display("{_0}")]
    Key(MemberName),
    /// One element of the array the path has reached, counted from one.
    #[display("[{_0}]")]
    Element(usize),
}
