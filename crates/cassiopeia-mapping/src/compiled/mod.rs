//! The compiled mapping model: every template of a document compiled once, and what compiling it
//! computes, which every pipeline stage reads.

pub mod compiled_entity_template;
pub mod compiled_mapping;
pub mod compiled_scope;
pub(crate) mod declaration_compilation;
pub(crate) mod entity_compilation;
pub(crate) mod qualifier_compilation;
pub(crate) mod value_compilation;
