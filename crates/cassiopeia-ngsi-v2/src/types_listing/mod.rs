//! The entity types a broker holds, as it lists them in answer to a types request: each type with
//! the number of its entities and the types found for each of its attributes, read from a page of
//! the list a broker answers with.

pub mod listed_type;
pub mod types_page;
