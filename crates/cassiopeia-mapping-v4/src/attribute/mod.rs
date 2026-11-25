pub mod instance;
pub mod iterator;

use crate::{
    attribute::{instance::AttributeInstance, iterator::AttributeIterator},
    synthetic_entity::SyntheticEntity,
    target::Target,
    unread_keys::UnreadKeys,
};
use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_mapping::transformation::Transformation;
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf, value_type::ValueType};
use getset::{Getters, MutGetters};
use indexmap::IndexMap;
use langtag::LangTagBuf;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use typed_builder::TypedBuilder;

/// A mapping's attribute declarations, keyed by the NGSI-LD attribute name they produce.
pub type Attributes = IndexMap<NameBuf, Attribute>;

/// The per-language declarations of a `LanguageProperty`, keyed by BCP-47 language tag.
///
/// A `languageMap` is defined over language tags, not attribute names (ETSI GS CIM 009 v1.9.1
/// clause 4.5.18), so its keys validate as BCP-47 tags: `pt-BR` and `zh-CN` are legal keys here
/// even though they are not legal NGSI-LD attribute names.
pub type LanguageMap = IndexMap<LangTagBuf, Attribute>;

/// The attribute type produced when a mapping omits `type`.
///
/// NGSI-LD's own default for an unqualified attribute is a Property (ETSI GS CIM 009 v1.9.1
/// clause 4.5.2), so a mapping that names a source field and nothing else produces one.
const fn default_kind() -> NgsiLdAttributeKind {
    NgsiLdAttributeKind::Property
}

/// One mapping format v4 attribute declaration: either a leaf that reads source values, or a node
/// holding nested attribute declarations, or both.
///
/// Exists for mapping format v4 only, and is removed with it.
#[derive(Debug, Clone, Serialize, Deserialize, Getters, MutGetters, TypedBuilder)]
pub struct Attribute {
    /// Which NGSI-LD attribute type to build.
    #[serde(rename = "type", default = "default_kind")]
    #[builder(default = default_kind())]
    #[getset(get = "pub")]
    kind: NgsiLdAttributeKind,

    /// The conversion applied to the extracted value, when the mapping names one.
    ///
    /// Absent means the default for `kind`; loading the mapping resolves the two together into the
    /// reading it lowers to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub")]
    transformation: Option<Transformation>,

    /// The datatype of this attribute's value, written as its `valueType` member exactly as declared
    /// (ETSI GS CIM 009 v1.9.1 clause 4.5.2).
    ///
    /// The `@context` sent with the entity expands it to a datatype IRI, so a term, a compact IRI and
    /// an absolute IRI all work. Every Property kind admits one; a `LanguageProperty`'s can only be
    /// `langString` (table 5.2.32-1), and a Relationship or `ListRelationship` has none, its target
    /// type being `objectType`. A time `transformation` implies its own, which a declared one has to
    /// agree with. Each of the attribute's `instances` may declare its own in place of this one.
    #[serde(default, rename = "valueType", skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub")]
    value_type: Option<ValueType>,

    /// What may be lost bringing this attribute's geometry to the type its conversion names: the
    /// declared `transformation`, or, for a `GeoProperty` declaring none, the geometry as read.
    ///
    /// Only a conversion that reads a geometry can carry this policy; the mapping is refused at load
    /// time otherwise. Absent means lossless-only: identity, promotion to a multi-geometry, and unwrapping a
    /// multi-geometry of exactly one member all pass, and any conversion that would discard
    /// coordinates is refused. An attribute's instances share this policy, exactly as they share
    /// its `type` and `transformation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub")]
    geometry: Option<GeometryPolicy>,

    /// The template, or list of templates, producing this attribute's value. Absent on nodes that
    /// only carry nested declarations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub")]
    source: Option<JsonValue>,

    /// Nested attribute declarations, for an attribute whose value is a structured object.
    ///
    /// Mutable access exists so loading the mapping can take the keys they hold without effect.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    #[builder(default = Default::default())]
    #[getset(get = "pub", get_mut = "pub(crate)")]
    mappings: Attributes,

