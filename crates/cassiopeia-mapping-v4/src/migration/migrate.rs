use crate::{
    finding::cause,
    lowering::document_lowering::lower,
    mapping::Mapping,
    migration::{
        document_migration::migrate_document,
        json5_comments::has_comments,
        migrated_mapping::{MigratedMapping, Migration},
        migration_error::{MigrationError, ReadBackDifference},
        migration_finding::{FindingKind, FindingPath},
        migration_log::MigrationLog,
        migration_style::MigrationStyle,
    },
};
use cassiopeia_mapping::{document::mapping_document::MappingDocument, mapping_version::MappingVersion};
use cassiopeia_mapping_v5::{print::print, read::read};
use std::path::Path;

/// Why the comments of a document are lost.
const COMMENTS_CAUSE: &str = "its JSON5 comments are not kept";

/// Migrates the mapping document `content`, read from `origin`, to mapping format v5, converting as
/// `style` says.
///
/// The document is read, checked and lowered exactly as a v4 run reads it, and the lowered model is
/// converted into the constructs of v5 and printed. The printed text is read back with the v5
/// reader, and has to read as the converted document and print as the same text again, so the
/// migrated mapping runs what the migration converted. Every key v4 ignored, every construct the
/// lowering drops, and every conversion that is wordier than v5 needs or writes another output is a
/// finding.
///
/// # Errors
/// Returns [`MigrationError::Mapping`] when the document is no mapping v4 or v5 reads, and the other
/// variants of [`MigrationError`] for a migration that cannot be printed or read back, which the
/// migration never gives.
pub fn migrate(content: &str, origin: &Path, style: MigrationStyle) -> Result<Migration, MigrationError> {
    if MappingVersion::of(content, origin)? == MappingVersion::V5 {
        return Ok(Migration::AlreadyV5);
    }
    let mapping = Mapping::from_json5(content, origin)?;
    let (lowered, dropped) = lower(&mapping)?;
    let mut log = MigrationLog::new(style);
    if has_comments(content) {
        log.record(FindingKind::Dropped, FindingPath::Document, COMMENTS_CAUSE.to_owned());
    }
    for ignored in mapping.ignored_keys().iter().chain(&dropped) {
        // The finding owns its site, apart from the document it is read from.
        log.record(FindingKind::Dropped, FindingPath::V4Site(ignored.site().clone()), cause(ignored));
    }
    let migrated = migrate_document(&mapping, &lowered, &mut log)?;
    let text = print(&migrated)?;
    let reread = read(&text, origin).map_err(|source| MigrationError::ReadBackRefused { source })?;
    if let Some(difference) = first_difference(&migrated, &reread) {
        return Err(MigrationError::ReadBack { difference });
    }
    if print(&reread)? != text {
        return Err(MigrationError::ReadBack {
            difference: ReadBackDifference::Document,
        });
    }
    let (findings, exact) = log.into_parts();
    Ok(Migration::Migrated(MigratedMapping::new(text, findings, exact)))
}

/// Where `reread` first differs from `migrated`, or `None` when the two are one document.
fn first_difference(migrated: &MappingDocument, reread: &MappingDocument) -> Option<ReadBackDifference> {
    if migrated.namespaces() != reread.namespaces() || !migrated.entities().keys().eq(reread.entities().keys()) {
        return Some(ReadBackDifference::Document);
    }
    migrated
        .entities()
        .iter()
        .zip(reread.entities().values())
        .find(|((_, written), read)| written != read)
        // The difference owns the label it names, apart from the documents compared.
        .map(|((label, _), _)| ReadBackDifference::Entity(label.clone()))
}
