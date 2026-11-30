//! Mapping format v5 for Cassiopeia.
//!
//! A v5 document is written as the normalized NGSI-LD entities it produces, with templates in value
//! positions. It is read straight into the mapping model every pipeline stage runs (see
//! [`read::read`]): each attribute declaration is partitioned by its `type` into the members the
//! type's ETSI GS CIM 009 v1.9.1 table lists, the directives Cassiopeia adds, and sub-attributes,
//! so a key that fits none of them refuses the document rather than loading without effect.
//!
//! A mapping document of the model is printed back as v5 text (see [`print::print`]), the inverse of
//! reading it, which a migrated v4 mapping and the v5 wizard save through.

mod attribute_printer;
mod attribute_reader;
mod data_models_reader;
mod document_reader;
pub mod empty_literal;
pub mod entity_id;
pub mod entity_keys;
mod entity_printer;
mod entity_reader;
mod geometry_reader;
mod instance_rules;
mod json5_text;
pub mod key_class;
mod language_reader;
mod one_or_more;
pub mod print;
pub mod print_error;
mod qualifier_printer;
mod qualifier_reader;
pub mod read;
mod reader;
mod reading_printer;
mod reading_reader;
mod relationship_reader;
mod template_text;
pub mod time_value_type;
mod typed_reader;
mod types_printer;
mod types_reader;
mod unique_keys;
mod uri_printer;
mod value_printer;
mod value_reader;
mod vocab_reader;
