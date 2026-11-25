use crate::document::{
    geo_property_declaration::GeoPropertyValue,
    json_property_declaration::JsonPropertyValue,
    language_property_declaration::LanguageValue,
    list_property_declaration::ListPropertyValue,
    property_declaration::PropertyValue,
    template_form::TemplateForm,
    vocab_property_declaration::VocabPropertyValue,
};
use derive_where::derive_where;

/// One member of a structured value, read as the value of the attribute type it names.
///
/// A member is one JSON member of the value holding it, not an attribute, so it has no qualifiers,
/// no sub-attributes and no `valueType`; and a relationship, whose object is a link rather than a
/// value, is no member.
#[derive_where(Debug, Clone, PartialEq)]
pub enum MemberDeclaration<F: TemplateForm> {
    /// A member read as a `Property` reads its value.
    Property(PropertyValue<F>),
    /// A member read as a `GeoProperty` reads its geometry.
    GeoProperty(GeoPropertyValue<F>),
    /// A member read as a `LanguageProperty` reads its `languageMap`.
    LanguageProperty(LanguageValue<F>),
    /// A member read as a `VocabProperty` reads its `vocab`.
    VocabProperty(VocabPropertyValue<F>),
    /// A member read as a `ListProperty` reads its `valueList`.
    ListProperty(ListPropertyValue<F>),
    /// A member read as a `JsonProperty` reads its `json`.
    JsonProperty(JsonPropertyValue<F>),
}
