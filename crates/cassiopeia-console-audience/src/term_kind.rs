//! Whether the terminal shows more than bare text.

use std::{env::var_os, ffi::OsStr};

/// The environment variable that names the terminal type.
pub const TERM_VARIABLE: &str = "TERM";

/// Whether the terminal can show more than bare text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermKind {
    /// `TERM` is `dumb`: an editor buffer or a minimal console.
    Dumb,
    /// Any other terminal type, or none named.
    Capable,
}

impl TermKind {
    /// Reads the value of the `TERM` variable.
    #[must_use]
    pub fn from_variable(value: Option<&OsStr>) -> TermKind {
        match value {
            Some(value) if value == "dumb" => TermKind::Dumb,
            Some(_) | None => TermKind::Capable,
        }
    }

    /// Reads the `TERM` variable of this process.
    #[must_use]
    pub fn detect() -> TermKind {
        TermKind::from_variable(var_os(TERM_VARIABLE).as_deref())
    }
}

#[cfg(test)]
mod tests {
    use crate::term_kind::{TERM_VARIABLE, TermKind};
    use pretty_assertions::assert_eq;
    use std::{env::var_os, ffi::OsStr};

    #[test]
    fn a_dumb_terminal_is_recognised() {
        assert_eq!(TermKind::from_variable(Some(OsStr::new("dumb"))), TermKind::Dumb);
    }

    #[test]
    fn any_other_terminal_or_none_is_capable() {
        assert_eq!(TermKind::from_variable(Some(OsStr::new("xterm-256color"))), TermKind::Capable);
        assert_eq!(TermKind::from_variable(None), TermKind::Capable);
    }

    #[test]
    fn detecting_reads_the_term_variable_of_the_process() {
        assert_eq!(TermKind::detect(), TermKind::from_variable(var_os(TERM_VARIABLE).as_deref()));
    }
}
