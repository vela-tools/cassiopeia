use crate::{
    document::{entity_label::EntityLabel, entity_template::EntityTemplate},
    template::template_namespaces::TemplateNamespaces,
};
use getset::{CopyGetters, Getters};
use indexmap::IndexMap;

/// A mapping document: the entity templates applied to every record, in declaration order, keyed
/// by label.
#[derive(Debug, Clone, PartialEq, CopyGetters, Getters)]
pub struct MappingDocument {
    /// The namespaces every template the document's author wrote reads; a URI template carries its
    /// own.
    #[getset(get_copy = "pub")]
    namespaces: TemplateNamespaces,
    /// The entity templates, in the order their entities are produced.
    #[getset(get = "pub")]
    entities: IndexMap<EntityLabel, EntityTemplate>,
}

impl MappingDocument {
    /// The document producing the entities of `entities`, in order, whose author's templates read
    /// `namespaces`.
    #[must_use]
    pub const fn new(namespaces: TemplateNamespaces, entities: IndexMap<EntityLabel, EntityTemplate>) -> MappingDocument {
        MappingDocument { namespaces, entities }
    }
}
