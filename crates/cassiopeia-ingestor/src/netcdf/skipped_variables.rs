use crate::netcdf::{dimension_name::DimensionName, variable_name::VariableName};
use derive_more::Display;

/// Why the records of a `NetCDF` file do not carry one of its variables.
#[derive(Debug, PartialEq, Eq, Display)]
pub enum SkipReason {
    /// A grid's data variable holds characters, strings or a user-defined type.
    #[display("it holds characters, strings or a user-defined type rather than numbers")]
    NotNumeric,
    /// It holds a `NetCDF-4` user-defined type (enum, compound, opaque, array, variable-length), which
    /// no record value represents.
    #[display("it holds a user-defined type, which no record value represents")]
    UserDefined,
    /// One of a grid variable's dimensions has no coordinate variable, as the index dimensions of a
    /// curvilinear grid have none.
    #[display("its dimension `{_0}` has no coordinate variable")]
    MissingCoordinate(DimensionName),
    /// The coordinate variable of one of a grid variable's dimensions holds a user-defined type.
    #[display("the coordinate variable of its dimension `{_0}` holds a user-defined type")]
    UnreadableCoordinate(DimensionName),
    /// A grid variable's horizontal axes are projected or rotated.
    #[display("its horizontal axes are projected, so its cells have no latitude and longitude")]
    Projected,
    /// A grid variable does not have exactly one latitude and one longitude dimension.
    #[display("it does not have exactly one latitude and one longitude dimension")]
    NotOnLatitudeLongitude,
    /// More than one of a grid variable's dimensions is a time, or more than one a vertical,
    /// coordinate.
    #[display("more than one of its dimensions is a time coordinate, or more than one a vertical coordinate")]
    AmbiguousRoles,
    /// A data variable's `coordinates` attribute names it, but the file holds no variable of that
    /// name.
    #[display("a `coordinates` attribute names it, but the file holds no variable of that name")]
    Absent,
    /// The record key a grid's auxiliary coordinate would be carried under, the one its role gives it
    /// and its own name, is already taken.
    #[display("the record key it would be carried under is already taken")]
    KeyTaken,
    /// A time series variable ranges over a dimension other than the station and observation
    /// dimensions, so an observation has more than one value in it.
    #[display("it has a dimension outside the station and observation dimensions")]
    OutsideStations,
}

/// A variable of a `NetCDF` file its records do not carry, and why.
#[derive(Debug, PartialEq, Eq, Display)]
#[display("`{variable}`, as {reason}")]
pub struct SkippedVariable {
    /// The variable, or the name a `coordinates` attribute gives one the file does not hold.
    pub variable: VariableName,
    /// Why the records do not carry it.
    pub reason: SkipReason,
}

/// The variables of a `NetCDF` file its records do not carry, gathered while the file is read.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SkippedVariableLog {
    /// Every skipped variable, once each, in the order it was met.
    variables: Vec<SkippedVariable>,
}

impl SkippedVariableLog {
    /// Keeps `skipped`, unless a variable of its name was already kept.
    ///
    /// A coordinate that the `coordinates` attributes of several data variables name is met once for
    /// each of them, so only its first meeting is kept. A file declares few variables, so keeping each
    /// costs little.
    pub fn record(&mut self, skipped: SkippedVariable) {
        if self.variables.iter().all(|kept| kept.variable != skipped.variable) {
            self.variables.push(skipped);
        }
    }

    /// The skipped variables, each once, in the order they were met.
    #[must_use]
    pub fn variables(&self) -> &[SkippedVariable] {
        &self.variables
    }
}

#[cfg(test)]
mod tests {
    use crate::netcdf::{
        dimension_name::DimensionName,
        skipped_variables::{SkipReason, SkippedVariable, SkippedVariableLog},
        variable_name::VariableName,
    };
    use pretty_assertions::assert_eq;

    fn skipped(variable: &str, reason: SkipReason) -> SkippedVariable {
        SkippedVariable {
            variable: VariableName::from(variable),
            reason,
        }
    }

    #[test]
    fn a_skipped_variable_is_named_with_its_reason() {
        assert_eq!(
            skipped("nav_lat", SkipReason::MissingCoordinate(DimensionName::from("nj"))).to_string(),
            "`nav_lat`, as its dimension `nj` has no coordinate variable"
        );
        assert_eq!(
            skipped("absent", SkipReason::Absent).to_string(),
            "`absent`, as a `coordinates` attribute names it, but the file holds no variable of that name"
        );
    }

    #[test]
    fn a_variable_met_twice_is_kept_once_with_its_first_reason_and_the_others_after_it_in_order() {
        let mut log = SkippedVariableLog::default();
        log.record(skipped("nav_lat", SkipReason::MissingCoordinate(DimensionName::from("nj"))));
        log.record(skipped("absent", SkipReason::Absent));
        log.record(skipped("absent", SkipReason::KeyTaken));
        log.record(skipped("sst", SkipReason::MissingCoordinate(DimensionName::from("nj"))));

        assert_eq!(
            log.variables(),
            [
                skipped("nav_lat", SkipReason::MissingCoordinate(DimensionName::from("nj"))),
                skipped("absent", SkipReason::Absent),
                skipped("sst", SkipReason::MissingCoordinate(DimensionName::from("nj"))),
            ]
        );
    }
}
