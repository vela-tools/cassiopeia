use cassiopeia_common::representation::NgsiLdRepresentation;
use cassiopeia_ngsi_ld::entity::entity_types::EntityTypes;
use std::{collections::HashMap, path::PathBuf};

/// Configuration for a [`SchemaValidator`](crate::schema_validator::SchemaValidator).
pub struct SchemaValidatorConfig {
    /// Directory holding the JSON Schema files: the schema of each Smart Data Model nested under its
    /// repository (`<folder>/<repository>/<Model>.json`), the layout `sdm download` writes, and the
    /// schema of an entity following no model at its root (`<folder>/<FirstType>.json`).
    pub schemas_folder: PathBuf,
    /// An explicit schema file for each entity type that requested a custom one, overriding the
    /// schemas of the models its entities follow. A type listed here is validated against its file
    /// and, unlike a schema of the folder, a listed file that cannot be loaded is an error rather than
    /// a tolerated absence.
    pub custom_schemas: HashMap<EntityTypes, PathBuf>,
    /// The NGSI-LD representation entities are serialized in before validation.
    pub representation: NgsiLdRepresentation,
}
