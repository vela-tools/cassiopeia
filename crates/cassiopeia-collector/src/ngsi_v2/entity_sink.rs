use crate::{
    error::CollectorError,
    limit_reached::LimitReached,
    ngsi_v2::{collection_findings::NgsiV2Findings, undated_count::UndatedCount, unreported_path_count::UnreportedPathCount},
    snapshot_failure::unwritable,
};
use cassiopeia_ngsi_v2::{
    api_root::ApiRoot,
    paging::entity_page::PageEntity,
    request::seek_key::SeekKey,
    selection::read_selection::Selection,
    snapshot::{entity_line::EntityLine, writer::SnapshotWriter},
};
use std::{io::Write, path::Path};

/// Where a read of a broker writes its entities, and what it counts of those it writes: the entities
/// without a time it can seek from under its key, and those a read of several service paths wrote
/// without their path.
pub(crate) struct EntitySink<'a, W> {
    /// The snapshot, past its header.
    snapshot: SnapshotWriter<W>,
    /// Where the snapshot is written, which a write failure names.
    path: &'a Path,
    /// The count of the entities written without a time the read can seek from.
    undated: UndatedCount,
    /// The count of the entities written without their service path.
    unreported_paths: UnreportedPathCount,
}

impl<'a, W: Write> EntitySink<'a, W> {
    /// The sink of `snapshot`, the snapshot at `path`, of a read of what `selection` asks for.
    pub(crate) fn new(snapshot: SnapshotWriter<W>, path: &'a Path, selection: &Selection) -> EntitySink<'a, W> {
        EntitySink {
            snapshot,
            path,
            undated: UndatedCount::default(),
            unreported_paths: UnreportedPathCount::of_read(selection),
        }
    }

    /// Counts `entity` and writes it into the snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Io`] when the snapshot cannot be written.
    pub(crate) fn write(&mut self, entity: PageEntity) -> Result<(), CollectorError> {
        self.undated.written(&entity);
        self.unreported_paths.written(&entity);
        self.snapshot.entity(&EntityLine::new(entity.into_served())).map_err(unwritable(self.path))
    }

    /// Finishes the snapshot and returns what the read of the broker under `root`, which sought by
    /// `key`, found that the cycle carries on past: `limit_reached`, the limit that stopped it, if one
    /// did, and what the sink counted.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Io`] when the snapshot cannot be finished.
    pub(crate) fn finish(self, root: &ApiRoot, key: SeekKey, limit_reached: Option<LimitReached>) -> Result<NgsiV2Findings, CollectorError> {
        self.snapshot.finish().map_err(unwritable(self.path))?;
        Ok(NgsiV2Findings::builder()
            .maybe_limit_reached(limit_reached)
            .maybe_entities_undated(self.undated.into_finding(root, key))
            .maybe_service_paths_unreported(self.unreported_paths.into_finding(root))
            .build())
    }
}
