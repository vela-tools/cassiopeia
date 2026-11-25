use crate::document::{
    attribute_declaration::SubAttributes,
    language_map_reading::LanguageMapReading,
    qualifiers::Qualifiers,
    template_form::TemplateForm,
    value_declaration::ValueDeclaration,
};
use cassiopeia_ngsi_ld::entity::{attribute::language_key::LanguageKey, value_type::ValueType};
use derive_where::derive_where;
use getset::Getters;
use indexmap::IndexMap;
use typed_builder::TypedBuilder;

/// The entries of a `languageMap` declared one language at a time, keyed by BCP-47 language tag or
/// `@none` (ETSI GS CIM 009 v1.9.1 clause 4.5.18), each read as localized text.
pub type LanguageMapDeclaration<F> = IndexMap<LanguageKey, ValueDeclaration<F>>;

/// What a `LanguageProperty`'s `languageMap` is read from.
#[derive_where(Debug, Clone, PartialEq)]
pub enum LanguageValue<F: TemplateForm> {
    /// One entry per language, each read as text; an entry that reads no text is left out.
    Map(LanguageMapDeclaration<F>),
    /// One value read whole as the map: an object of text keyed by language tag, or its JSON text.
    Whole(ValueDeclaration<F>),
}

/// A `LanguageProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.32-1).
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct LanguagePropertyDeclaration<F: TemplateForm> {
    /// What the `languageMap` is read from.
    value: LanguageValue<F>,
    /// How the text of its entries is read.
    reading: LanguageMapReading,
    /// The datatype of the value, written as its `valueType` member exactly as declared; only
    /// `langString` is checked to agree.
    #[builder(default)]
    value_type: Option<ValueType>,
    /// The `datasetId`, `observedAt` and `expiresAt` of the value.
    #[builder(default)]
    qualifiers: Qualifiers<F>,
    /// The sub-attributes, each an attribute of its own.
    #[builder(default)]
    sub_attributes: SubAttributes<F>,
}
