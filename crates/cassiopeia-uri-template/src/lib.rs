//! URI templates for Cassiopeia mappings.
//!
//! Every member whose value is a URI, an entity's identifier or a Relationship's object, is written
//! as a template and rendered per record. This crate holds what such a template needs besides the
//! templating engine: the one rule that turns a value inserted into literal text into URI text (see
//! [`encoding`]), the check that literal text is made of URI characters (see [`uri_text`]),
//! and the assembly and validation of the rendered URI (see [`uri_assembly`] and
//! [`rendered_uri`]).

pub mod encoding;
pub mod invalid_uri;
pub mod literal_error;
pub mod non_text_shape;
pub mod not_text;
pub mod rendered_uri;
pub mod uri_assembly;
pub mod uri_text;
