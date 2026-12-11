//! The line printed under a fatal error that tells a person where to ask for help.
//!
//! Nothing here prints or reads the process. The command line asks [`help_visibility`] whether a
//! person is watching standard error, takes the [`HelpLine`] for the code the failure was reported
//! under, and renders it below the error.
//!
//! One concept per module: [`help_line`] the line chosen by what failed, and [`visibility`] whether
//! it is printed at all.
//!
//! [`help_visibility`]: visibility::help_visibility
//! [`HelpLine`]: help_line::HelpLine

pub mod help_line;
pub mod visibility;
