use crate::{attribute::Attributes, identity::Identity, scope::Scope, version::Version};
use cassiopeia_mapping::template::TemplateSource;
use cassiopeia_ngsi_ld::data_model::DataModel;
use getset::{Getters, MutGetters};
use serde::{Deserialize, Serialize};

/// A further entity a mapping format v4 relationship declares as its `syntheticEntity`, produced
/// from the same record as the entity the mapping describes.
///
/// It is written as the body of a mapping document without the document's own `version`, which it
/// shares; a body that names a version is read as one, so an unsupported version is still refused.
///
/// Exists for mapping format v4 only, and is removed with it.
#[derive(Debug, Clone, Serialize, Deserialize, Getters, MutGetters)]
#[serde(deny_unknown_fields)]
pub struct SyntheticEntity {
    /// The format version, when the body names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[getset(get = "pub")]
    version: Option<Version>,

    /// The Smart Data Model the entity follows.
    #[serde(rename = "dataModel")]
    #[getset(get = "pub")]
    data_model: DataModel,

    /// How the entity's identity is derived from a record.
    #[getset(get = "pub")]
    identity: Identity,

    /// The optional scope declaration (ETSI GS CIM 009 v1.9.1 clause 4.18).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[getset(get = "pub")]
    scope: Option<Scope>,

    /// The optional entity `expiresAt` declaration (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    #[serde(default, rename = "expiresAt", skip_serializing_if = "Option::is_none")]
    #[getset(get = "pub")]
    expires_at: Option<TemplateSource>,

    /// The attribute declarations.
    ///
    /// Mutable access exists so loading the mapping can take the keys the declarations hold
    /// without effect.
    #[getset(get = "pub", get_mut = "pub(crate)")]
    attributes: Attributes,
}

#[cfg(test)]
mod tests {
    use crate::{synthetic_entity::SyntheticEntity, version::Version};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_body_without_a_version_is_a_synthetic_entity() {
        let synthetic: SyntheticEntity = serde_json::from_str(
            r#"{"dataModel": "dataModel.Hl7/Organization", "identity": {"entityName": "Owner"}, "attributes": {"name": {"source": "Owner"}}}"#,
        )
        .unwrap();

        assert_eq!(synthetic.version(), &None);
        assert_eq!(synthetic.data_model().entity_type().as_str(), "Organization");
    }

    #[test]
    fn a_body_naming_the_version_keeps_it_and_one_naming_another_is_refused() {
        let synthetic: SyntheticEntity =
            serde_json::from_str(r#"{"version": "v4", "dataModel": "Organization", "identity": {"entityName": "Owner"}, "attributes": {}}"#).unwrap();

        assert_eq!(synthetic.version(), &Some(Version::V4));
        assert!(
            serde_json::from_str::<SyntheticEntity>(r#"{"version": "v3", "dataModel": "Organization", "identity": {"entityName": "Owner"}, "attributes": {}}"#)
                .is_err()
        );
    }

    #[test]
    fn a_key_the_body_does_not_read_is_refused() {
        assert!(
            serde_json::from_str::<SyntheticEntity>(r#"{"dataModel": "Organization", "identity": {"entityName": "Owner"}, "attributes": {}, "scopes": "/x"}"#)
                .is_err()
        );
    }
}
