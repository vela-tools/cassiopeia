use crate::{
    attribute::{Attribute, Attributes},
    conversion_resolution::resolve,
    entity_members::EntityMembers,
    identity::Identity,
    ignored_key::IgnoredKey,
    ignored_keys,
    instance_placement,
    reserved_names,
    scope::Scope,
    value_type_placement,
    version::Version,
};
use cassiopeia_mapping::{
    error::{MappingError, Result},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::data_model::DataModel;
use getset::{Getters, MutGetters};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A mapping format v4 document: the declaration of how one source record becomes one NGSI-LD
/// entity, and the synthetic entities its relationships declare.
///
/// `deny_unknown_fields` makes a misplaced or misspelled top-level key a load error: a key the
/// document does not recognise would otherwise be dropped without a trace, and whatever it declared
/// (a scope, for one) would silently vanish from every entity the mapping produces.
///
/// Exists for mapping format v4 only, and is removed with it.
#[derive(Debug, Clone, Serialize, Deserialize, Getters, MutGetters)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// The document format version.
    #[getset(get = "pub")]
    version: Version,

    /// The Smart Data Model this mapping targets.
    #[serde(rename = "dataModel")]
    #[getset(get = "pub")]
    data_model: DataModel,

    /// How the entity's identity is derived from a record.
    #[getset(get = "pub")]
    identity: Identity,

    /// The optional scope declaration, resolved per record into the entity's `scope` member (ETSI
    /// GS CIM 009 v1.9.1 clause 4.18).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[getset(get = "pub")]
    scope: Option<Scope>,

    /// The optional entity `expiresAt` declaration, resolved per record into the entity's
    /// `expiresAt` member (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    ///
    /// The key is spelled in camelCase like the rest of the document's own keys (`dataModel`,
    /// `entityName`), not in Cassiopeia's internal `snake_case`.
    #[serde(default, rename = "expiresAt", skip_serializing_if = "Option::is_none")]
    #[getset(get = "pub")]
    expires_at: Option<TemplateSource>,

    /// The attribute declarations.
    ///
    /// Mutable access exists so loading the mapping can take the keys the declarations hold
    /// without effect.
    #[getset(get = "pub", get_mut = "pub(crate)")]
    attributes: Attributes,

    /// The keys the document declares that loading it ignored, in document order, so the run can
    /// warn about each before it reads a record. A synthetic entity's are gathered into the
    /// document's, named by the attribute declaring it.
    #[serde(skip)]
    #[getset(get = "pub")]
    ignored_keys: Vec<IgnoredKey>,
}

impl Mapping {
    /// Declares a mapping, checking each attribute as a document's are checked.
    ///
    /// The keys the attributes hold without effect are taken out into
    /// [`ignored_keys`](Mapping::ignored_keys), and a `syntheticEntity` no entity is written from is
    /// dropped, as when a document is parsed.
    ///
    /// # Errors
    /// Returns [`MappingError::ReservedAttributeName`] when an attribute of the entity, or of a
    /// `syntheticEntity`, takes a name NGSI-LD reserves, a [`MappingError`] when a declaration below
    /// the top level declares `instances` (see [`instance_placement::check`]), or when an attribute
    /// declares a conversion that cannot run (see [`resolve`]).
    pub fn new(version: Version, data_model: DataModel, identity: Identity, members: EntityMembers, mut attributes: Attributes) -> Result<Mapping> {
        let ignored_keys = ignored_keys::take(&mut attributes);
        reserved_names::check(&attributes)?;
        instance_placement::check(&attributes)?;
        resolve(&attributes)?;
        let EntityMembers { scope, expires_at } = members;
        Ok(Mapping {
            version,
            data_model,
            identity,
            scope,
            expires_at,
            attributes,
            ignored_keys,
        })
    }

