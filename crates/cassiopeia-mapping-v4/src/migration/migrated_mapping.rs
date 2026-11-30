use crate::migration::migration_finding::{FindingKind, MigrationFinding};
use getset::{CopyGetters, Getters};
use std::mem::discriminant;

/// What migrating one mapping gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Migration {
    /// The mapping is in mapping format v5 already, so there is nothing to migrate.
    AlreadyV5,
    /// The mapping migrated to mapping format v5.
    Migrated(MigratedMapping),
}

/// A v4 mapping migrated to mapping format v5: the v5 text, every finding the migration lists, and
/// how many entity templates and declarations it converted with no listed finding.
#[derive(Debug, Clone, PartialEq, Eq, CopyGetters, Getters)]
pub struct MigratedMapping {
    /// The v5 text, which reads back as the document it was printed from.
    #[getset(get = "pub")]
    text: String,
    /// The findings, in document order.
    #[getset(get = "pub")]
    findings: Vec<MigrationFinding>,
    /// The entity templates and declarations converted with no listed finding.
    #[getset(get_copy = "pub")]
    exact: usize,
}

impl MigratedMapping {
    /// The mapping migrated to `text`, with `findings` and `exact` conversions.
    #[must_use]
    pub const fn new(text: String, findings: Vec<MigrationFinding>, exact: usize) -> MigratedMapping {
        MigratedMapping { text, findings, exact }
    }

    /// Whether the migrated mapping writes something v4 did not: a finding is `changed`, or `applied`,
    /// an idiomatic alternative written in place of the exact form, each of which writes otherwise.
    #[must_use]
    pub fn changes_output(&self) -> bool {
        self.findings.iter().any(|finding| match finding.kind() {
            FindingKind::Changed | FindingKind::Applied => true,
            FindingKind::Rewritten { .. } | FindingKind::Dropped => false,
        })
    }

    /// How many findings are of `kind`'s kind.
    #[must_use]
    pub fn count_of(&self, kind: &FindingKind) -> usize {
        self.findings
            .iter()
            .filter(|finding| discriminant(finding.kind()) == discriminant(kind))
            .count()
    }
}
