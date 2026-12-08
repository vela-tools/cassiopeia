//! The rules that write a first mapping per NGSI-v2 entity type.
//!
//! A mapping in format v5 names each attribute as a key of its entity template, with its kind as a
//! literal, so an NGSI-v2 input needs a declaration per attribute of every type it reads. Most of
//! them follow from what a broker holds: whether an attribute is a Property, a Relationship or a
//! `GeoProperty` follows from its type, whether a name is legal from a grammar, where the observed time
//! is from the metadata. These rules write that part and say plainly, in a note, what they left to a
//! person or had to change.
//!
//! What was observed of an entity type goes in, folded one entity at a time ([`observed_types`]):
//! its ids with their service paths, and for each attribute its types, the shapes of its values and
//! its metadata. A mapping format v5 entity template, printed and read back, and the notes come out
//! ([`scaffold::scaffold`]). Nothing here reads a file, a broker or a catalog: the observation is the
//! same whether a snapshot's lines or a broker's sample were folded into it. The broker's listing of
//! its entity types is added after its sample: it names every type, counts their entities, and
//! knows of attributes no sampled entity carries, by their types alone.

pub mod attribute_kind;
pub mod attribute_reading;
pub mod coverage;
pub mod declaration_building;
pub mod entity_attributes;
pub mod entity_template;
pub mod error;
pub mod expiry;
pub mod identifier_shape;
pub mod known_from;
#[cfg(test)]
mod listed_cases;
pub mod member_naming;
pub mod member_plan;
pub mod metadata_reading;
pub mod name_allocation;
pub mod name_repair;
pub mod object_type_metadata;
pub mod observed_attribute;
pub mod observed_time;
pub mod observed_type;
pub mod observed_types;
pub mod observed_values;
pub mod percent_decoding;
pub mod record_reference;
pub mod relationship_target;
pub mod reservation;
pub mod scaffold;
pub mod scaffold_note;
pub mod scaffolded_mapping;
pub mod sub_attributes;
#[cfg(test)]
mod test_case;
#[cfg(test)]
mod test_cases;
pub mod type_naming;
pub mod type_notes;
pub mod type_request;
pub mod value_facts;
