//! The requests a read of a broker sends, built from typed settings rather than templated into a
//! URL, and the broker's answers to them: the entities a read pages through, by the key and within
//! the span of the read, the range of modification times an incremental read is bounded by, kept to
//! the broker's own as the read's forwarding guard says, the registrations a broker that does not know
//! `options=skipForwarding` is asked for, the entity types a broker is asked to list, page by page,
//! and the answer a broker refuses a request with.

mod broker_resource;
pub mod entities_request;
pub mod error_answer;
pub mod forwarding_guard;
pub mod modified_range;
mod offset_parameter;
pub mod query_statements;
pub mod query_value;
pub mod read_span;
pub mod registrations_answer;
pub mod registrations_request;
pub mod seek;
pub mod seek_key;
pub mod types_request;
