use cassiopeia_mapping::declaration_trail::DeclarationTrail;

/// Whose loss a date-time that does not read is, when a declaration's value is refused as one.
#[derive(Debug, Clone, Copy)]
pub(crate) enum TimestampFiling<'a> {
    /// The value of the declaration being read, filed under its own path.
    Value,
    /// The `observedAt` of the declaration `owner` frames, filed under that declaration's path: an
    /// `observedAt` that does not read costs the attribute or sub-attribute it qualifies the
    /// qualifier whatever reading it declares (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).
    ObservedAt(&'a DeclarationTrail<'a>),
    /// The `expiresAt` of the declaration `owner` frames, filed under that declaration's path, which
    /// is written without it, as one the output finds unreadable is.
    ExpiresAt(&'a DeclarationTrail<'a>),
}
