//! Mapping format v5 for Cassiopeia.
//!
//! A v5 document is written as the normalized NGSI-LD entities it produces, with templates in value
//! positions. It is read straight into the mapping model every pipeline stage runs (see
//! [`read::read`]): each attribute declaration is partitioned by its `type` into the members the
//! type's ETSI GS CIM 009 v1.9.1 table lists, the directives Cassiopeia adds, and sub-attributes,
//! so a key that fits none of them refuses the document rather than loading without effect.

mod attribute_reader;
mod data_models_reader;
mod document_reader;
mod entity_reader;
mod geometry_reader;
mod instance_rules;
mod key_class;
mod language_reader;
mod qualifier_reader;
pub mod read;
mod reader;
mod reading_reader;
mod relationship_reader;
mod template_text;
mod time_value_type;
mod typed_reader;
mod types_reader;
mod unique_keys;
mod value_reader;
mod vocab_reader;
