use derive_more::{Display, From};

/// The name of a `NetCDF-4` group, as the file declares it.
///
/// A newtype rather than a bare string so a group named in a report cannot be confused with a
/// variable of the same name.
#[derive(Debug, PartialEq, Eq, Display, From)]
#[from(forward)]
pub struct GroupName(String);

#[cfg(test)]
mod tests {
    use crate::netcdf::group_name::GroupName;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_group_name_is_written_as_the_file_declares_it() {
        assert_eq!(GroupName::from("forecast"), GroupName::from("forecast".to_owned()));
        assert_eq!(GroupName::from("forecast").to_string(), "forecast");
    }
}
