use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_ngsi_ld::value::{omitted_nulls::OmittedNulls, time_reading::TimeReading};

/// What every reading of one declaration's value shares: the geometry policy a geometry is read
/// under, how a time is read, and the count of the nulls left out of the value built.
///
/// The policy is the declaration's own, or the lossless default when it declares none, settled once
/// before the value is read. A reading filter declares no policy, so it reads under the default. A
/// time is read in the zone the record's input states for a time written without one, and a time
/// filter may state its own format and zone.
#[derive(Debug)]
pub struct ReadContext<'a> {
    /// What may be lost bringing a geometry read here to the type its conversion names.
    pub policy: GeometryPolicy,
    /// How a time read here is read: the format it is written in and the zone a time without one is
    /// in.
    pub time: TimeReading<'a>,
    /// Where each null left out of the value is counted.
    pub omitted: &'a mut OmittedNulls,
}
