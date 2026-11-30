use crate::{
    reader::Reader,
    template_text::{TemplateRole, template},
};
use cassiopeia_mapping::{
    document::{
        language_property_declaration::{LanguageMapDeclaration, LanguageValue},
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
    },
    error::Result,
    refusal::{declaration_path::DeclarationPath, json_shape::JsonShape, refusal_reason::RefusalReason},
};
use cassiopeia_ngsi_ld::entity::attribute::language_key::LanguageKey;
use serde_json::Value as JsonValue;

/// Reads the `languageMap` at `path`: one template for the whole map, or an object of language tag,
/// or `@none`, to the template of the entry's text, or an array of templates for several strings in
/// one language (ETSI GS CIM 009 v1.9.1 Table 5.2.32-1, clause 4.5.18.2).
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) for a key
/// that is no language tag and not `@none`, for an entry of another shape, and for an empty map or an
/// empty array of templates, which never give a text.
pub(crate) fn read_language_map(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue) -> Result<LanguageValue<Written>> {
    match value {
        JsonValue::String(text) => Ok(LanguageValue::Whole(ValueDeclaration::Structured(StructuredValue::Template(template(
            reader,
            path,
            text,
            TemplateRole::Member,
        )?)))),
        JsonValue::Object(entries) if entries.is_empty() => Err(reader.refuse(path, RefusalReason::EmptyLiteral)),
        JsonValue::Object(entries) => {
            let mut map = LanguageMapDeclaration::new();
            for (key, entry) in entries {
                let entry_path = path.key(&key);
                let language = LanguageKey::new(&key).map_err(|source| reader.refuse(&entry_path, RefusalReason::LanguageKey(source)))?;
                map.insert(language, entry_value(reader, &entry_path, entry)?);
            }
            Ok(LanguageValue::Map(map))
        }
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_)) => Err(reader.refuse(
            path,
            RefusalReason::LanguageEntryShape {
                found: JsonShape::from(&other),
            },
        )),
    }
}

/// The value of the entry at `path`: one template, or an array of them.
fn entry_value(reader: &Reader<'_>, path: &DeclarationPath, entry: JsonValue) -> Result<ValueDeclaration<Written>> {
    match entry {
        JsonValue::String(text) => Ok(ValueDeclaration::Structured(StructuredValue::Template(template(
            reader,
            path,
            text,
            TemplateRole::Member,
        )?))),
        JsonValue::Array(items) if items.is_empty() => Err(reader.refuse(path, RefusalReason::EmptyLiteral)),
        JsonValue::Array(items) => Ok(ValueDeclaration::Structured(StructuredValue::Array(
            items
                .into_iter()
                .enumerate()
                .map(|(index, item)| {
                    let item_path = path.element(index);
                    match item {
                        JsonValue::String(text) => Ok(StructuredValue::Template(template(reader, &item_path, text, TemplateRole::Member)?)),
                        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => Err(reader
                            .refuse(
                                &item_path,
                                RefusalReason::LanguageEntryShape {
                                    found: JsonShape::from(&other),
                                },
                            )),
                    }
                })
                .collect::<Result<Vec<StructuredValue<Written>>>>()?,
        ))),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Object(_)) => Err(reader.refuse(
            path,
            RefusalReason::LanguageEntryShape {
                found: JsonShape::from(&other),
            },
        )),
    }
}
