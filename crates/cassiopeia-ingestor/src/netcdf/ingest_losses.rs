use crate::netcdf::{group_name::GroupName, skipped_variables::SkippedVariableLog, variable_name::VariableName};
use std::num::NonZeroU64;

/// What reading a `NetCDF` file left out of its records, for the run report.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NetCdfLosses {
    /// The variables the records do not carry, and why.
    pub skipped_variables: SkippedVariableLog,
    /// The root group's subgroups, which are not read, in the order the file lists them.
    pub unread_subgroups: Vec<GroupName>,
    /// The elements of a contiguous ragged array that belong to no station, when there are any.
    pub unassigned_elements: Option<UnassignedElements>,
}

/// The elements of a contiguous ragged array past the last station's run, which belong to no station
/// (CF 1.11 §9.3.3), so they give no records.
#[derive(Debug, PartialEq, Eq)]
pub struct UnassignedElements {
    /// The count variable, whose counts add up to fewer elements than its sample dimension holds.
    pub counts: VariableName,
    /// How many elements belong to no station.
    pub count: NonZeroU64,
}
