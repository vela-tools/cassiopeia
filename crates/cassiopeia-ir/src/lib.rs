//! Intermediate representation carried between Cassiopeia's pipeline stages.
//!
//! A source payload becomes a [`record::Record`], is resolved into a
//! [`fragment::Fragment`], and finally an [`entity::Entity`] ready for NGSI-LD
//! serialization. [`mapped::Mapped`] pairs any of these with the entity template
//! that governs it, and [`payload`] models the collector/profiler hand-off.

pub mod assembled_entity;
pub mod attribute_content;
pub mod attribute_metadata;
pub mod attribute_owners;
pub mod dataset_id_value;
pub mod entity;
pub mod entity_relationships;
pub mod entity_site;
pub mod error;
pub mod fragment;
pub mod instance_index;
pub mod instance_name;
pub mod kept_record;
pub mod mapped;
pub mod metadata;
pub mod observed_records;
pub mod path_step;
pub mod payload;
pub mod payload_origin;
pub mod qualifier_values;
pub mod record;
pub mod relationship_key;
pub mod relationship_key_error;
pub mod relationship_object;
pub mod relationship_path;
pub mod relationships;
pub mod resolved_attribute;
pub mod resolved_instance;
pub mod shared_record;
pub mod sited;
pub mod sited_ref;
pub mod source_position;
pub mod sub_attribute;