    /// Per-language declarations backing a `LanguageProperty`'s `languageMap`, keyed by BCP-47
    /// language tag.
    ///
    /// Mutable access exists so loading the mapping can take the keys they hold without effect.
    #[serde(default, rename = "languageMap", skip_serializing_if = "IndexMap::is_empty")]
    #[builder(default = Default::default())]
    #[getset(get = "pub", get_mut = "pub(crate)")]
    language_map: LanguageMap,

    /// A whole further entity derived from the same record, emitted alongside this one.
    ///
    /// A synthetic entity is an entity body without its own document `version`, which it shares.
    /// Loading the document keeps it only on a top-level Relationship or `ListRelationship`, the
    /// attribute that links the main entity to it, and drops it anywhere else with a warning.
    /// Lowering the document makes it an entity template of its own.
    #[serde(default, rename = "syntheticEntity", skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub")]
    synthetic_entity: Option<Box<SyntheticEntity>>,

    /// The entity a relationship attribute points at.
    ///
    /// Mutable access exists so loading the mapping can take the keys the target does not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub", get_mut = "pub(crate)")]
    target: Option<Target>,

    /// Attribute-level sub-attributes: qualifiers such as `observedAt` or `unitCode`, and any further
    /// nested attribute the spec admits.
    ///
    /// A sub-attribute is the serialization of a Property or any of its subclasses, and of a
    /// Relationship (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3), so this map may declare a
    /// nested Relationship or `ListRelationship` as readily as a nested Property, recursively, to any
    /// depth. Mutable access exists so loading the mapping can take the keys they hold without
    /// effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub", get_mut = "pub(crate)")]
    properties: Option<Attributes>,

    /// Several instances of this attribute, one per `datasetId` (ETSI GS CIM 009 v1.9.1 clause
    /// 4.5.5).
    ///
    /// When present, this attribute produces one instance per entry rather than a single value: each
    /// instance reads its own `source` and `datasetId`, sharing this attribute's `type`,
    /// `transformation`, and `properties`. Multi-attribute instances are valid on every reified
    /// attribute kind clause 4.5.5 permits (Property and its subtypes, `Relationship`, and
    /// `ListRelationship`), differing only in what each instance's `source` denotes: a value for a
    /// Property, an object-id for a Relationship, an object-id list for a `ListRelationship`. Mutable
    /// access exists so the expansion stage can compile per-instance templates in place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = Default::default())]
    #[getset(get = "pub", get_mut = "pub")]
    instances: Option<Vec<AttributeInstance>>,

    /// The keys this declaration holds that it does not read, taken out when the mapping loads so
    /// each can be warned about.
    #[serde(flatten, skip_serializing)]
    #[builder(default = Default::default(), setter(skip))]
    #[getset(get_mut = "pub(crate)")]
    unread_keys: UnreadKeys,
}

impl Attribute {
    /// The synthetic entity's mapping, for loading the document to take the keys it holds without
    /// effect.
    pub(crate) fn synthetic_entity_mut(&mut self) -> Option<&mut SyntheticEntity> {
        self.synthetic_entity.as_deref_mut()
    }

    /// Detaches the synthetic entity, returning it if one was declared.
    pub(crate) const fn take_synthetic_entity(&mut self) -> Option<Box<SyntheticEntity>> {
        self.synthetic_entity.take()
    }

