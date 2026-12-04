use crate::error::CollectorError;
use cassiopeia_json_lines::write_error::WriteError;
use std::{
    io,
    path::{Path, PathBuf},
};

/// The failure of writing the snapshot at `path`.
pub(crate) fn unwritable(path: &Path) -> impl Fn(io::Error) -> CollectorError + '_ {
    move |source| CollectorError::Io {
        source,
        path: PathBuf::from(path),
    }
}

/// The failure of starting the snapshot at `path` with its header line.
///
/// A header line that is too long to be read back is told from a failure of writing, which is the
/// failure of any other line of the snapshot.
pub(crate) fn unstartable(path: &Path) -> impl Fn(WriteError) -> CollectorError + '_ {
    move |error| match error {
        WriteError::Io(source) => CollectorError::Io {
            source,
            path: PathBuf::from(path),
        },
        too_long @ WriteError::HeaderTooLong { .. } => CollectorError::SnapshotHeaderTooLong {
            source: too_long,
            path: PathBuf::from(path),
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CollectorError,
        sensorthings::snapshot_failure::{unstartable, unwritable},
    };
    use cassiopeia_json_lines::write_error::WriteError;
    use std::{
        io::{self, ErrorKind},
        path::Path,
    };

    #[test]
    fn a_write_failure_names_the_snapshot() {
        let failure = unwritable(Path::new("/tmp/snapshot.jsonl"))(io::Error::from(ErrorKind::StorageFull));

        assert!(
            matches!(&failure, CollectorError::Io { path, .. } if path == Path::new("/tmp/snapshot.jsonl")),
            "{failure:?}"
        );
    }

    #[test]
    fn a_failure_of_writing_the_header_names_the_snapshot() {
        let failure = unstartable(Path::new("/tmp/snapshot.jsonl"))(WriteError::Io(io::Error::from(ErrorKind::StorageFull)));

        assert!(
            matches!(&failure, CollectorError::Io { path, .. } if path == Path::new("/tmp/snapshot.jsonl")),
            "{failure:?}"
        );
    }

    #[test]
    fn a_header_that_is_too_long_names_the_snapshot_and_keeps_its_lengths() {
        let failure = unstartable(Path::new("/tmp/snapshot.jsonl"))(WriteError::HeaderTooLong { length: 5000, limit: 4096 });

        assert!(
            matches!(&failure, CollectorError::SnapshotHeaderTooLong { path, source: WriteError::HeaderTooLong { length: 5000, limit: 4096 } } if path == Path::new("/tmp/snapshot.jsonl")),
            "{failure:?}"
        );
    }
}
