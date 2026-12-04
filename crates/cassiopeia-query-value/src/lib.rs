//! The percent-encoding of a value written into a URL query, whatever API the query is sent to.
//!
//! A request Cassiopeia sends writes each query value itself, so the request it logs is the one it
//! sends. Every API it reads encodes the same bytes a URL query cannot hold literally or would read
//! as a separator, so the base set lives here, apart from any one API: the SensorThings requests
//! encode in it as it is, and an API whose query language gives meaning to more bytes, as NGSI-v2
//! does to `=` and `;`, extends it.

pub mod query_value;
