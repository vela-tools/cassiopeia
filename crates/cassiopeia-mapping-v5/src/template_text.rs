use crate::reader::Reader;
use cassiopeia_mapping::{
    error::MappingError,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::{TemplateSource, template_namespaces::TemplateNamespaces, top_level_names::top_level_names, uri::uri_template::UriTemplate},
};

/// The names mapping format v5 reserves in templates: `ids`, which will hold the identifiers of a
/// record's entities, `let`, which will hold shared templates, and `request`.
const RESERVED: [&str; 3] = ["ids", "let", "request"];

/// The namespace holding the item an `objectList` element with `each` is rendered for.
const ITEM: &str = "item";

/// Where a template sits, which decides whether it may read `item`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemScope {
    /// Anywhere but the `object` of an `objectList` element with `each`: `item` is no name here.
    Outside,
    /// The `object` of an `objectList` element with `each`, rendered once per item.
    EachObject,
}

/// The template the text at `path` is, refusing it when it reads a reserved name, or `item` outside
/// the place an item is given.
///
/// # Errors
/// Returns the [`MappingError::Refused`] of the first such read.
pub(crate) fn template(reader: &Reader<'_>, path: &DeclarationPath, text: String, scope: ItemScope) -> Result<TemplateSource, MappingError> {
    for name in top_level_names(&text) {
        if let Some(reserved) = RESERVED.iter().find(|reserved| **reserved == name) {
            return Err(reader.refuse(path, RefusalReason::ReservedTemplateName { name: reserved }));
        }
        if name == ITEM && scope == ItemScope::Outside {
            return Err(reader.refuse(path, RefusalReason::ItemOutsideEach));
        }
    }
    Ok(TemplateSource::new(text))
}

/// The URI template the text at `path` is (see [`template`]), classified into the form it takes.
///
/// # Errors
/// Returns the refusals of [`template`], and [`RefusalReason::Uri`] for text that can never render
/// a URI.
pub(crate) fn uri_template(reader: &Reader<'_>, path: &DeclarationPath, text: String, scope: ItemScope) -> Result<UriTemplate, MappingError> {
    let source = template(reader, path, text, scope)?;
    UriTemplate::classify(&source, TemplateNamespaces::Entities).map_err(|source| reader.refuse(path, RefusalReason::Uri(source)))
}

/// Whether `text` holds template syntax, so it renders per record rather than standing as written.
pub(crate) fn has_template_syntax(text: &str) -> bool {
    ["{{", "{%", "{#"].iter().any(|opener| text.contains(opener))
}
