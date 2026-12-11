//! Which redirects a request for a source follows.
//!
//! A server's answer can redirect a request anywhere, while the request carries what the run was
//! configured to send that server: its headers, and with them often a credential. So a redirect is
//! followed with those headers only within the origin the request was sent to, or from `http` to
//! `https` on the same host. A redirect to another server is followed only by a request that carries
//! no headers, never from `https` down to `http`, and only to a public address, so a source cannot
//! steer a run into the network it runs in.

pub(crate) mod follower;
mod public_address;
mod public_resolver;
pub mod refusal;
mod step;
