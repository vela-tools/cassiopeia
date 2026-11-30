/// What a literal empty object or array is where a value declaration of mapping format v5 stands,
/// which the type of the declaration holding it decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyLiteral {
    /// Nothing, which no record changes, so it is refused: the value of a `Property`, a
    /// `GeoProperty` or a `ListProperty`, and any member or item of it, gives no value when it is an
    /// empty object or array, as one read from a record gives none.
    Refused,
    /// The empty object or array itself, which a `JsonProperty` keeps as built, since its payload is
    /// never interpreted (ETSI GS CIM 009 v1.9.1 clause 4.5.24.2).
    Kept,
}
