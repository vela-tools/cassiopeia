use cassiopeia_mapping::{declaration_site::DeclarationSite, refusal::declaration_path::DeclarationPath};
use derive_more::Display;
use getset::Getters;

/// What a migration found about one construct of a v4 mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindingKind {
    /// Converted exactly, but more wordily than a v5 author would write it.
    Rewritten {
        /// The idiomatic form, and what writing it would change, when one exists.
        idiomatic: Option<String>,
    },
    /// Converted to a form whose output differs from v4's.
    Changed,
    /// Left out: a key v4 ignored, or a construct that had no effect in v4.
    Dropped,
    /// An idiomatic alternative written in place of the exact form, at the request of the
    /// migration.
    Applied,
}

impl FindingKind {
    /// The word the report names this kind by.
    #[must_use]
    pub const fn word(&self) -> &'static str {
        match self {
            FindingKind::Rewritten { .. } => "rewritten",
            FindingKind::Changed => "changed",
            FindingKind::Dropped => "dropped",
            FindingKind::Applied => "applied",
        }
    }
}

/// Where in a mapping a finding is.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum FindingPath {
    /// A declaration of the migrated v5 document.
    #[display("{_0}")]
    Declaration(DeclarationPath),
    /// A declaration of the v4 document, for a key the v4 document holds without effect.
    #[display("{_0}")]
    V4Site(DeclarationSite),
    /// The document as a whole.
    #[display("the document")]
    Document,
}

/// One construct of a v4 mapping the migration lists: what kind of finding it is, where it is, and
/// what it causes.
#[derive(Debug, Clone, PartialEq, Eq, Getters)]
#[getset(get = "pub")]
pub struct MigrationFinding {
    /// What kind of finding it is.
    kind: FindingKind,
    /// Where it is.
    path: FindingPath,
    /// What the conversion did and what it causes, as a sentence.
    cause: String,
}

impl MigrationFinding {
    /// The finding of `kind` at `path`, for `cause`.
    #[must_use]
    pub const fn new(kind: FindingKind, path: FindingPath, cause: String) -> MigrationFinding {
        MigrationFinding { kind, path, cause }
    }
}
