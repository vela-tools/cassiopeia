use crate::{
    schema_location::SchemaLocation,
    schema_verdict::{SchemaVerdict, ValidationDiagnostics},
};
use std::sync::Arc;

/// The outcome of checking one entity against one of its schemas: the schema, its verdict, and any
/// diagnostics requested for it.
///
/// Constructors enforce that absent and conformant checks never carry diagnostics and that only a
/// nonconformant check can carry error or report details. The schema is shared with every other
/// check against it, so building a check copies no path.
#[derive(Debug)]
pub struct SchemaCheck {
    /// The schema checked against.
    schema: Arc<SchemaLocation>,
    /// The three-state verdict.
    verdict: SchemaVerdict,
    /// The diagnostics requested for a nonconformant verdict.
    diagnostics: ValidationDiagnostics,
}

impl SchemaCheck {
    /// A check against `schema`, which does not exist, so nothing was checked.
    #[must_use]
    pub const fn absent(schema: Arc<SchemaLocation>) -> SchemaCheck {
        SchemaCheck {
            schema,
            verdict: SchemaVerdict::Absent,
            diagnostics: ValidationDiagnostics::None,
        }
    }

    /// A check against `schema`, which the entity conforms to.
    #[must_use]
    pub const fn conformant(schema: Arc<SchemaLocation>) -> SchemaCheck {
        SchemaCheck {
            schema,
            verdict: SchemaVerdict::Conformant,
            diagnostics: ValidationDiagnostics::None,
        }
    }

    /// A check against `schema`, which the entity violates, with exactly the diagnostics the caller
    /// requested.
    #[must_use]
    pub const fn nonconformant(schema: Arc<SchemaLocation>, diagnostics: ValidationDiagnostics) -> SchemaCheck {
        SchemaCheck {
            schema,
            verdict: SchemaVerdict::Nonconformant,
            diagnostics,
        }
    }

    /// The schema checked against.
    #[must_use]
    pub const fn schema(&self) -> &Arc<SchemaLocation> {
        &self.schema
    }

    /// The three-state verdict.
    #[must_use]
    pub const fn verdict(&self) -> SchemaVerdict {
        self.verdict
    }

    /// Consumes the check and returns its diagnostics.
    #[must_use]
    pub fn into_diagnostics(self) -> ValidationDiagnostics {
        self.diagnostics
    }
}
