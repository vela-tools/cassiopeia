use cassiopeia_ngsi_ld::entity::name::NameBuf;

/// Whose loss a date-time that does not read is, when a declaration's value is refused as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimestampFiling<'a> {
    /// The value of the declaration being read, filed under its own name.
    Value,
    /// The `observedAt` of the top-level attribute `attribute`, filed under that attribute: an
    /// `observedAt` that does not read costs its attribute the qualifier whatever reading it
    /// declares (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).
    ObservedAt(&'a NameBuf),
}