    /// Parses a mapping document held in memory and checks it. `origin` names the document in error
    /// messages.
    ///
    /// A key a declaration below the top level does not read, and a key that has no effect where it
    /// is declared, does not refuse the document: each is taken out into
    /// [`ignored_keys`](Mapping::ignored_keys), and a `syntheticEntity` no entity is written from is
    /// dropped.
    ///
    /// # Errors
    /// Returns a [`MappingError`] when the document cannot be parsed, names an attribute of the entity
    /// or of a `syntheticEntity` after a name NGSI-LD reserves, declares `instances` below the top
    /// level, declares a `valueType` where none can be written, or declares an attribute that cannot
    /// run.
    pub fn from_json5(content: &str, origin: &Path) -> Result<Mapping> {
        let mut mapping: Mapping = serde_json5::from_str(content).map_err(|source| MappingError::Parse {
            path: origin.to_path_buf(),
            source,
        })?;
        mapping.ignored_keys = ignored_keys::take(mapping.attributes_mut());
        reserved_names::check(mapping.attributes())?;
        instance_placement::check(mapping.attributes())?;
        value_type_placement::check(mapping.attributes())?;
        resolve(mapping.attributes())?;

        Ok(mapping)
    }

    /// Every attribute declared anywhere in this mapping, nested ones included.
    pub fn iter_all_attributes(&self) -> impl Iterator<Item = &Attribute> {
        self.attributes.values().flat_map(Attribute::iter_recursive)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute::Attribute,
        entity_members::EntityMembers,
        identity::Identity,
        ignored_key::{IgnoredKeyKind, IneffectiveKey},
        mapping::Mapping,
        scope::Scope,
        version::Version,
    };
    use cassiopeia_mapping::{error::MappingError, template::TemplateSource};
    use cassiopeia_ngsi_ld::{data_model::DataModel, entity::name::NameBuf};
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::path::Path;

