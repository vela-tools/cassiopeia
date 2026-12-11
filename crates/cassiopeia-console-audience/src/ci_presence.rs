//! Whether continuous integration runs the process.

use std::{env::var_os, ffi::OsStr};

/// The environment variable continuous integration services set.
pub const CI_VARIABLE: &str = "CI";

/// Whether the process runs under continuous integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiPresence {
    /// The `CI` variable is set to a value.
    Present,
    /// The `CI` variable is unset or empty.
    Absent,
}

impl CiPresence {
    /// Reads the value of the `CI` variable: any non-empty value means continuous integration.
    #[must_use]
    pub fn from_variable(value: Option<&OsStr>) -> CiPresence {
        match value {
            Some(value) if !value.is_empty() => CiPresence::Present,
            Some(_) | None => CiPresence::Absent,
        }
    }

    /// Reads the `CI` variable of this process.
    #[must_use]
    pub fn detect() -> CiPresence {
        CiPresence::from_variable(var_os(CI_VARIABLE).as_deref())
    }
}

#[cfg(test)]
mod tests {
    use crate::ci_presence::{CI_VARIABLE, CiPresence};
    use pretty_assertions::assert_eq;
    use std::{env::var_os, ffi::OsStr};

    #[test]
    fn any_non_empty_ci_value_means_continuous_integration() {
        assert_eq!(CiPresence::from_variable(Some(OsStr::new("true"))), CiPresence::Present);
        assert_eq!(CiPresence::from_variable(Some(OsStr::new("1"))), CiPresence::Present);
    }

    #[test]
    fn an_unset_or_empty_ci_variable_means_no_continuous_integration() {
        assert_eq!(CiPresence::from_variable(None), CiPresence::Absent);
        assert_eq!(CiPresence::from_variable(Some(OsStr::new(""))), CiPresence::Absent);
    }

    #[test]
    fn detecting_reads_the_ci_variable_of_the_process() {
        assert_eq!(CiPresence::detect(), CiPresence::from_variable(var_os(CI_VARIABLE).as_deref()));
    }
}
