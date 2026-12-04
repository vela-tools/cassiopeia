//! The requests a read of a broker sends, built from typed settings rather than templated into a
//! URL, and the broker's answer when it refuses one.

pub mod entities_request;
pub mod error_answer;
pub mod query_statements;
pub mod query_value;
pub mod seek;
