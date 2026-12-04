//! What a read of a broker asks for: the entity types, the id pattern and the query expression an
//! input selects, each with its rule, the selection they form with the service paths it reads, and
//! the canonical text a cursor records of it.

pub mod canonical_selection;
pub mod entity_type_name;
pub mod id_pattern;
pub mod passed_text;
pub mod query_expression;
pub mod read_selection;
pub mod selected_types;
