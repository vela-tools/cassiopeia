use cassiopeia_mapping::{
    document::entity_label::EntityLabel,
    error::MappingError,
    refusal::{declaration_path::DeclarationPath, document_refusal::DocumentRefusal, json_shape::JsonShape, refusal_reason::RefusalReason},
};
use serde_json::{Map, Value as JsonValue};
use std::path::Path;

/// Whether the templates being read are rendered for an item of a list, which decides whether they
/// may read `item`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemScope {
    /// No item is bound: no entity template is being read, or neither the one being read nor any
    /// declaration holding the templates declares `each`.
    Unbound,
    /// An item is bound: the entity template being read, or a declaration holding the templates,
    /// declares `each`.
    Bound,
}

/// What reading one mapping format v5 document needs everywhere: the document, which every refusal
/// names, the labels its entity templates are declared under, which `ids` reads, and whether the
/// templates being read are rendered for an item.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reader<'a> {
    /// The mapping document being read.
    origin: &'a Path,
    /// The labels of the document's entity templates.
    labels: &'a [EntityLabel],
    /// Whether the templates being read are rendered for an item.
    items: ItemScope,
}

impl<'a> Reader<'a> {
    /// A reader of the document `origin` names, before its labels are known.
    pub(crate) const fn new(origin: &'a Path) -> Reader<'a> {
        Reader {
            origin,
            labels: &[],
            items: ItemScope::Unbound,
        }
    }

    /// This reader, for a document whose entity templates are declared under `labels`.
    pub(crate) const fn with_labels(self, labels: &'a [EntityLabel]) -> Reader<'a> {
        Reader { labels, ..self }
    }

    /// This reader, for templates rendered for an item or not, as `items` says.
    pub(crate) const fn with_items(self, items: ItemScope) -> Reader<'a> {
        Reader { items, ..self }
    }

    /// The mapping document being read.
    pub(crate) const fn origin(&self) -> &'a Path {
        self.origin
    }

    /// The labels of the document's entity templates.
    pub(crate) const fn labels(&self) -> &'a [EntityLabel] {
        self.labels
    }

    /// Whether the templates being read are rendered for an item.
    pub(crate) const fn items(&self) -> ItemScope {
        self.items
    }

    /// The refusal of the declaration at `path` for `reason`.
    pub(crate) fn refuse(&self, path: &DeclarationPath, reason: RefusalReason) -> MappingError {
        MappingError::Refused(Box::new(DocumentRefusal {
            document: self.origin.to_path_buf(),
            // The refusal outlives the reading that met it.
            declaration: path.clone(),
            reason,
        }))
    }

    /// The object `value` is, or the refusal of the declaration at `path` as no object.
    pub(crate) fn object(&self, path: &DeclarationPath, value: JsonValue) -> Result<Map<String, JsonValue>, MappingError> {
        match value {
            JsonValue::Object(object) => Ok(object),
            other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Array(_)) => Err(self.refuse(
                path,
                RefusalReason::NotAnObject {
                    found: JsonShape::from(&other),
                },
            )),
        }
    }

    /// The text `value` is, or the refusal of the declaration at `path` as no text.
    pub(crate) fn text(&self, path: &DeclarationPath, value: JsonValue) -> Result<String, MappingError> {
        match value {
            JsonValue::String(text) => Ok(text),
            other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => Err(self.refuse(
                path,
                RefusalReason::NotText {
                    found: JsonShape::from(&other),
                },
            )),
        }
    }
}
