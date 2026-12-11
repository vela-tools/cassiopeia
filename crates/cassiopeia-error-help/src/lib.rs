//! The lines printed under a fatal error that tell a person what its code means and where to ask
//! for help.
//!
//! Nothing here prints or reads the process. The command line asks [`help_visibility`] whether a
//! person is watching standard error, takes the [`CodeReference`] and the [`HelpLine`] for the code
//! the failure was reported under, and renders them below the error.
//!
//! One concept per module: [`code_reference`] the link to the code's entry in the diagnostic codes
//! reference, [`help_line`] the line chosen by what failed that says where to ask, and
//! [`visibility`] whether the lines are printed at all.
//!
//! [`help_visibility`]: visibility::help_visibility
//! [`CodeReference`]: code_reference::CodeReference
//! [`HelpLine`]: help_line::HelpLine

pub mod code_reference;
pub mod help_line;
pub mod visibility;
