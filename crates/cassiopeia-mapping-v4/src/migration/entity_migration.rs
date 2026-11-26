use crate::migration::{
    migration_log::MigrationLog,
    template_migration::{TemplateMigration, TemplateScope},
};

/// The conversion of one lowered v4 entity template into its mapping format v5 form: what the
/// migration found so far, and how the entity's templates are converted.
///
/// Each concern of the conversion, its identifiers, values, readings, qualifiers and declarations,
/// is defined in a module of its own over this one context.
#[derive(Debug)]
pub(crate) struct EntityMigration<'l> {
    /// What the migration has found so far.
    pub(crate) log: &'l mut MigrationLog,
    /// How the entity's templates are converted.
    pub(crate) templates: TemplateMigration,
}

impl<'l> EntityMigration<'l> {
    /// The conversion of an entity template whose templates read `scope`, listing what it finds in
    /// `log`.
    pub(crate) const fn new(log: &'l mut MigrationLog, scope: TemplateScope) -> EntityMigration<'l> {
        EntityMigration {
            log,
            templates: TemplateMigration::new(scope),
        }
    }
}
