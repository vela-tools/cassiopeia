use cassiopeia_ngsi_ld::{
    entity::{NgsiLdEntity, scope::NgsiLdScope},
    typings::Typings,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::mem;

/// One entity as the atomic writer's spool holds it: the entity, beside what the entity's own
/// serialization leaves out and the inner writer still reads, so the entity replayed is the entity
/// written.
///
/// The entity's derived serialization skips its `scope` and `expiresAt`, which only its
/// representations write (ETSI GS CIM 009 v1.9.1 clause 4.5.4), and its typings, which no
/// representation writes and which select the `@context` it is sent with.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SpooledEntity {
    /// The entity, as its derived serialization writes it.
    entity: NgsiLdEntity,
    /// The entity's scopes.
    scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt`.
    expires_at: Option<DateTime<Utc>>,
    /// The typings of the entity templates the entity came from.
    typings: Typings,
}

// Manual because the members the entity's serialization skips move out of it, which no derive does.
impl From<NgsiLdEntity> for SpooledEntity {
    fn from(mut entity: NgsiLdEntity) -> SpooledEntity {
        SpooledEntity {
            scope: entity.scope.take(),
            expires_at: entity.expires_at.take(),
            typings: mem::take(&mut entity.typings),
            entity,
        }
    }
}

// Manual for the reason the conversion into the spool is.
impl From<SpooledEntity> for NgsiLdEntity {
    fn from(spooled: SpooledEntity) -> NgsiLdEntity {
        let SpooledEntity {
            mut entity,
            scope,
            expires_at,
            typings,
        } = spooled;
        entity.scope = scope;
        entity.expires_at = expires_at;
        entity.typings = typings;
        entity
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::broker::spooled_entity::SpooledEntity;
    use cassiopeia_ngsi_ld::{
        data_models::DataModels,
        entity::{
            NgsiLdEntity,
            name::NameBuf,
            ngsi_ld_uri::NgsiLdUri,
            scope::{NgsiLdScope, ScopeBuf},
        },
        qualified_data_model::QualifiedDataModel,
        typing::Typing,
        typings::Typings,
    };
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use std::{str::FromStr, sync::Arc};
    use vec1::vec1;

    /// A scoped, expiring entity that two templates of different typings gave.
    pub(crate) fn joined_scoped_entity() -> NgsiLdEntity {
        let mut entity = NgsiLdEntity::new("urn:ngsi-ld:Place:1".parse::<NgsiLdUri>().unwrap(), NameBuf::new("Building").unwrap().into());
        entity.scope = NgsiLdScope::from_scopes(vec![ScopeBuf::new("/Ljubljana").unwrap()]);
        entity.expires_at = Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap());
        entity.typings.join(Typings::of(Arc::new(Typing::new(
            NameBuf::new("Venue").unwrap().into(),
            DataModels::from(vec1![QualifiedDataModel::from_str("dataModel.Venue/Venue").unwrap()]),
        ))));
        entity
    }

    #[test]
    fn an_entity_read_back_from_the_spool_keeps_what_its_own_serialization_skips() {
        let entity = joined_scoped_entity();

        // The spool owns its copy of the entity, which the test keeps to compare against.
        let line = serde_json::to_string(&SpooledEntity::from(entity.clone())).unwrap();
        let replayed = NgsiLdEntity::from(serde_json::from_str::<SpooledEntity>(&line).unwrap());

        assert_eq!(replayed, entity);
    }
}
