use crate::netcdf::{
    error::NetCdfIngestError,
    grid::variables::{GridGroup, GridLayout},
};
use hdf5_reader::Hdf5File;
use netcdf_reader::{NcFile, NcFormat, NcOpenOptions, NcVariable};
use std::path::Path;

/// The largest row of chunks the cache is widened to hold: 1 GiB of decompressed chunks.
const ROW_BYTES_LIMIT: u64 = 1 << 30;

/// The chunk cache a walk over the latitude-longitude planes of a `NetCDF-4` grid needs to decompress
/// each chunk once.
///
/// The planes are read one at a time, in row-major order of their other dimensions. A chunk that spans
/// several planes along one of those dimensions serves each of them, so it has to stay cached from the
/// first plane it serves to the last, while the walk reads every chunk of the faster dimensions and of
/// the whole plane in between. Those chunks are a row of chunks: one chunk along the slowest dimension
/// whose chunks span more than one plane, and the full extent of every faster dimension. The reader
/// keeps one least-recently-used cache per file, shared by every variable read together, so a row of
/// all of a group's variables has to fit at once. When it does not, every chunk is evicted before its
/// next plane and decompressed again for each plane it holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaneWalkCache {
    /// The chunks of the largest row, summed over the variables read together.
    slots: u64,
    /// Their decompressed size in bytes.
    bytes: u64,
}

impl PlaneWalkCache {
    /// The cache the walk over every group of `file`, at `path`, needs: the largest row of chunks
    /// among the groups, which are read one after the other. A classic file stores no chunks and needs
    /// none.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError::Read`] when the file's chunk layout cannot be read.
    pub fn of(file: &NcFile, path: &Path, groups: &[GridGroup<'_>]) -> Result<PlaneWalkCache, NetCdfIngestError> {
        match file.format() {
            NcFormat::Classic | NcFormat::Offset64 | NcFormat::Cdf5 => Ok(PlaneWalkCache::default()),
            NcFormat::Nc4 | NcFormat::Nc4Classic => {
                let hdf5 = Hdf5File::open(path).map_err(netcdf_reader::Error::from)?;
                groups.iter().try_fold(PlaneWalkCache::default(), |largest, group| {
                    let row = group
                        .variables
                        .iter()
                        .map(|variable| variable_row(&hdf5, &group.layout, variable))
                        .try_fold(PlaneWalkCache::default(), |row, variable| variable.map(|variable| row.plus(variable)))?;
                    Ok(largest.max(row))
                })
            }
        }
    }

    /// The row of chunks of one variable whose dimensions have `sizes` and whose chunks `chunk`
    /// elements of `element_size` bytes each, walked along the facet dimensions at `facets`, in
    /// dimension order, with the latitude and longitude dimensions at `horizontal`.
    ///
    /// A variable whose chunks each hold one plane along every facet dimension is read chunk by chunk,
    /// plane by plane, and needs no row.
    fn row(facets: &[usize], horizontal: [usize; 2], sizes: &[u64], chunk: &[u32], element_size: usize) -> PlaneWalkCache {
        let extent = |position: usize| chunk.get(position).copied().map_or(1, u64::from);
        let Some(slowest) = facets.iter().position(|&position| extent(position) > 1) else {
            return PlaneWalkCache::default();
        };
        let chunks_along = |position: usize| sizes.get(position).map_or(1, |&size| size.div_ceil(extent(position).max(1)));
        let slots = facets[slowest + 1..]
            .iter()
            .copied()
            .chain(horizontal)
            .map(chunks_along)
            .fold(1_u64, u64::saturating_mul);
        let chunk_bytes = chunk
            .iter()
            .map(|&extent| u64::from(extent))
            .fold(u64::try_from(element_size).unwrap_or(u64::MAX), u64::saturating_mul);
        PlaneWalkCache {
            slots,
            bytes: slots.saturating_mul(chunk_bytes),
        }
    }

    /// The options to open the file with so its cache holds the row, or `None` when the reader's default
    /// cache already holds it. A row past [`ROW_BYTES_LIMIT`] is not cached whole: the file is read with
    /// the default cache, decompressing each chunk once for every plane it holds, and a warning says so.
    #[must_use]
    pub fn open_options(self) -> Option<NcOpenOptions> {
        let defaults = NcOpenOptions::default();
        let (Ok(slots), Ok(bytes)) = (usize::try_from(self.slots), usize::try_from(self.bytes)) else {
            return over_limit(self);
        };
        if slots <= defaults.chunk_cache_slots && bytes <= defaults.chunk_cache_bytes {
            return None;
        }
        if self.bytes > ROW_BYTES_LIMIT {
            return over_limit(self);
        }
        Some(NcOpenOptions {
            chunk_cache_slots: slots.max(defaults.chunk_cache_slots),
            chunk_cache_bytes: bytes.max(defaults.chunk_cache_bytes),
            ..defaults
        })
    }

    /// The rows of two variables read together.
    const fn plus(self, other: PlaneWalkCache) -> PlaneWalkCache {
        PlaneWalkCache {
            slots: self.slots.saturating_add(other.slots),
            bytes: self.bytes.saturating_add(other.bytes),
        }
    }

    /// The larger of two rows read one after the other, dimension by dimension.
    fn max(self, other: PlaneWalkCache) -> PlaneWalkCache {
        PlaneWalkCache {
            slots: self.slots.max(other.slots),
            bytes: self.bytes.max(other.bytes),
        }
    }
}

/// Warns that a row is too large to cache whole, leaving the reader's default cache in place.
fn over_limit(cache: PlaneWalkCache) -> Option<NcOpenOptions> {
    tracing::warn!(
        chunks = cache.slots,
        bytes = cache.bytes,
        "NetCDF-4 grid: one row of chunks is larger than 1 GiB, so each chunk is decompressed again for every plane it holds"
    );
    None
}

/// The row of chunks of one data variable of a grid group, or none when it is not chunked.
fn variable_row(hdf5: &Hdf5File, layout: &GridLayout<'_>, variable: &NcVariable) -> Result<PlaneWalkCache, NetCdfIngestError> {
    let dataset = hdf5.dataset(variable.name()).map_err(netcdf_reader::Error::from)?;
    let Some(chunk) = dataset.chunks() else {
        return Ok(PlaneWalkCache::default());
    };
    let element_size = dataset.raw_element_size().map_err(netcdf_reader::Error::from)?;
    let facets: Vec<usize> = layout.facets.iter().map(|axis| axis.position).collect();
    let sizes: Vec<u64> = variable.dimensions().iter().map(|dimension| dimension.size).collect();
    Ok(PlaneWalkCache::row(
        &facets,
        [layout.latitude.position, layout.longitude.position],
        &sizes,
        &chunk,
        element_size,
    ))
}

#[cfg(test)]
mod tests {
    use crate::{
        netcdf::{
            fixture::{coordinate, variable, write},
            grid::{plane::ingest_grid_group, plane_walk_cache::PlaneWalkCache, variables::grid_groups},
            nonexistent_dates::NonexistentDateLog,
            skipped_variables::SkippedVariableLog,
        },
        record_batches::RecordBatches,
    };
    use cassiopeia_common::channel::ChannelSender;
    use netcdf_reader::NcFile;
    use netcdf_writer::{NcFileBuilder, NcWriteFormat};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::mpsc::sync_channel, thread};
    use temp_dir::TempDir;

