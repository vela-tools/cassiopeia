use crate::migration::{
    migration_finding::{FindingKind, FindingPath, MigrationFinding},
    migration_style::MigrationStyle,
};
use cassiopeia_mapping::refusal::declaration_path::DeclarationPath;

/// What a migration has found so far: every finding it lists, in document order, and how many
/// entity templates and declarations it converted with no listed finding.
#[derive(Debug)]
pub(crate) struct MigrationLog {
    /// How the migration converts.
    style: MigrationStyle,
    /// The findings, in the order they were made.
    findings: Vec<MigrationFinding>,
    /// The entity templates and declarations converted with no listed finding.
    exact: usize,
}

/// Where a log stood when the conversion of one entity template or declaration began, so the
/// conversion can tell whether it listed a finding.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnitStart(usize);

impl MigrationLog {
    /// A log of a migration converting as `style` says, with nothing found yet.
    pub(crate) const fn new(style: MigrationStyle) -> MigrationLog {
        MigrationLog {
            style,
            findings: Vec::new(),
            exact: 0,
        }
    }

    /// How the migration converts.
    pub(crate) const fn style(&self) -> MigrationStyle {
        self.style
    }

    /// Lists a finding of `kind` at `path`, for `cause`.
    pub(crate) fn record(&mut self, kind: FindingKind, path: FindingPath, cause: String) {
        self.findings.push(MigrationFinding::new(kind, path, cause));
    }

    /// Lists that the declaration at `path` converts to a form whose output differs, for `cause`.
    pub(crate) fn changed(&mut self, path: &DeclarationPath, cause: String) {
        // The finding owns its path, apart from the conversion that walks it.
        self.record(FindingKind::Changed, FindingPath::Declaration(path.clone()), cause);
    }

    /// Lists that the declaration at `path` is left out, for `cause`.
    pub(crate) fn dropped(&mut self, path: &DeclarationPath, cause: String) {
        // The finding owns its path, apart from the conversion that walks it.
        self.record(FindingKind::Dropped, FindingPath::Declaration(path.clone()), cause);
    }

    /// Lists that the declaration at `path` converts exactly but wordily, for `cause`, with its
    /// idiomatic form when one exists.
    pub(crate) fn rewritten(&mut self, path: &DeclarationPath, cause: String, idiomatic: Option<String>) {
        // The finding owns its path, apart from the conversion that walks it.
        self.record(FindingKind::Rewritten { idiomatic }, FindingPath::Declaration(path.clone()), cause);
    }

    /// Lists that an idiomatic alternative is written at `path`, causing `difference`.
    pub(crate) fn applied(&mut self, path: &DeclarationPath, difference: String) {
        // The finding owns its path, apart from the conversion that walks it.
        self.record(FindingKind::Applied, FindingPath::Declaration(path.clone()), difference);
    }

    /// Where the log stands, before an entity template or a declaration is converted.
    pub(crate) const fn start(&self) -> UnitStart {
        UnitStart(self.findings.len())
    }

    /// Whether a finding was listed since `start`.
    pub(crate) const fn listed_since(&self, start: UnitStart) -> bool {
        self.findings.len() != start.0
    }

    /// Counts one entity template or declaration converted with no listed finding.
    pub(crate) const fn count_exact(&mut self) {
        self.exact += 1;
    }

    /// The findings and the count of exact conversions.
    pub(crate) fn into_parts(self) -> (Vec<MigrationFinding>, usize) {
        (self.findings, self.exact)
    }
}
