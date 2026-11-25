//! URI templates: the members whose value is a URI, an entity's identifier or a Relationship's
//! object, written as templates and rendered per record into a URI.
//!
//! A URI template takes one of four forms (see [`uri_template`]), classified from its text (see
//! [`classify`]), compiled against the template engine (see [`compile`]) and rendered per record
//! (see [`render`]). Every value inserted into literal text is encoded by the encoding rule of
//! `cassiopeia-uri-template`, whether Cassiopeia renders the expression itself or the engine does
//! (see [`uri_escape`]).

pub mod classify;
pub mod compile;
pub mod compiled_uri_template;
pub mod filter_section;
pub mod insertion;
pub mod render;
pub(crate) mod uri_escape;
pub mod uri_failure;
pub mod uri_part;
pub mod uri_template;
pub mod uri_template_error;
