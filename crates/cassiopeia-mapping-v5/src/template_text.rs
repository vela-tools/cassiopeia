use crate::reader::{ItemScope, Reader};
use cassiopeia_mapping::{
    document::entity_label::EntityLabel,
    error::MappingError,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::{
        TemplateSource,
        namespace_reads::{BoundNamespace, NamespaceRead, namespace_reads},
        template_namespaces::TemplateNamespaces,
        top_level_names::top_level_names,
        uri::uri_template::UriTemplate,
    },
};

/// The names mapping format v5 reserves in templates: `let`, which will hold shared templates, and
/// `request`.
const RESERVED: [&str; 2] = ["let", "request"];

/// The namespace holding the item an entity, an attribute instance, or an `objectList` element, is
/// produced for.
const ITEM: &str = "item";

/// Where a template sits, which decides what it may read of `ids` and `item`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemplateRole {
    /// An entity's `id`. Every `id` is resolved before the identifiers `ids` holds are known, so it
    /// reads no `ids`; it reads `item` when its entity template declares `each`.
    Id,
    /// An entity's `each`, which gives the items and is resolved before every `id`, so it reads
    /// neither `ids` nor `item`.
    Each,
    /// An attribute declaration's `each`, which gives the declaration's items, so it reads no item
    /// of its own; it reads `item` as the item of the entity, or of a declaration holding it, when
    /// one declares `each`, and `ids` as every other template of the entity does.
    AttributeEach,
    /// Any other template of an entity: it reads `ids`, and `item` when its entity template, or a
    /// declaration holding it, declares `each`.
    Member,
    /// The `object` of an `objectList` element with `each`, rendered once per item of that list,
    /// which it reads as `item`.
    EachObject,
}

/// The template the text at `path` is, refusing it when it reads a reserved name, `item` where no
/// item is given, `ids` where no identifier is known yet, or a label no entity template of the
/// document is declared under (see [`template_names`]).
///
/// # Errors
/// Returns the [`MappingError::Refused`] of the first such read.
pub(crate) fn template(reader: &Reader<'_>, path: &DeclarationPath, text: String, role: TemplateRole) -> Result<TemplateSource, MappingError> {
    template_names(&text, role, reader.items(), reader.labels()).map_err(|reason| reader.refuse(path, reason))?;
    Ok(TemplateSource::new(text))
}

/// The URI template the text at `path` is (see [`template`]), classified into the form it takes.
///
/// # Errors
/// Returns the refusals of [`template`], and [`RefusalReason::Uri`] for text that can never render
/// a URI.
pub(crate) fn uri_template(reader: &Reader<'_>, path: &DeclarationPath, text: String, role: TemplateRole) -> Result<UriTemplate, MappingError> {
    let source = template(reader, path, text, role)?;
    classified(&source).map_err(|reason| reader.refuse(path, reason))
}

/// Checks the names the template `text` in `role` reads, rendered for an item or not, as `items`
/// says, in a document whose entity templates are declared under `labels`.
///
/// # Errors
/// Returns the reason the first read is refused: a reserved name, `item` where no item is given,
/// `ids` where no identifier is known yet, or a label none of `labels` is.
pub(crate) fn template_names(text: &str, role: TemplateRole, items: ItemScope, labels: &[EntityLabel]) -> Result<(), RefusalReason> {
    for name in top_level_names(text) {
        if let Some(reserved) = RESERVED.iter().find(|reserved| **reserved == name) {
            return Err(RefusalReason::ReservedTemplateName { name: reserved });
        }
        if name == ITEM {
            match (role, items) {
                (TemplateRole::Each, ItemScope::Unbound | ItemScope::Bound) | (TemplateRole::AttributeEach, ItemScope::Unbound) => {
                    return Err(RefusalReason::ItemInEach);
                }
                (TemplateRole::Id | TemplateRole::Member, ItemScope::Unbound) => return Err(RefusalReason::ItemOutsideEach),
                (TemplateRole::Id | TemplateRole::Member | TemplateRole::AttributeEach, ItemScope::Bound)
                | (TemplateRole::EachObject, ItemScope::Unbound | ItemScope::Bound) => {}
            }
        }
    }
    for read in namespace_reads(text, BoundNamespace::Ids) {
        match (role, read) {
            (TemplateRole::Id | TemplateRole::Each, NamespaceRead::Member(label)) => {
                return Err(RefusalReason::IdsBeforeIdentifiers {
                    label: EntityLabel::new(label).ok(),
                });
            }
            (TemplateRole::Id | TemplateRole::Each, NamespaceRead::Whole) => return Err(RefusalReason::IdsBeforeIdentifiers { label: None }),
            (TemplateRole::Member | TemplateRole::EachObject | TemplateRole::AttributeEach, NamespaceRead::Member(label))
                if !labels.iter().any(|declared| declared.as_str() == label) =>
            {
                return Err(RefusalReason::UnknownLabel { label: Box::from(label) });
            }
            (TemplateRole::Member | TemplateRole::EachObject | TemplateRole::AttributeEach, NamespaceRead::Member(_) | NamespaceRead::Whole) => {}
        }
    }
    Ok(())
}

/// The URI template `source` is, classified into the form it takes, reading the namespaces of
/// mapping format v5.
///
/// # Errors
/// Returns [`RefusalReason::Uri`] for text that can never render a URI.
pub(crate) fn classified(source: &TemplateSource) -> Result<UriTemplate, RefusalReason> {
    UriTemplate::classify(source, TemplateNamespaces::Entities).map_err(RefusalReason::Uri)
}

/// Whether `text` holds template syntax, so it renders per record rather than standing as written.
pub(crate) fn has_template_syntax(text: &str) -> bool {
    ["{{", "{%", "{#"].iter().any(|opener| text.contains(opener))
}
