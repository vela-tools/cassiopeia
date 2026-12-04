//! Where in a broker an entity lives: the tenant, which the broker keeps apart from every other one,
//! and the service paths, the hierarchy of scopes inside a tenant, with the request headers that name
//! them.

pub mod service_path;
pub mod service_paths;
pub mod tenancy_header;
pub mod tenant;
