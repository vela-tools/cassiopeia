use crate::refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason};
use std::path::PathBuf;
use thiserror::Error;

/// A mapping format v5 document refused when it loads: the declaration that cannot load, and why.
#[derive(Debug, Error)]
#[error("The mapping document at '{}' cannot load: {declaration} {reason}", document.display())]
pub struct DocumentRefusal {
    /// The mapping document.
    pub document: PathBuf,
    /// The declaration that cannot load.
    pub declaration: DeclarationPath,
    /// Why it cannot.
    pub reason: RefusalReason,
}
