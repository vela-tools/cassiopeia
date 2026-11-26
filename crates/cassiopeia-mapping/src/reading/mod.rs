//! How a value is read the way a transformation reads it.
//!
//! A declaration's transformation reads the value its source carried, and a template's reading
//! filter, such as `as_number`, reads the value it is given the same way. Both run the readers
//! here, so a reading has one implementation however it is reached, with the same results and the
//! same refusals.

pub mod aggregate;
pub mod identifier;
pub mod item_reading;
pub mod json_text;
pub mod read_context;
pub mod refusal_kind;
pub mod required_value;
pub mod value_admission;
pub mod value_read;
pub mod value_reader;
pub mod value_refusal;
pub mod vocab_value;