    /// Walks this attribute and everything nested beneath it, depth-first.
    #[must_use]
    pub fn iter_recursive(&self) -> AttributeIterator<'_> {
        AttributeIterator::new(self)
    }

    /// The datatype one of this attribute's `instances` carries: its own `valueType`, or else the
    /// attribute's.
    #[must_use]
    pub fn instance_value_type<'a>(&'a self, instance: &'a AttributeInstance) -> Option<&'a ValueType> {
        instance.value_type().as_ref().or(self.value_type.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::Attribute;
    use cassiopeia_mapping::transformation::Transformation;
    use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, value_type::ValueType};
    use langtag::LangTagBuf;
    use pretty_assertions::assert_eq;

    fn parse(document: &str) -> Attribute {
        serde_json5::from_str(document).unwrap()
    }

    #[test]
    fn an_attribute_without_a_type_becomes_a_property() {
        let attribute = parse(r#"{"source": "{{ temperature }}"}"#);

        assert_eq!(attribute.kind(), &NgsiLdAttributeKind::Property);
    }

    #[test]
    fn the_attribute_type_is_read_from_its_ngsi_ld_token() {
        let attribute = parse(r#"{"type": "GeoProperty", "transformation": "point"}"#);

        assert_eq!(attribute.kind(), &NgsiLdAttributeKind::GeoProperty);
        assert_eq!(attribute.transformation(), &Some(Transformation::Point));
    }

    #[test]
    fn nested_mappings_are_read() {
        let attribute = parse(r#"{"mappings": {"city": {"source": "{{ city }}"}}}"#);

        assert_eq!(attribute.mappings().len(), 1);
    }

    #[test]
    fn the_recursive_walk_visits_nested_mappings_language_maps_and_properties() {
        let attribute = parse(
            r#"{
                "mappings": {"a": {"source": "{{ a }}"}},
                "languageMap": {"en": {"source": "{{ en }}"}},
                "properties": {"observedAt": {"source": "{{ t }}"}}
            }"#,
        );

        assert_eq!(attribute.iter_recursive().count(), 4);
    }

    #[test]
    fn an_attribute_name_that_is_not_a_valid_ngsi_ld_name_is_rejected() {
        assert!(serde_json5::from_str::<Attribute>(r#"{"mappings": {"9bad": {"source": "{{ a }}"}}}"#).is_err());
    }

    #[test]
    fn a_language_map_accepts_region_qualified_tags_that_are_not_valid_attribute_names() {
        // `pt-BR` and `zh-CN` are legal BCP-47 tags but illegal NGSI-LD attribute names; a
        // languageMap is keyed by tag, so both must parse (ETSI GS CIM 009 v1.9.1 clause 4.5.18).
        let attribute = parse(r#"{"type": "LanguageProperty", "languageMap": {"pt-BR": {"source": "{{ pt }}"}, "zh-CN": {"source": "{{ zh }}"}}}"#);

        let tags: Vec<&str> = attribute.language_map().keys().map(LangTagBuf::as_str).collect();
        assert_eq!(tags, ["pt-BR", "zh-CN"]);
    }

    #[test]
    fn a_language_map_key_that_is_not_a_valid_language_tag_is_rejected() {
        assert!(serde_json5::from_str::<Attribute>(r#"{"type": "LanguageProperty", "languageMap": {"123": {"source": "{{ a }}"}}}"#).is_err());
    }

    #[test]
    fn a_synthetic_entity_is_read_without_a_version_of_its_own() {
        let attribute = parse(
            r#"{
                "type": "Relationship",
                "syntheticEntity": {
                    "dataModel": "dataModel.Hl7/Organization",
                    "identity": {"entityName": "Owner"},
                    "attributes": {"name": {"source": "Owner"}}
                }
            }"#,
        );

        let synthetic = attribute.synthetic_entity().as_ref().expect("synthetic entity is present");
        assert_eq!(synthetic.version(), &None);
        assert_eq!(synthetic.data_model().entity_type().as_str(), "Organization");
    }

    #[test]
    fn a_declared_value_type_is_read_next_to_the_type() {
        let attribute = parse(r#"{"source": "{{ address }}", "valueType": "PostalAddress"}"#);

        assert_eq!(attribute.value_type().as_ref().map(ValueType::as_str), Some("PostalAddress"));
    }

    #[test]
    fn a_value_type_that_can_never_expand_to_an_iri_is_rejected() {
        assert!(serde_json5::from_str::<Attribute>(r#"{"source": "{{ a }}", "valueType": "@id"}"#).is_err());
        assert!(serde_json5::from_str::<Attribute>(r#"{"source": "{{ a }}", "valueType": ""}"#).is_err());
    }

    #[test]
    fn an_instance_carries_its_own_value_type_or_else_the_attribute_one() {
        let attribute = parse(
            r#"{
                "valueType": "String",
                "instances": [
                    {"source": "{{ a }}"},
                    {"source": "{{ b }}", "valueType": "PostalAddress"}
                ]
            }"#,
        );

        let instances = attribute.instances().as_ref().expect("instances are present");
        assert_eq!(attribute.instance_value_type(&instances[0]).map(ValueType::as_str), Some("String"));
        assert_eq!(attribute.instance_value_type(&instances[1]).map(ValueType::as_str), Some("PostalAddress"));
    }
}
