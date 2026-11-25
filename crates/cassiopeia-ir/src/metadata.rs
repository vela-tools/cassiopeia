use crate::attribute_metadata::AttributeMetadata;
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use foldhash::fast::RandomState;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

/// One entity's attribute-level metadata, keyed by the attribute it qualifies.
///
/// The keys are attribute names a mapping declared, and every attribute of every record probes this
/// map, so it hashes with `foldhash` rather than the standard library's `SipHash`.
pub type EntityMetadata = IndexMap<NameBuf, MetadataStorage, RandomState>;

/// Metadata for one attribute, either shared across all its values or supplied per item.
///
/// Each holds the attribute's qualifiers, typed by what each is, and its sub-attributes, each a
/// [`SubAttribute`](crate::sub_attribute::SubAttribute) carrying the NGSI-LD kind it was declared
/// as, so a nested Property subclass keeps its kind (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, SmartDefault)]
pub enum MetadataStorage {
    /// Shared metadata that applies to the entire attribute.
    #[default]
    Shared(AttributeMetadata),

    /// Per-item metadata, one entry per instance of a multi-attribute, each its own.
    PerItem(Vec<AttributeMetadata>),
}

impl MetadataStorage {
    /// Builds shared metadata that applies to the whole attribute.
    #[must_use]
    pub const fn shared(metadata: AttributeMetadata) -> MetadataStorage {
        MetadataStorage::Shared(metadata)
    }

    /// Builds per-item metadata, one entry per array element of the attribute.
    #[must_use]
    pub const fn per_item(metadata: Vec<AttributeMetadata>) -> MetadataStorage {
        MetadataStorage::PerItem(metadata)
    }

    /// Returns the shared metadata map, or `None` when this is per-item storage.
    #[must_use]
    pub const fn as_shared(&self) -> Option<&AttributeMetadata> {
        match self {
            MetadataStorage::Shared(m) => Some(m),
            MetadataStorage::PerItem(_) => None,
        }
    }

    /// Returns the per-item metadata list, or `None` when this is shared storage.
    #[must_use]
    pub const fn as_per_item(&self) -> Option<&Vec<AttributeMetadata>> {
        match self {
            MetadataStorage::PerItem(v) => Some(v),
            MetadataStorage::Shared(_) => None,
        }
    }

    /// Metadata for one item at `index`: the shared value for `Shared`, or the entry at `index` for
    /// `PerItem`.
    #[must_use]
    pub fn get_for_index(&self, index: usize) -> Option<&AttributeMetadata> {
        match self {
            MetadataStorage::Shared(m) => Some(m),
            MetadataStorage::PerItem(v) => v.get(index),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute_content::AttributeContent,
        attribute_metadata::AttributeMetadata,
        metadata::MetadataStorage,
        qualifier_values::QualifierValues,
        sub_attribute::{SubAttribute, SubAttributeInstances, SubAttributes},
    };
    use cassiopeia_ngsi_ld::{
        entity::{attribute::NgsiLdAttributeKind, name::NameBuf},
        value::types::Value,
    };
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Value as JsonValue, json};

    fn entry(key: &str, value: JsonValue) -> AttributeMetadata {
        let mut map = SubAttributes::default();
        map.insert(
            NameBuf::new(key).expect("valid name"),
            SubAttributeInstances::Single(Box::new(SubAttribute::new(
                NgsiLdAttributeKind::Property,
                AttributeContent::Value(Value::try_from(value).unwrap()),
                AttributeMetadata::default(),
            ))),
        );
        AttributeMetadata::new(QualifierValues::default(), map)
    }

    #[test]
    fn default_is_an_empty_shared_map() {
        let storage = MetadataStorage::default();
        assert_eq!(storage.as_shared(), Some(&AttributeMetadata::default()));
        assert_eq!(storage.as_per_item(), None);
    }

    #[test]
    fn shared_metadata_is_returned_for_every_index() {
        let storage = MetadataStorage::shared(entry("unitCode", json!("EUR")));
        assert_eq!(storage.get_for_index(0), storage.get_for_index(9));
        assert!(storage.get_for_index(0).is_some());
    }

    #[test]
    fn two_storages_built_from_the_same_entries_compare_equal() {
        // `IndexMap` equality is contents-based and hasher-independent, so a randomly seeded hasher
        // must not make two identically built storages differ.
        let first = MetadataStorage::shared(entry("unitCode", json!("EUR")));
        let second = MetadataStorage::shared(entry("unitCode", json!("EUR")));

        assert_eq!(first, second);
        assert_ne!(first, MetadataStorage::shared(entry("unitCode", json!("KWH"))));
    }

    #[test]
    fn per_item_metadata_is_indexed_and_out_of_range_is_none() {
        let storage = MetadataStorage::per_item(vec![entry("count", json!(5)), entry("count", json!(3))]);
        assert_eq!(storage.get_for_index(1), Some(&entry("count", json!(3))));
        assert_eq!(storage.get_for_index(2), None);
        assert_eq!(storage.as_shared(), None);
    }
}
