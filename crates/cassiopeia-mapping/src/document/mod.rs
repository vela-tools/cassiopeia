//! The mapping model as a document declares it: entity templates whose attributes are typed by
//! their NGSI-LD attribute type, each holding only what that type's specification table lists.
//!
//! Every declaration is defined over its [`TemplateForm`](template_form::TemplateForm), so the
//! same types hold a document as written and, once compiled, the model every pipeline stage reads.

pub mod attribute_declaration;
pub mod attribute_instances;
pub mod coordinate_reading;
pub mod dataset_id_declaration;
pub mod each_declaration;
pub mod entity_label;
pub mod entity_template;
pub mod geo_property_declaration;
pub mod invalid_entity_label;
pub mod item_binding;
pub mod item_source;
pub mod json_property_declaration;
pub mod language_map_reading;
pub mod language_property_declaration;
pub mod list_property_declaration;
pub mod list_relationship_declaration;
pub mod mapping_document;
pub mod member_declaration;
pub mod member_name;
pub mod object_list_declaration;
pub mod property_declaration;
pub mod qualifiers;
pub mod relationship_declaration;
pub mod relationship_objects;
pub mod scope_declaration;
pub mod structured_value;
pub mod template_form;
pub mod v4_declarer;
pub mod value_declaration;
pub mod value_part;
pub mod vocab_property_declaration;
pub mod vocab_template;
