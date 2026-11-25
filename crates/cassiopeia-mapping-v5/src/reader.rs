use cassiopeia_mapping::{
    error::MappingError,
    refusal::{declaration_path::DeclarationPath, document_refusal::DocumentRefusal, json_shape::JsonShape, refusal_reason::RefusalReason},
};
use serde_json::{Map, Value as JsonValue};
use std::path::Path;

/// What reading one mapping format v5 document needs everywhere: the document, which every refusal
/// names.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reader<'a> {
    /// The mapping document being read.
    origin: &'a Path,
}

impl<'a> Reader<'a> {
    /// A reader of the document `origin` names.
    pub(crate) const fn new(origin: &'a Path) -> Reader<'a> {
        Reader { origin }
    }

    /// The mapping document being read.
    pub(crate) const fn origin(&self) -> &'a Path {
        self.origin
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
