/// One field of the attribute editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorField {
    /// The attribute's name.
    Name,
    /// The attribute's NGSI-LD type.
    Type,
    /// How the value is read: an `as` directive, or a time `valueType`.
    Reading,
    /// The geometry type a value read as a geometry is built as.
    Geometry,
    /// The source templates of the value member.
    Value,
    /// The model a relationship targets.
    Target,
}
