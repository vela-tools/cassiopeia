use cassiopeia_ngsi_v2::selection::entity_type_name::EntityTypeNameError;

/// Whether a request can ask a broker for the entities of a type alone, as the caller that samples
/// the broker decides it: a type no request can ask for is never sampled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeRequest {
    /// A request can ask for the type alone.
    Askable,
    /// No request can, for this reason, such as a comma a broker reads as a list of two types.
    Unaskable(EntityTypeNameError),
}