    const SCOPED: &str = r#"{
        version: "v4",
        dataModel: "dataModel.Environment/AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        scope: "/test",
        attributes: {
            temperature: { source: "{{ temperature }}", transformation: "float" },
        },
    }"#;

    const UNSCOPED: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { temperature: { source: "{{ temperature }}" } },
    }"#;

    fn parse(document: &str) -> Mapping {
        Mapping::from_json5(document, Path::new("test.json5")).unwrap()
    }

    #[test]
    fn reads_the_version_and_data_model() {
        let mapping = parse(SCOPED);

        assert_eq!(mapping.version(), &Version::V4);
        assert_eq!(mapping.data_model().entity_type().as_str(), "AirQualityObserved");
    }

    #[test]
    fn walks_every_attribute_including_nested_ones() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            attributes: {
                address: { mappings: { city: { source: "{{ city }}" }, street: { source: "{{ street }}" } } },
            },
        }"#;

        assert_eq!(parse(document).iter_all_attributes().count(), 3);
    }

    #[test]
    fn a_missing_version_is_rejected() {
        let document = r#"{
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            attributes: {},
        }"#;

        assert!(Mapping::from_json5(document, Path::new("test.json5")).is_err());
    }

    #[test]
    fn a_superseded_version_is_rejected() {
        let document = r#"{
            version: "v3",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            attributes: {},
        }"#;

        assert!(Mapping::from_json5(document, Path::new("test.json5")).is_err());
    }

    #[test]
    fn a_superseded_urn_identity_is_rejected() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}", urn: "something" },
            attributes: {},
        }"#;

        assert!(Mapping::from_json5(document, Path::new("test.json5")).is_err());
    }

    #[test]
    fn reads_a_single_scope_declared_beside_the_identity() {
        assert_eq!(parse(SCOPED).scope(), &Some(Scope::Single(TemplateSource::new("/test"))));
    }

    #[test]
    fn reads_a_list_of_scopes_declared_beside_the_identity() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            scope: ["/{{ country }}", "/{{ city }}"],
            attributes: {},
        }"#;

        assert_eq!(
            parse(document).scope(),
            &Some(Scope::Multiple(vec![TemplateSource::new("/{{ country }}"), TemplateSource::new("/{{ city }}")]))
        );
    }

    #[test]
    fn scope_is_optional() {
        assert_eq!(parse(UNSCOPED).scope(), &None);
    }

    #[test]
    fn an_expires_at_template_declared_beside_the_identity_is_read() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            expiresAt: "{{ until }}",
            attributes: {},
        }"#;

        assert_eq!(parse(document).expires_at(), &Some(TemplateSource::new("{{ until }}")));
    }

    #[test]
    fn an_expires_at_is_optional() {
        assert_eq!(parse(UNSCOPED).expires_at(), &None);
    }

    #[test]
    fn an_expires_at_declared_inside_the_identity_is_rejected() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}", expiresAt: "{{ until }}" },
            attributes: {},
        }"#;

        assert!(matches!(
            Mapping::from_json5(document, Path::new("test.json5")),
            Err(MappingError::Parse { .. })
        ));
    }

    #[test]
    fn a_scope_declared_inside_the_identity_is_rejected() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}", scope: "/test" },
            attributes: {},
        }"#;

        assert!(matches!(
            Mapping::from_json5(document, Path::new("test.json5")),
            Err(MappingError::Parse { .. })
        ));
    }

    #[test]
    fn an_unknown_top_level_key_is_rejected() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            scopes: "/test",
            attributes: {},
        }"#;

        assert!(matches!(
            Mapping::from_json5(document, Path::new("test.json5")),
            Err(MappingError::Parse { .. })
        ));
    }

    #[test]
    fn a_declared_scope_serializes_beside_the_identity() {
        let mapping = Mapping::new(
            Version::V4,
            "Sensor".parse::<DataModel>().unwrap(),
            Identity::new(TemplateSource::new("S-{{ id }}")),
            EntityMembers {
                scope: Some(Scope::Single(TemplateSource::new("/test"))),
                expires_at: None,
            },
            IndexMap::new(),
        )
        .unwrap();

        assert_eq!(
            serde_json::to_value(&mapping).unwrap(),
            json!({
                "version": "v4",
                "dataModel": "Sensor",
                "identity": { "entityName": "S-{{ id }}" },
                "scope": "/test",
                "attributes": {},
            })
        );
    }

    #[test]
    fn an_absent_scope_is_left_out_of_the_wire_form() {
        let mapping = Mapping::new(
            Version::V4,
            "Sensor".parse::<DataModel>().unwrap(),
            Identity::new(TemplateSource::new("S-{{ id }}")),
            EntityMembers::default(),
            IndexMap::new(),
        )
        .unwrap();

        assert!(serde_json::to_value(&mapping).unwrap().get("scope").is_none());
    }

    #[test]
    fn a_declared_expires_at_round_trips_through_the_constructor_and_the_wire_form() {
        let mapping = Mapping::new(
            Version::V4,
            "Sensor".parse::<DataModel>().unwrap(),
            Identity::new(TemplateSource::new("S-{{ id }}")),
            EntityMembers {
                scope: None,
                expires_at: Some(TemplateSource::new("{{ until }}")),
            },
            IndexMap::new(),
        )
        .unwrap();

        assert_eq!(mapping.expires_at(), &Some(TemplateSource::new("{{ until }}")));
        assert_eq!(
            serde_json::to_value(&mapping).unwrap(),
            json!({
                "version": "v4",
                "dataModel": "Sensor",
                "identity": { "entityName": "S-{{ id }}" },
                "expiresAt": "{{ until }}",
                "attributes": {},
            })
        );
    }

    #[test]
    fn a_document_declaring_instances_on_a_sub_attribute_is_refused_naming_its_path() {
        let document = r#"{
            version: "v4",
            dataModel: "Thing",
            identity: { entityName: "{{ id }}" },
            attributes: {
                temperature: {
                    source: "{{ t }}",
                    transformation: "float",
                    properties: {
                        accuracy: {
                            transformation: "float",
                            instances: [
                                { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:a" } } },
                                { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:b" } } },
                            ],
                        },
                        where: {
                            type: "GeoProperty",
                            instances: [
                                { source: "{{ p1 }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:a" } } },
                                { source: "{{ p2 }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:b" } } },
                            ],
                        },
                    },
                },
            },
        }"#;

        let error = Mapping::from_json5(document, Path::new("m.json5")).unwrap_err();

        assert!(matches!(error, MappingError::InstancesBelowTopLevel { .. }));
        assert!(
            error
                .to_string()
                .starts_with("Attribute `temperature.accuracy` declares `instances`, which only a top-level attribute can")
        );
    }

    #[test]
    fn a_declared_mapping_with_instances_on_a_sub_attribute_is_refused() {
        let temperature: Attribute =
            serde_json5::from_str(r#"{ source: "{{ t }}", properties: { accuracy: { instances: [{ source: "{{ a }}" }, { source: "{{ b }}" }] } } }"#).unwrap();
        let attributes = IndexMap::from([(NameBuf::new("temperature").unwrap(), temperature)]);

        let result = Mapping::new(
            Version::V4,
            "Sensor".parse::<DataModel>().unwrap(),
            Identity::new(TemplateSource::new("S-{{ id }}")),
            EntityMembers::default(),
            attributes,
        );

        assert!(matches!(result, Err(MappingError::InstancesBelowTopLevel { attribute }) if attribute.to_string() == "temperature.accuracy"));
    }

    #[test]
    fn a_declared_mapping_with_an_attribute_named_after_an_entity_member_is_refused() {
        let kind: Attribute = serde_json5::from_str(r#"{ source: "{{ kind }}" }"#).unwrap();
        let attributes = IndexMap::from([(NameBuf::new("type").unwrap(), kind)]);

        let result = Mapping::new(
            Version::V4,
            "Device".parse::<DataModel>().unwrap(),
            Identity::new(TemplateSource::new("{{ id }}")),
            EntityMembers::default(),
            attributes,
        );

        assert!(matches!(result, Err(MappingError::ReservedAttributeName { attribute, .. }) if attribute.as_str() == "type"));
    }

    #[test]
    fn a_declared_mapping_drops_a_synthetic_entity_on_a_property_naming_the_attribute() {
        let maker: Attribute = serde_json5::from_str(
            r#"{ source: "{{ maker }}", syntheticEntity: { dataModel: "Organization", identity: { entityName: "{{ maker }}" }, attributes: {} } }"#,
        )
        .unwrap();
        let attributes = IndexMap::from([(NameBuf::new("manufacturer").unwrap(), maker)]);

        let mapping = Mapping::new(
            Version::V4,
            "Device".parse::<DataModel>().unwrap(),
            Identity::new(TemplateSource::new("{{ id }}")),
            EntityMembers::default(),
            attributes,
        )
        .unwrap();

        assert!(mapping.attributes()[0].synthetic_entity().is_none());
        assert_eq!(
            mapping.ignored_keys().iter().map(|ignored| ignored.site().to_string()).collect::<Vec<_>>(),
            ["`manufacturer`"]
        );
        assert!(matches!(
            mapping.ignored_keys()[0].kind(),
            IgnoredKeyKind::WithoutEffect(IneffectiveKey::SyntheticEntity)
        ));
    }

    #[test]
    fn a_document_declaring_instances_on_a_top_level_attribute_loads() {
        let document = r#"{
            version: "v4",
            dataModel: "Thing",
            identity: { entityName: "{{ id }}" },
            attributes: {
                temperature: {
                    transformation: "float",
                    instances: [
                        { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:a" } } },
                        { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:dataset:b" } } },
                    ],
                },
            },
        }"#;

        assert_eq!(parse(document).attributes().len(), 1);
    }
}
