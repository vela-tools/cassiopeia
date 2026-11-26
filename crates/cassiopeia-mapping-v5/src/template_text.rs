use crate::reader::{EntityItems, Reader};
use cassiopeia_mapping::{
    document::entity_label::EntityLabel,
    error::MappingError,
    refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
    template::{
        TemplateSource,
        ids_reads::{IdsRead, ids_reads},
        template_namespaces::TemplateNamespaces,
        top_level_names::top_level_names,
        uri::uri_template::UriTemplate,
    },
};

/// The names mapping format v5 reserves in templates: `let`, which will hold shared templates, and
/// `request`.
const RESERVED: [&str; 2] = ["let", "request"];

/// The namespace holding the item an entity, or an `objectList` element, is produced for.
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
    /// Any other template of an entity: it reads `ids`, and `item` when its entity template
    /// declares `each`.
    Member,
    /// The `object` of an `objectList` element with `each`, rendered once per item of that list,
    /// which it reads as `item`.
    EachObject,
}

/// The template the text at `path` is, refusing it when it reads a reserved name, `item` where no
/// item is given, `ids` where no identifier is known yet, or a label no entity template of the
/// document is declared under.
///
/// # Errors
/// Returns the [`MappingError::Refused`] of the first such read.
pub(crate) fn template(reader: &Reader<'_>, path: &DeclarationPath, text: String, role: TemplateRole) -> Result<TemplateSource, MappingError> {
    for name in top_level_names(&text) {
        if let Some(reserved) = RESERVED.iter().find(|reserved| **reserved == name) {
            return Err(reader.refuse(path, RefusalReason::ReservedTemplateName { name: reserved }));
        }
        if name == ITEM {
            match (role, reader.items()) {
                (TemplateRole::Each, EntityItems::None | EntityItems::PerItem) => return Err(reader.refuse(path, RefusalReason::ItemInEach)),
                (TemplateRole::Id | TemplateRole::Member, EntityItems::None) => return Err(reader.refuse(path, RefusalReason::ItemOutsideEach)),
                (TemplateRole::Id | TemplateRole::Member, EntityItems::PerItem) | (TemplateRole::EachObject, EntityItems::None | EntityItems::PerItem) => {}
            }
        }
    }
    for read in ids_reads(&text) {
        match (role, read) {
            (TemplateRole::Id | TemplateRole::Each, IdsRead::Label(label)) => {
                return Err(reader.refuse(
                    path,
                    RefusalReason::IdsBeforeIdentifiers {
                        label: EntityLabel::new(label).ok(),
                    },
                ));
            }
            (TemplateRole::Id | TemplateRole::Each, IdsRead::Whole) => return Err(reader.refuse(path, RefusalReason::IdsBeforeIdentifiers { label: None })),
            (TemplateRole::Member | TemplateRole::EachObject, IdsRead::Label(label)) if !reader.labels().iter().any(|declared| declared.as_str() == label) => {
                return Err(reader.refuse(path, RefusalReason::UnknownLabel { label: Box::from(label) }));
            }
            (TemplateRole::Member | TemplateRole::EachObject, IdsRead::Label(_) | IdsRead::Whole) => {}
        }
    }
    Ok(TemplateSource::new(text))
}

/// The URI template the text at `path` is (see [`template`]), classified into the form it takes.
///
/// # Errors
/// Returns the refusals of [`template`], and [`RefusalReason::Uri`] for text that can never render
/// a URI.
pub(crate) fn uri_template(reader: &Reader<'_>, path: &DeclarationPath, text: String, role: TemplateRole) -> Result<UriTemplate, MappingError> {
    let source = template(reader, path, text, role)?;
    UriTemplate::classify(&source, TemplateNamespaces::Entities).map_err(|source| reader.refuse(path, RefusalReason::Uri(source)))
}

/// Whether `text` holds template syntax, so it renders per record rather than standing as written.
pub(crate) fn has_template_syntax(text: &str) -> bool {
    ["{{", "{%", "{#"].iter().any(|opener| text.contains(opener))
}
