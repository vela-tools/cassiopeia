use derive_more::{Display, From};

/// The name of a `NetCDF` dimension, as the file declares it.
///
/// A newtype rather than a bare string so a dimension named in a report cannot be confused with the
/// variable it was met on.
#[derive(Debug, PartialEq, Eq, Display, From)]
#[from(forward)]
pub struct DimensionName(String);

#[cfg(test)]
mod tests {
    use crate::netcdf::dimension_name::DimensionName;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_dimension_name_is_written_as_the_file_declares_it() {
        assert_eq!(DimensionName::from("nj"), DimensionName::from("nj".to_owned()));
        assert_eq!(DimensionName::from("nj").to_string(), "nj");
    }
}
