//! Who reads the console: whether a person watches standard error, whether continuous integration
//! runs the process, and whether the terminal shows more than bare text.
//!
//! Every line Cassiopeia writes for a person rather than for a log (a feedback notice, the help
//! line under a fatal error) asks these facts first. Each type reads its fact from the process with
//! `detect`, and where an environment variable decides the fact, `from_variable` turns a value read
//! elsewhere into it, so every mapping is testable without touching the real environment.
//!
//! One fact per module: [`stderr_kind`], [`ci_presence`], and [`term_kind`].

pub mod ci_presence;
pub mod stderr_kind;
pub mod term_kind;
