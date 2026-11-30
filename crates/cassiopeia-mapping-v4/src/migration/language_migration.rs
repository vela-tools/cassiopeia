//! The `languageMap` of a lowered v4 document in mapping format v5: each declared entry read as
//! text, and a map read whole as it is.

use crate::migration::{
    entity_migration::EntityMigration,
    value_migration::{EMPTIED_CAUSE, NULL_SOURCE_CAUSE, PartsMerge},
};
use cassiopeia_mapping::{
    document::{
        language_property_declaration::{LanguageMapDeclaration, LanguageValue},
        member_declaration::MemberDeclaration,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
    },
    refusal::declaration_path::DeclarationPath,
    template::{TemplateSource, filter::direct_filter::DirectFilter, source_rewrite::with_trailing_filter},
};
use cassiopeia_ngsi_ld::entity::{attribute::language_key::LanguageKey, name::NameBuf};
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// Why a `languageMap` entry or map of another shape is left out.
const LANGUAGE_SHAPE_CAUSE: &str = "the `languageMap` is not built from templates keyed by language tag, which is all v5 reads one from";

impl EntityMigration<'_> {
    /// The v5 `languageMap` at `path` the lowered `value` converts to: each declared entry read as
    /// text, a whole map as it is, and members built one by one as entries. A map with no entry
    /// left is `None`, listed as dropped: v4 writes no `languageMap` without an entry, and v5
    /// refuses to declare one.
    pub(crate) fn language_value(&mut self, path: &DeclarationPath, value: &LanguageValue<Written>) -> Option<LanguageValue<Written>> {
        match value {
            LanguageValue::Map(entries) => {
                let built = entries
                    .iter()
                    .filter_map(|(language, entry)| {
                        let entry = self.language_entry(&path.key(language.as_str()), entry)?;
                        // The migrated document owns its language keys, apart from the lowered one.
                        Some((language.clone(), entry))
                    })
                    .collect::<LanguageMapDeclaration<Written>>();
                if built.is_empty() {
                    self.log.dropped(path, EMPTIED_CAUSE.to_owned());
                    return None;
                }
                Some(LanguageValue::Map(built))
            }
            LanguageValue::Whole(ValueDeclaration::Structured(StructuredValue::Template(template))) => Some(LanguageValue::Whole(
                ValueDeclaration::Structured(StructuredValue::Template(self.templates.value(template))),
            )),
            LanguageValue::Whole(ValueDeclaration::Parts(parts)) => self
                .parts(path, parts, PartsMerge::Joined)
                .map(|value| LanguageValue::Whole(ValueDeclaration::from(value))),
            LanguageValue::Whole(ValueDeclaration::Members(members)) => self.language_members(path, members),
            LanguageValue::Whole(ValueDeclaration::Structured(StructuredValue::Literal(_) | StructuredValue::Object(_) | StructuredValue::Array(_))) => {
                self.log.changed(path, LANGUAGE_SHAPE_CAUSE.to_owned());
                None
            }
        }
    }

    /// The text of one declared `languageMap` entry at `path`: one expression read as text by an
    /// `as_string` filter, other text as written, a literal as its JSON text.
    fn language_entry(&mut self, path: &DeclarationPath, entry: &ValueDeclaration<Written>) -> Option<ValueDeclaration<Written>> {
        match entry {
            ValueDeclaration::Structured(StructuredValue::Template(template)) => {
                let template = self.templates.template(template);
                Some(ValueDeclaration::Structured(StructuredValue::Template(
                    with_trailing_filter(&template, DirectFilter::AsString).unwrap_or(template),
                )))
            }
            ValueDeclaration::Structured(StructuredValue::Literal(JsonValue::Null)) => {
                self.log.dropped(path, NULL_SOURCE_CAUSE.to_owned());
                None
            }
            ValueDeclaration::Structured(StructuredValue::Literal(literal)) => {
                Some(ValueDeclaration::Structured(StructuredValue::Template(TemplateSource::new(match literal {
                    JsonValue::String(text) => text.to_owned(),
                    JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_) => literal.to_string(),
                }))))
            }
            ValueDeclaration::Parts(parts) => self.parts(path, parts, PartsMerge::Joined).map(ValueDeclaration::from),
            ValueDeclaration::Members(_) | ValueDeclaration::Structured(StructuredValue::Object(_) | StructuredValue::Array(_)) => {
                self.log.changed(path, LANGUAGE_SHAPE_CAUSE.to_owned());
                None
            }
        }
    }

    /// The `languageMap` nested v4 `mappings` at `path` build one language at a time, or `None`, listed
    /// as changed, when a member is named by no language tag or is no text, and as dropped when no
    /// entry is left.
    fn language_members(&mut self, path: &DeclarationPath, members: &IndexMap<NameBuf, MemberDeclaration<Written>>) -> Option<LanguageValue<Written>> {
        let mut entries = LanguageMapDeclaration::new();
        for (name, member) in members {
            let (Ok(language), MemberDeclaration::Property(property)) = (LanguageKey::new(name.as_str()), member) else {
                self.log.changed(path, LANGUAGE_SHAPE_CAUSE.to_owned());
                return None;
            };
            if let Some(entry) = self.language_entry(&path.key(name.as_str()), property.value()) {
                entries.insert(language, entry);
            }
        }
        if entries.is_empty() {
            self.no_member_left(path, members.len());
            return None;
        }
        Some(LanguageValue::Map(entries))
    }
}
