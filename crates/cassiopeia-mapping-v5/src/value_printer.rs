use crate::{
    one_or_more::one_or_more,
    print_error::{PrintError, UnprintableConstruct},
    uri_printer::uri_text,
};
use cassiopeia_mapping::{
    conversion::value_reading::IdentifierReading,
    document::{
        language_property_declaration::LanguageValue,
        member_name::MemberName,
        structured_value::StructuredValue,
        template_form::Written,
        value_declaration::ValueDeclaration,
        vocab_property_declaration::VocabPropertyValue,
        vocab_template::VocabTemplate,
    },
    refusal::declaration_path::DeclarationPath,
    template::uri::uri_template::UriForm,
};
use indexmap::IndexMap;
use serde_json::{Map, Value as JsonValue};

/// The text of the value declaration at `path`, the inverse of reading one: a template as its text,
/// a number or boolean literal as itself, and an object or array of value declarations as the
/// structure of their texts.
///
/// # Errors
/// Returns [`PrintError`] for a literal of text, null or a structure, which v5 text writes as a
/// template or a structure, and for the parts of a list or a value built member by member.
pub(crate) fn print_value(path: &DeclarationPath, value: &ValueDeclaration<Written>) -> Result<JsonValue, PrintError> {
    match value {
        ValueDeclaration::Template(template) => Ok(JsonValue::String(template.as_str().to_owned())),
        // The printed text owns its values, apart from the document it is printed from.
        ValueDeclaration::Literal(literal @ (JsonValue::Bool(_) | JsonValue::Number(_))) => Ok(literal.clone()),
        ValueDeclaration::Literal(JsonValue::Null | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_)) => {
            Err(PrintError::new(path.clone(), UnprintableConstruct::Literal))
        }
        ValueDeclaration::Object(members) => print_members(path, members),
        ValueDeclaration::Array(items) => print_items(path, items),
        ValueDeclaration::Parts(_) => Err(PrintError::new(path.clone(), UnprintableConstruct::Parts)),
        ValueDeclaration::Members(_) => Err(PrintError::new(path.clone(), UnprintableConstruct::Members)),
    }
}

/// The text of one member or item of a structure at `path`, as [`print_value`] prints a value.
///
/// # Errors
/// Returns [`PrintError`] for a literal of text, null or a structure.
fn print_structured(path: &DeclarationPath, value: &StructuredValue<Written>) -> Result<JsonValue, PrintError> {
    match value {
        StructuredValue::Template(template) => Ok(JsonValue::String(template.as_str().to_owned())),
        // The printed text owns its values, apart from the document it is printed from.
        StructuredValue::Literal(literal @ (JsonValue::Bool(_) | JsonValue::Number(_))) => Ok(literal.clone()),
        StructuredValue::Literal(JsonValue::Null | JsonValue::String(_) | JsonValue::Array(_) | JsonValue::Object(_)) => {
            Err(PrintError::new(path.clone(), UnprintableConstruct::Literal))
        }
        StructuredValue::Object(members) => print_members(path, members),
        StructuredValue::Array(items) => print_items(path, items),
    }
}

/// The object of the members of a structure at `path`.
fn print_members(path: &DeclarationPath, members: &IndexMap<MemberName, StructuredValue<Written>>) -> Result<JsonValue, PrintError> {
    members
        .iter()
        .map(|(member, value)| Ok((member.to_string(), print_structured(&path.key(member.as_str()), value)?)))
        .collect::<Result<Map<String, JsonValue>, PrintError>>()
        .map(JsonValue::Object)
}

/// The array of the items of a structure at `path`.
fn print_items(path: &DeclarationPath, items: &[StructuredValue<Written>]) -> Result<JsonValue, PrintError> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| print_structured(&path.element(index), item))
        .collect::<Result<Vec<JsonValue>, PrintError>>()
        .map(JsonValue::Array)
}

/// The text of the `languageMap` at `path`: one template for the whole map, or an object of
/// language tag, or `@none`, to the template of the entry, or an array of templates (ETSI GS CIM 009
/// v1.9.1 clause 4.5.18.2).
///
/// # Errors
/// Returns [`PrintError`] for a map, or an entry, of another shape.
pub(crate) fn print_language_map(path: &DeclarationPath, value: &LanguageValue<Written>) -> Result<JsonValue, PrintError> {
    match value {
        LanguageValue::Whole(ValueDeclaration::Template(template)) => Ok(JsonValue::String(template.as_str().to_owned())),
        LanguageValue::Whole(
            ValueDeclaration::Literal(_) | ValueDeclaration::Object(_) | ValueDeclaration::Array(_) | ValueDeclaration::Parts(_) | ValueDeclaration::Members(_),
        ) => Err(PrintError::new(path.clone(), UnprintableConstruct::LanguageEntry)),
        LanguageValue::Map(entries) => entries
            .iter()
            .map(|(language, entry)| Ok((language.as_str().to_owned(), print_language_entry(&path.key(language.as_str()), entry)?)))
            .collect::<Result<Map<String, JsonValue>, PrintError>>()
            .map(JsonValue::Object),
    }
}

/// The text of one `languageMap` entry at `path`: one template, or an array of templates.
fn print_language_entry(path: &DeclarationPath, entry: &ValueDeclaration<Written>) -> Result<JsonValue, PrintError> {
    let refused = || PrintError::new(path.clone(), UnprintableConstruct::LanguageEntry);
    match entry {
        ValueDeclaration::Template(template) => Ok(JsonValue::String(template.as_str().to_owned())),
        ValueDeclaration::Array(items) => items
            .iter()
            .map(|item| match item {
                StructuredValue::Template(template) => Ok(JsonValue::String(template.as_str().to_owned())),
                StructuredValue::Literal(_) | StructuredValue::Object(_) | StructuredValue::Array(_) => Err(refused()),
            })
            .collect::<Result<Vec<JsonValue>, PrintError>>()
            .map(JsonValue::Array),
        ValueDeclaration::Literal(_) | ValueDeclaration::Object(_) | ValueDeclaration::Parts(_) | ValueDeclaration::Members(_) => Err(refused()),
    }
}

/// The text of the `vocab` at `path`, one value or an array of them (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.20.2), and the identifier each value is read as, when one is declared.
///
/// # Errors
/// Returns [`PrintError`] for a `vocab` read from a source as mapping format v4 reads it, for a URI
/// template with no template syntax, which v5 text reads as a literal, and for a URI template that
/// cannot be printed.
pub(crate) fn print_vocab(path: &DeclarationPath, value: &VocabPropertyValue<Written>) -> Result<(JsonValue, Option<IdentifierReading>), PrintError> {
    let VocabPropertyValue::Terms { terms, reading } = value else {
        return Err(PrintError::new(path.clone(), UnprintableConstruct::V4Vocab));
    };
    let printed = terms
        .iter()
        .enumerate()
        .map(|(index, term)| {
            let term_path = if terms.len() == 1 { path.clone() } else { path.element(index) };
            match term {
                VocabTemplate::Literal(literal) => Ok(JsonValue::String(literal.as_str().to_owned())),
                VocabTemplate::Template(template) if matches!(template.form(), UriForm::Literal(_)) => {
                    Err(PrintError::new(term_path, UnprintableConstruct::VocabLiteralTemplate))
                }
                VocabTemplate::Template(template) => uri_text(&term_path, template).map(JsonValue::String),
            }
        })
        .collect::<Result<Vec<JsonValue>, PrintError>>()?;
    Ok((one_or_more(printed), *reading))
}
