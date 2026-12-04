//! The requests a read of a broker sends, built from typed settings rather than templated into a
//! URL, and the broker's answers to them: the entities a read pages through, kept to the broker's own
//! as the read's forwarding guard says, the registrations a broker that does not know
//! `options=skipForwarding` is asked for, and the answer a broker refuses a request with.

mod broker_resource;
pub mod entities_request;
pub mod error_answer;
pub mod forwarding_guard;
pub mod query_statements;
pub mod query_value;
pub mod registrations_answer;
pub mod registrations_request;
pub mod seek;