    /// The chunks decompressed while every plane of the grid at `path` is read through `file`.
    fn decompressed(path: &Path, file: &NcFile) -> u64 {
        let opened = NcFile::open(path).unwrap();
        let groups = grid_groups(opened.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let (sender, receiver) = sync_channel(16);
        let drain = thread::spawn(move || receiver.iter().count());
        let sender = ChannelSender::bounded(sender);
        let mut batches = RecordBatches::new(&sender, 4096);
        let mut nonexistent = NonexistentDateLog::default();
        ingest_grid_group(file, &groups[0], &mut nonexistent, &mut batches).unwrap();
        batches.finish().unwrap();
        drop(sender);
        drain.join().unwrap();
        file.chunk_cache_stats().unwrap().misses
    }

    #[test]
    fn a_grid_read_through_a_cache_holding_a_row_decompresses_each_chunk_once() {
        // 20 steps of a 100 by 100 grid in chunks of 10 steps by 4 by 4 cells: 625 chunks to a row, more
        // than the reader's default 521 slots, and 1 250 chunks in all.
        let mut builder = NcFileBuilder::new();
        let steps: Vec<f64> = (0..20).map(f64::from).collect();
        let time = coordinate(&mut builder, "time", &steps, &[("standard_name", "time"), ("units", "hours since 2026-01-01")]);
        let cells: Vec<f64> = (0..100).map(|index| 40.0 + f64::from(index) / 10.0).collect();
        let latitude = coordinate(&mut builder, "lat", &cells, &[("units", "degrees_north")]);
        let longitude = coordinate(&mut builder, "lon", &cells, &[("units", "degrees_east")]);
        let values: Vec<f64> = (0..200_000_u32).map(|index| f64::from(index % 997)).collect();
        let temperature = variable(&mut builder, "t", &[time, latitude, longitude], &values, &[("units", "K")]);
        builder.set_variable_chunking(temperature, [10_u64, 4, 4]).unwrap();
        builder.set_variable_deflate(temperature, Some(1), true).unwrap();
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("grid.nc");
        write(&builder, &path, NcWriteFormat::Nc4);

        let file = NcFile::open(&path).unwrap();
        let groups = grid_groups(file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let cache = PlaneWalkCache::of(&file, &path, &groups).unwrap();
        assert_eq!(
            cache,
            PlaneWalkCache {
                slots: 625,
                bytes: 625 * 10 * 4 * 4 * 8
            }
        );
        let widened = NcFile::open_with_options(&path, cache.open_options().unwrap()).unwrap();

        assert_eq!(decompressed(&path, &widened), 1250);
        assert_eq!(decompressed(&path, &NcFile::open(&path).unwrap()), 20 * 625);
    }

    #[test]
    fn a_grid_chunked_along_time_needs_every_chunk_of_one_hundred_time_steps() {
        // 1 000 hourly steps of a 100 by 100 float grid in chunks of 100 steps by 4 by 4 cells.
        let row = PlaneWalkCache::row(&[0], [1, 2], &[1000, 100, 100], &[100, 4, 4], 4);
        assert_eq!(row, PlaneWalkCache { slots: 625, bytes: 4_000_000 });
    }

    #[test]
    fn three_variables_read_together_need_their_rows_at_once() {
        let row = PlaneWalkCache::row(&[0], [1, 2], &[1000, 100, 100], &[100, 4, 4], 4);
        let group = row.plus(row).plus(row);
        assert_eq!(
            group,
            PlaneWalkCache {
                slots: 1875,
                bytes: 12_000_000
            }
        );
        assert!(group.open_options().is_some_and(|options| options.chunk_cache_slots == 1875));
    }

    #[test]
    fn chunks_of_one_time_step_need_no_row() {
        let row = PlaneWalkCache::row(&[0], [1, 2], &[1000, 100, 100], &[1, 50, 50], 4);
        assert_eq!(row, PlaneWalkCache::default());
        assert!(row.open_options().is_none());
    }

    #[test]
    fn a_row_spans_every_dimension_faster_than_the_first_one_chunked_across_planes() {
        // Time, then 37 pressure levels: chunks of 10 steps by one level hold every level and the plane.
        let along_time = PlaneWalkCache::row(&[0, 1], [2, 3], &[24, 37, 100, 100], &[10, 1, 50, 50], 8);
        assert_eq!(along_time.slots, 37 * 4);
        // Chunks of one step by 5 levels hold only the plane, since time varies slower than levels.
        let along_levels = PlaneWalkCache::row(&[0, 1], [2, 3], &[24, 37, 100, 100], &[1, 5, 50, 50], 8);
        assert_eq!(
            along_levels,
            PlaneWalkCache {
                slots: 4,
                bytes: 4 * 5 * 50 * 50 * 8
            }
        );
    }

    #[test]
    fn a_plane_stored_before_its_time_dimension_still_counts_the_whole_plane() {
        let row = PlaneWalkCache::row(&[2], [0, 1], &[100, 100, 1000], &[4, 4, 100], 4);
        assert_eq!(row.slots, 625);
    }

    #[test]
    fn a_partial_last_chunk_counts_as_a_chunk() {
        let row = PlaneWalkCache::row(&[0], [1, 2], &[10, 10, 10], &[5, 3, 3], 4);
        assert_eq!(row.slots, 16);
    }

    #[test]
    fn a_row_within_the_default_cache_keeps_it() {
        let row = PlaneWalkCache::row(&[0], [1, 2], &[1000, 100, 100], &[100, 10, 10], 4);
        assert_eq!(row.slots, 100);
        assert!(row.open_options().is_none());
    }

    #[test]
    fn a_row_larger_than_the_limit_keeps_the_default_cache() {
        let row = PlaneWalkCache::row(&[0], [1, 2], &[1000, 20_000, 20_000], &[100, 100, 100], 4);
        assert!(row.bytes > 1 << 30);
        assert!(row.open_options().is_none());
    }

    #[test]
    fn the_larger_of_two_groups_read_in_turn_is_the_one_cached() {
        let small = PlaneWalkCache { slots: 10, bytes: 900 };
        let large = PlaneWalkCache { slots: 700, bytes: 100 };
        assert_eq!(small.max(large), PlaneWalkCache { slots: 700, bytes: 900 });
    }
}
