use crate::value_loss::ValueLoss;
use cassiopeia_ir::sited::Sited;
use cassiopeia_mapping::reading::required_value::RequiredValue;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;

/// One attribute, sub-attribute, or instance that lost a value because it is not what its NGSI-LD
/// kind has to hold, or is not what its transformation can read: the key the unusable-value sink
/// files its records under.
///
/// The path, what was lost and the requirement together are the failure; the values that broke it
/// differ from record to record, so the sink keeps the first as an example rather than keying on it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct UnusableValue {
    /// Where the declaration that lost its value sits in the mapping, with the entity it is
    /// declared in.
    pub attribute: Sited<AttributePath>,
    /// What the value cost the declaration at the path.
    pub loss: ValueLoss,
    /// What its kind or transformation needed the value to be.
    pub required: RequiredValue,
}
