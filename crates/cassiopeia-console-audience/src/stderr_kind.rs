//! Whether a person watches standard error.

use std::io::{IsTerminal, stderr};

/// Whether standard error is attached to a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StderrKind {
    /// A person is watching standard error.
    Terminal,
    /// Standard error goes to a file, a pipe, or a log collector.
    Redirected,
}

impl StderrKind {
    /// Reads whether this process's standard error is a terminal.
    #[must_use]
    pub fn detect() -> StderrKind {
        if stderr().is_terminal() {
            StderrKind::Terminal
        } else {
            StderrKind::Redirected
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::stderr_kind::StderrKind;
    use pretty_assertions::assert_eq;
    use std::io::{IsTerminal, stderr};

    #[test]
    fn detecting_reads_whether_standard_error_is_a_terminal() {
        let expected = if stderr().is_terminal() {
            StderrKind::Terminal
        } else {
            StderrKind::Redirected
        };

        assert_eq!(StderrKind::detect(), expected);
    }
}
