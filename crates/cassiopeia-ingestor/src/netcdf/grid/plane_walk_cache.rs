use crate::netcdf::{
    chunk_cache_size::{CacheSizing, ChunkCacheSize},
    error::NetCdfIngestError,
    grid::variables::{GridGroup, GridLayout},
    variable_chunks::VariableChunks,
};
use hdf5_reader::Hdf5File;
use netcdf_reader::{NcFile, NcFormat, NcVariable};
use std::path::Path;

/// How to open a grid's file for the walk over the latitude-longitude planes of every group: with a
/// chunk cache that holds the largest row of chunks among the groups, which are read one after the
/// other, so each chunk is decompressed once.
///
/// The planes are read one at a time, in row-major order of their other dimensions. A chunk that spans
/// several planes along one of those dimensions serves each of them, so it has to stay cached from the
/// first plane it serves to the last, while the walk reads every chunk of the faster dimensions and of
/// the whole plane in between. Those chunks are a row of chunks: one chunk along the slowest dimension
/// whose chunks span more than one plane, and the full extent of every faster dimension. The reader
/// keeps one least-recently-used cache per file, shared by every variable read together, so a row of
/// all of a group's variables has to fit at once. When it does not, every chunk is evicted before its
/// next plane and decompressed again for each plane it holds.
///
/// A classic file stores no chunks and keeps the default cache, and so does a file whose row the
/// default cache holds. A row past 1 GiB is not cached whole: the file keeps the default cache,
/// decompressing each chunk once for every plane it holds, and a warning says so.
///
/// # Errors
///
/// Returns [`NetCdfIngestError::Read`] when the file's chunk layout cannot be read.
pub fn plane_walk_cache(file: &NcFile, path: &Path, groups: &[GridGroup<'_>]) -> Result<CacheSizing, NetCdfIngestError> {
    let largest = match file.format() {
        NcFormat::Classic | NcFormat::Offset64 | NcFormat::Cdf5 => ChunkCacheSize::default(),
        NcFormat::Nc4 | NcFormat::Nc4Classic => {
            let hdf5 = Hdf5File::open(path).map_err(netcdf_reader::Error::from)?;
            groups.iter().try_fold(ChunkCacheSize::default(), |largest, group| {
                let row = group
                    .variables
                    .iter()
                    .map(|variable| variable_row(&hdf5, &group.layout, variable))
                    .try_fold(ChunkCacheSize::default(), |row, variable| variable.map(|variable| row.plus(variable)))?;
                Ok::<_, NetCdfIngestError>(largest.max(row))
            })?
        }
    };
    let sizing = largest.widened();
    if let CacheSizing::OverLimit = sizing {
        tracing::warn!(
            chunks = largest.slots(),
            bytes = largest.bytes(),
            "NetCDF-4 grid: one row of chunks is larger than 1 GiB, so each chunk is decompressed again for every plane it holds"
        );
    }
    Ok(sizing)
}

/// The row of chunks of one variable whose dimensions have `sizes`, stored in `chunks`, walked along
/// the facet dimensions at `facets`, in dimension order, with the latitude and longitude dimensions at
/// `horizontal`.
///
/// A variable whose chunks each hold one plane along every facet dimension is read chunk by chunk,
/// plane by plane, and needs no row.
fn row(facets: &[usize], horizontal: [usize; 2], sizes: &[u64], chunks: &VariableChunks) -> ChunkCacheSize {
    let Some(slowest) = facets.iter().position(|&position| chunks.extent(position) > 1) else {
        return ChunkCacheSize::default();
    };
    let chunks_along = |position: usize| sizes.get(position).map_or(1, |&size| chunks.along(position, size));
    let slots = facets[slowest + 1..]
        .iter()
        .copied()
        .chain(horizontal)
        .map(chunks_along)
        .fold(1_u64, u64::saturating_mul);
    ChunkCacheSize::of_chunks(slots, chunks.bytes())
}

/// The row of chunks of one data variable of a grid group, or none when it is not chunked.
fn variable_row(hdf5: &Hdf5File, layout: &GridLayout<'_>, variable: &NcVariable) -> Result<ChunkCacheSize, NetCdfIngestError> {
    let Some(chunks) = VariableChunks::of(hdf5, variable)? else {
        return Ok(ChunkCacheSize::default());
    };
    let facets: Vec<usize> = layout.facets.iter().map(|axis| axis.position).collect();
    let sizes: Vec<u64> = variable.dimensions().iter().map(|dimension| dimension.size).collect();
    Ok(row(&facets, [layout.latitude.position, layout.longitude.position], &sizes, &chunks))
}

#[cfg(test)]
mod tests {
    use crate::{
        netcdf::{
            chunk_cache_size::{CacheSizing, ChunkCacheSize},
            fixture::{coordinate, variable, write},
            grid::{
                plane::ingest_grid_group,
                plane_walk_cache::{plane_walk_cache, row},
                variables::grid_groups,
            },
            nonexistent_dates::NonexistentDateLog,
            skipped_variables::SkippedVariableLog,
            variable_chunks::VariableChunks,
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
        let CacheSizing::Sized(options) = plane_walk_cache(&file, &path, &groups).unwrap() else {
            panic!("expected a widened cache");
        };
        assert_eq!((options.chunk_cache_slots, options.chunk_cache_bytes), (625, 64 << 20));
        let widened = NcFile::open_with_options(&path, options).unwrap();

        assert_eq!(decompressed(&path, &widened), 1250);
        assert_eq!(decompressed(&path, &NcFile::open(&path).unwrap()), 20 * 625);
    }

    #[test]
    fn a_grid_chunked_along_time_needs_every_chunk_of_one_hundred_time_steps() {
        // 1 000 hourly steps of a 100 by 100 float grid in chunks of 100 steps by 4 by 4 cells.
        let row = row(&[0], [1, 2], &[1000, 100, 100], &VariableChunks::new(vec![100, 4, 4], 4));
        assert_eq!(row, ChunkCacheSize::of_chunks(625, 6_400));
    }

    #[test]
    fn three_variables_read_together_need_their_rows_at_once() {
        let row = row(&[0], [1, 2], &[1000, 100, 100], &VariableChunks::new(vec![100, 4, 4], 4));
        let group = row.plus(row).plus(row);
        assert_eq!(group, ChunkCacheSize::of_chunks(1875, 6_400));
        assert!(matches!(group.widened(), CacheSizing::Sized(options) if options.chunk_cache_slots == 1875));
    }

    #[test]
    fn chunks_of_one_time_step_need_no_row() {
        let row = row(&[0], [1, 2], &[1000, 100, 100], &VariableChunks::new(vec![1, 50, 50], 4));
        assert_eq!(row, ChunkCacheSize::default());
    }

    #[test]
    fn a_row_spans_every_dimension_faster_than_the_first_one_chunked_across_planes() {
        // Time, then 37 pressure levels: chunks of 10 steps by one level hold every level and the plane.
        let along_time = row(&[0, 1], [2, 3], &[24, 37, 100, 100], &VariableChunks::new(vec![10, 1, 50, 50], 8));
        assert_eq!(along_time.slots(), 37 * 4);
        // Chunks of one step by 5 levels hold only the plane, since time varies slower than levels.
        let along_levels = row(&[0, 1], [2, 3], &[24, 37, 100, 100], &VariableChunks::new(vec![1, 5, 50, 50], 8));
        assert_eq!(along_levels, ChunkCacheSize::of_chunks(4, 5 * 50 * 50 * 8));
    }

    #[test]
    fn a_plane_stored_before_its_time_dimension_still_counts_the_whole_plane() {
        let row = row(&[2], [0, 1], &[100, 100, 1000], &VariableChunks::new(vec![4, 4, 100], 4));
        assert_eq!(row.slots(), 625);
    }

    #[test]
    fn a_partial_last_chunk_counts_as_a_chunk() {
        let row = row(&[0], [1, 2], &[10, 10, 10], &VariableChunks::new(vec![5, 3, 3], 4));
        assert_eq!(row.slots(), 16);
    }

    #[test]
    fn a_row_within_the_default_cache_keeps_it() {
        let row = row(&[0], [1, 2], &[1000, 100, 100], &VariableChunks::new(vec![100, 10, 10], 4));
        assert_eq!(row.slots(), 100);
        assert!(matches!(row.widened(), CacheSizing::Default));
    }

    #[test]
    fn a_row_larger_than_the_limit_keeps_the_default_cache() {
        let row = row(&[0], [1, 2], &[1000, 20_000, 20_000], &VariableChunks::new(vec![100, 100, 100], 4));
        assert!(row.bytes() > 1 << 30);
        assert!(matches!(row.widened(), CacheSizing::OverLimit));
    }
}
