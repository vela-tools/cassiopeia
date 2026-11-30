pub mod attribute;
pub mod attribute_path;
pub mod attribute_qualifier;
pub mod context;
pub mod context_document_error;
pub mod dataset_id;
pub mod dataset_reference;
pub mod entity_types;
pub mod error;
pub mod invalid_uri;
pub mod name;
pub mod ngsi_ld_uri;
pub(crate) mod one_or_more;
pub mod representation;
pub mod reserved_member;
pub mod scope;
pub mod temporal_aggregate;
#[cfg(test)]
mod tests;
pub mod type_name;
pub mod validation;
pub mod value_type;

use crate::{
    entity::{
        attribute::Attributes,
        context::NgsiLdContext,
        entity_types::EntityTypes,
        error::Result as NgsiLdResult,
        ngsi_ld_uri::NgsiLdUri,
        representation::{DisplayStr, JsonLayout, NgsiLdSerializable, ReprAdapter, SerializeRepr, qualifiers::serialize_expires_at},
        scope::NgsiLdScope,
    },
    typings::Typings,
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use serde_json::Value as JsonValue;
use typed_builder::TypedBuilder;

/// A single NGSI-LD entity (ETSI GS CIM 009 v1.9.1, clause 4.5.1).
///
/// Construction is infallible: the id ([`NgsiLdUri`]) and type ([`EntityTypes`]) are validated by their own
/// types, and entity-wide structural validation is provided separately by the validation module.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TypedBuilder)]
pub struct NgsiLdEntity {
    /// The JSON-LD `@context`, when one is attached.
    #[serde(rename = "@context", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub context: Option<NgsiLdContext>,
    /// The entity identifier (a URI).
    pub id: NgsiLdUri,
    /// The entity's type or types.
    #[serde(rename = "type")]
    pub entity_type: EntityTypes,
    /// The scopes the entity belongs to (ETSI GS CIM 009 v1.9.1 clause 4.18), absent when it has none.
    ///
    /// Written by [`SerializeRepr`] rather than the derived serializer, which skips it, and only in
    /// the normalized and concise representations (clause 4.5.4).
    #[serde(skip)]
    #[builder(default)]
    pub scope: Option<NgsiLdScope>,
    /// The instant after which the entity ceases to hold (ETSI GS CIM 009 v1.9.1 clause 4.22), an
    /// optional member of the entity (clause 4.5.1), absent when no mapping resolved one.
    ///
    /// Written by [`SerializeRepr`] rather than the derived serializer, which skips it, and only in
    /// the normalized and concise representations (clause 4.5.4).
    #[serde(skip)]
    #[builder(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// The entity's attributes, flattened into the top-level object on serialization.
    #[serde(flatten)]
    #[builder(default)]
    pub attributes: Attributes,
    /// What each entity template that gave the entity's id declares of it: its types and the Smart
    /// Data Models it follows, which select the schemas it is checked against and the `@context` it
    /// is written with. They are Cassiopeia's own record of where the entity came from, never a member
    /// of the entity, so no representation writes them; `entity_type` holds every type they name. An
    /// entity built from its type alone is of that type and follows no model.
    #[serde(skip)]
    #[builder(default = Typings::undeclared(entity_type))]
    pub typings: Typings,
}

impl NgsiLdEntity {
    /// Builds an entity with the given id and type or types and no attributes, which follows no Smart
    /// Data Model.
    #[must_use]
    pub fn new(id: NgsiLdUri, entity_type: EntityTypes) -> NgsiLdEntity {
        NgsiLdEntity::builder().id(id).entity_type(entity_type).build()
    }
}

impl SerializeRepr for NgsiLdEntity {
    fn serialize_repr<S: Serializer>(&self, serializer: S, representation: NgsiLdRepresentation) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;

        if let Some(context) = &self.context {
            map.serialize_entry("@context", context)?;
        }
        map.serialize_entry("id", &DisplayStr(&self.id))?;
        map.serialize_entry("type", &self.entity_type)?;
        // Clause 4.5.1 lists `scope` and `expiresAt` among an entity's optional members, but the
        // simplified representation of clause 4.5.4 admits only `@context`, `id`, `type`, and the
        // attributes, so neither member survives there.
        match representation {
            NgsiLdRepresentation::Normalized | NgsiLdRepresentation::Concise => {
                if let Some(scope) = &self.scope {
                    map.serialize_entry("scope", scope)?;
                }
                serialize_expires_at(&mut map, self.expires_at.as_ref())?;
            }
            NgsiLdRepresentation::Simplified => {}
        }

        for (name, wrapper) in &self.attributes {
            map.serialize_entry(name.as_str(), &ReprAdapter::new(wrapper, representation))?;
        }

        map.end()
    }
}

impl NgsiLdSerializable for NgsiLdEntity {
    fn to_json(&self, representation: NgsiLdRepresentation) -> NgsiLdResult<JsonValue> {
        Ok(serde_json::to_value(ReprAdapter::new(self, representation))?)
    }

    fn to_string(&self, representation: NgsiLdRepresentation, layout: JsonLayout) -> NgsiLdResult<String> {
        let adapter = ReprAdapter::new(self, representation);
        let rendered = match layout {
            JsonLayout::Compact => serde_json::to_string(&adapter)?,
            JsonLayout::Pretty => serde_json::to_string_pretty(&adapter)?,
        };
        Ok(rendered)
    }
}

impl NgsiLdSerializable for [NgsiLdEntity] {
    fn to_json(&self, representation: NgsiLdRepresentation) -> NgsiLdResult<JsonValue> {
        let vals = self.iter().map(|entity| entity.to_json(representation)).collect::<NgsiLdResult<Vec<_>>>()?;
        Ok(JsonValue::Array(vals))
    }

    fn to_string(&self, representation: NgsiLdRepresentation, layout: JsonLayout) -> NgsiLdResult<String> {
        let adapters: Vec<ReprAdapter<'_, NgsiLdEntity>> = self.iter().map(|entity| ReprAdapter::new(entity, representation)).collect();
        let rendered = match layout {
            JsonLayout::Compact => serde_json::to_string(&adapters)?,
            JsonLayout::Pretty => serde_json::to_string_pretty(&adapters)?,
        };
        Ok(rendered)
    }
}
