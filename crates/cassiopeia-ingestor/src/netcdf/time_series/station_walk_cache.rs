use crate::netcdf::{
    chunk_cache_size::{CacheSizing, ChunkCacheSize},
    error::NetCdfIngestError,
    time_series::{
        layout::{Arrangement, ObservationAxis, ObservationLayout},
        read_values::Reading,
        series::TimeSeries,
    },
    variable_chunks::VariableChunks,
};
use hdf5_reader::Hdf5File;
use netcdf_reader::{NcFile, NcFormat, NcVariable};
use std::{num::NonZeroUsize, path::Path};

/// How to open a station file for the walk over its blocks of observations: with a chunk cache that
/// holds every chunk a later block reads again, so each chunk is decompressed once, and no other, so
/// memory holds no chunk the walk is done with.
///
/// The blocks of a multidimensional layout cover one station, or one run of stations, after the other.
/// A chunk that spans several stations serves each of them in turn, so it has to stay cached from the
/// first station it serves to the last, while the walk reads the station's other chunks along the
/// element dimension in between. Those chunks are a column of chunks: the chunks along the instance
/// dimension one block's stations touch, by every chunk along the element dimension. A block also
/// leaves the chunk it ends in to the next one. The reader keeps one least-recently-used cache per file,
/// shared by every variable read block by block, so the chunks of all of them have to fit at once; when
/// they do not, a chunk that spans several stations is decompressed again for every station it holds.
///
/// The default cache would keep up to 64 MiB of chunks after the walk is done with them, such as the
/// columns of the stations before, so the cache is sized to the chunks exactly, smaller than the
/// default when they are fewer. A classic file stores no chunks and keeps the default cache. Chunks past
/// 1 GiB are not cached whole: the file keeps the default cache, and a warning says so.
///
/// # Errors
///
/// Returns [`NetCdfIngestError::Read`] when the file's chunk layout cannot be read.
pub fn station_walk_cache(file: &NcFile, path: &Path, series: &TimeSeries<'_>, block_length: NonZeroUsize) -> Result<CacheSizing, NetCdfIngestError> {
    match file.format() {
        NcFormat::Classic | NcFormat::Offset64 | NcFormat::Cdf5 => return Ok(CacheSizing::Default),
        NcFormat::Nc4 | NcFormat::Nc4Classic => {}
    }
    let hdf5 = Hdf5File::open(path).map_err(netcdf_reader::Error::from)?;
    let span = BlockSpan::of(&series.layout, block_length);
    let needed = block_variables(series).try_fold(ChunkCacheSize::default(), |needed, variable| {
        Ok::<_, NetCdfIngestError>(needed.plus(variable_cache(&hdf5, &series.layout, span, variable)?))
    })?;
    let sizing = needed.exact();
    if let CacheSizing::OverLimit = sizing {
        tracing::warn!(
            chunks = needed.slots(),
            bytes = needed.bytes(),
            "NetCDF-4 station file: the chunks its blocks share are larger than 1 GiB, so a chunk that spans several stations is decompressed again for every station it holds"
        );
    }
    Ok(sizing)
}

/// The variables of `series` read block by block, with the index of an indexed ragged array, which
/// each block reads for its own elements.
fn block_variables<'s, 'f>(series: &'s TimeSeries<'f>) -> impl Iterator<Item = &'f NcVariable> + 's {
    let index = match series.layout.arrangement() {
        Arrangement::Indexed { index } => Some(*index),
        Arrangement::Multidimensional | Arrangement::Contiguous { .. } => None,
    };
    [series.latitude, series.longitude, series.time]
        .into_iter()
        .chain(series.facets.iter().map(|(variable, _)| *variable))
        .chain(series.columns.iter().map(|(variable, _)| *variable))
        .filter(|variable| Reading::of(&series.layout, variable) == Reading::ByBlock)
        .chain(index)
}

/// The most stations and elements one block spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BlockSpan {
    stations: u64,
    elements: u64,
}

impl BlockSpan {
    /// The span of a block of at most `block_length` observations of `layout`: in a multidimensional
    /// layout, as many whole stations as fit, or a run of one station's elements; in a ragged layout, a
    /// run of elements, which may belong to any station.
    fn of(layout: &ObservationLayout<'_>, block_length: NonZeroUsize) -> BlockSpan {
        let length = block_length.get();
        let (stations, elements) = match layout.arrangement() {
            Arrangement::Multidimensional if layout.elements() <= length => ((length / layout.elements().max(1)).max(1), layout.elements()),
            Arrangement::Multidimensional => (1, length),
            Arrangement::Contiguous { .. } | Arrangement::Indexed { .. } => (layout.stations(), length.min(layout.elements())),
        };
        let wide = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
        BlockSpan {
            stations: wide(stations),
            elements: wide(elements),
        }
    }
}

/// The chunks of `variable` the walk keeps cached: those one block touches, and the whole column along
/// the element dimension of a multidimensional layout's chunks that span several stations.
fn variable_cache(hdf5: &Hdf5File, layout: &ObservationLayout<'_>, span: BlockSpan, variable: &NcVariable) -> Result<ChunkCacheSize, NetCdfIngestError> {
    let Some(chunks) = VariableChunks::of(hdf5, variable)? else {
        return Ok(ChunkCacheSize::default());
    };
    Ok(ChunkCacheSize::of_chunks(column_slots(layout, span, variable, &chunks), chunks.bytes()))
}

/// The chunks of `variable`, stored in `chunks`, that the walk over blocks of `span` keeps cached.
fn column_slots(layout: &ObservationLayout<'_>, span: BlockSpan, variable: &NcVariable, chunks: &VariableChunks) -> u64 {
    let dimensions = variable.dimensions();
    let spans_stations = match layout.arrangement() {
        Arrangement::Multidimensional => dimensions
            .iter()
            .enumerate()
            .any(|(position, dimension)| layout.axis(dimension) == Some(ObservationAxis::Instance) && chunks.extent(position) > 1),
        Arrangement::Contiguous { .. } | Arrangement::Indexed { .. } => false,
    };
    dimensions
        .iter()
        .enumerate()
        .map(|(position, dimension)| {
            let along = chunks.along(position, dimension.size);
            match layout.axis(dimension) {
                Some(ObservationAxis::Instance) => touched(span.stations, chunks.extent(position), along),
                Some(ObservationAxis::Element) if spans_stations => along,
                Some(ObservationAxis::Element) => touched(span.elements, chunks.extent(position), along),
                Some(ObservationAxis::Single) | None => 1,
            }
        })
        .fold(1_u64, u64::saturating_mul)
}

/// The most chunks of `extent` values, `along` of them in all, that a run of `window` consecutive
/// values touches: one more than it covers when it starts inside a chunk.
fn touched(window: u64, extent: u64, along: u64) -> u64 {
    window.saturating_sub(1).div_ceil(extent).saturating_add(1).min(along)
}

#[cfg(test)]
mod tests {
    use crate::{
        netcdf::{
            chunk_cache_size::CacheSizing,
            fixture::{coordinate, variable, write},
            nonexistent_dates::NonexistentDateLog,
            skipped_variables::SkippedVariableLog,
            time_series::{
                fixture::{LATITUDE, LONGITUDE, TIME, feature, stations},
                observations::ingest_time_series,
                series::TimeSeries,
                station_walk_cache::{BlockSpan, column_slots, station_walk_cache, touched},
            },
            variable_chunks::VariableChunks,
        },
        record_batches::RecordBatches,
    };
    use cassiopeia_common::channel::ChannelSender;
    use hdf5_reader::Hdf5File;
    use netcdf_reader::NcFile;
    use netcdf_writer::{DimensionId, NcFileBuilder, NcWriteFormat};
    use pretty_assertions::assert_eq;
    use std::{num::NonZeroUsize, path::Path, sync::mpsc::sync_channel, thread};
    use temp_dir::TempDir;

    /// Two stations observed at `steps` times in a `NetCDF-4` file whose `temp(station, time)` is
    /// stored in chunks of both stations by two steps, and whose time coordinate, read whole before the
    /// blocks, in four chunks, written to `path`.
    fn chunked_across_stations(path: &Path, steps: u32) {
        let (builder, _) = across_stations(steps);
        write(&builder, path, NcWriteFormat::Nc4);
    }

    /// The file [`chunked_across_stations`] writes, still to be written, with its time dimension.
    fn across_stations(steps: u32) -> (NcFileBuilder, DimensionId) {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let times: Vec<f64> = (0..steps).map(f64::from).collect();
        let time = builder.add_dimension("time", u64::from(steps)).unwrap();
        let time_coordinate = variable(&mut builder, "time", &[time], &times, TIME);
        builder.set_variable_chunking(time_coordinate, [u64::from(steps / 4)]).unwrap();
        let values: Vec<f64> = (0..2 * steps).map(|value| f64::from(value % 97)).collect();
        let temp = variable(&mut builder, "temp", &[station, time], &values, &[("coordinates", "lat lon station_name")]);
        builder.set_variable_chunking(temp, [2_u64, 2]).unwrap();
        builder.set_variable_deflate(temp, Some(1), true).unwrap();
        (builder, time)
    }

    /// The chunks decompressed while the station file at `path` is read through `reader` in blocks of
    /// `block_length` observations.
    fn decompressed(path: &Path, reader: &NcFile, block_length: NonZeroUsize) -> u64 {
        let file = NcFile::open(path).unwrap();
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let (sender, receiver) = sync_channel(16);
        let drain = thread::spawn(move || receiver.iter().count());
        let sender = ChannelSender::bounded(sender);
        let mut batches = RecordBatches::new(&sender, 4096);
        ingest_time_series(reader, &series, block_length, &mut NonexistentDateLog::default(), &mut batches).unwrap();
        batches.finish().unwrap();
        drop(sender);
        drain.join().unwrap();
        reader.chunk_cache_stats().unwrap().misses
    }

    #[test]
    fn a_run_touches_one_more_chunk_than_it_covers_unless_it_covers_them_all() {
        assert_eq!(touched(1, 34, 3), 1);
        assert_eq!(touched(65_536, 200_000, 1), 1);
        assert_eq!(touched(65_536, 50_000, 4), 3);
        assert_eq!(touched(65, 50, 2), 2);
        assert_eq!(touched(100, 1, 100), 100);
    }

    #[test]
    fn chunks_spanning_stations_keep_their_column_and_others_the_chunks_one_block_touches() {
        // Four stations observed at ten times: `temp` in chunks of two stations by three steps, `rh` in
        // chunks of one station by three steps.
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 4).unwrap();
        variable(&mut builder, "lat", &[station], &[46.0, 46.5, 47.0, 47.5], LATITUDE);
        variable(&mut builder, "lon", &[station], &[14.0, 14.5, 15.0, 15.5], LONGITUDE);
        let times: Vec<f64> = (0..10).map(f64::from).collect();
        let time = coordinate(&mut builder, "time", &times, TIME);
        let temp = variable(&mut builder, "temp", &[station, time], &[1.0; 40], &[("coordinates", "lat lon")]);
        builder.set_variable_chunking(temp, [2_u64, 3]).unwrap();
        let rh = variable(&mut builder, "rh", &[station, time], &[1.0; 40], &[("coordinates", "lat lon")]);
        builder.set_variable_chunking(rh, [1_u64, 3]).unwrap();
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(&builder, &path, NcWriteFormat::Nc4);

        let file = NcFile::open(&path).unwrap();
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let hdf5 = Hdf5File::open(&path).unwrap();
        let slots = |name: &str, block_length: usize| {
            let variable = file.variable(name).unwrap();
            let chunks = VariableChunks::of(&hdf5, variable).unwrap().unwrap();
            let span = BlockSpan::of(&series.layout, NonZeroUsize::new(block_length).unwrap());
            column_slots(&series.layout, span, variable, &chunks)
        };

        // Blocks of four observations hold a run of one station's elements: `temp` keeps its column of
        // four chunks along time, and `rh` the two chunks a run of four steps touches.
        assert_eq!((slots("temp", 4), slots("rh", 4)), (4, 2));
        // Blocks of 25 observations hold two whole stations, which can touch two rows of either
        // variable's chunks, each of four chunks along time.
        assert_eq!((slots("temp", 25), slots("rh", 25)), (8, 8));
    }

    #[test]
    fn a_file_chunked_across_stations_is_read_through_a_cache_holding_a_column_and_decompresses_each_chunk_once() {
        // 1 200 steps in chunks of two: 600 chunks along time, more than the default 521 slots.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        chunked_across_stations(&path, 1_200);
        let block_length = NonZeroUsize::new(100).unwrap();

        let file = NcFile::open(&path).unwrap();
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let CacheSizing::Sized(options) = station_walk_cache(&file, &path, &series, block_length).unwrap() else {
            panic!("expected a sized cache");
        };
        assert_eq!((options.chunk_cache_slots, options.chunk_cache_bytes), (600, usize::MAX));
        let sized = NcFile::open_with_options(&path, options).unwrap();

        // The time coordinate's four chunks are read whole, before the blocks.
        assert_eq!(decompressed(&path, &sized, block_length), 4 + 600);
        assert_eq!(decompressed(&path, &NcFile::open(&path).unwrap(), block_length), 4 + 2 * 600);
    }

    #[test]
    fn a_column_over_the_time_the_stations_share_is_read_once_and_takes_no_slot_from_the_walk() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        let (mut builder, time) = across_stations(1_200);
        let pressures: Vec<f64> = (0..1_200).map(f64::from).collect();
        let pressure = variable(&mut builder, "pressure", &[time], &pressures, &[]);
        builder.set_variable_chunking(pressure, [300_u64]).unwrap();
        write(&builder, &path, NcWriteFormat::Nc4);
        let block_length = NonZeroUsize::new(100).unwrap();

        let file = NcFile::open(&path).unwrap();
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let CacheSizing::Sized(options) = station_walk_cache(&file, &path, &series, block_length).unwrap() else {
            panic!("expected a sized cache");
        };
        assert_eq!(options.chunk_cache_slots, 600);
        let sized = NcFile::open_with_options(&path, options).unwrap();

        // The four chunks of the time coordinate and the four of `pressure` are read whole, before the
        // blocks, and every chunk of `temp` is still decompressed once.
        assert_eq!(decompressed(&path, &sized, block_length), 4 + 4 + 600);
    }

    #[test]
    fn a_column_the_default_cache_would_hold_takes_a_cache_of_that_column_alone() {
        // 100 steps in chunks of two: a column of 50 chunks, well within the default 521 slots.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        chunked_across_stations(&path, 100);
        let block_length = NonZeroUsize::new(10).unwrap();

        let file = NcFile::open(&path).unwrap();
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let CacheSizing::Sized(options) = station_walk_cache(&file, &path, &series, block_length).unwrap() else {
            panic!("expected a sized cache");
        };
        assert_eq!((options.chunk_cache_slots, options.chunk_cache_bytes), (50, usize::MAX));
        let sized = NcFile::open_with_options(&path, options).unwrap();

        // The four chunks of the time coordinate, read whole, take four of the 50 slots before the
        // blocks evict them, and each chunk is still decompressed once.
        assert_eq!(decompressed(&path, &sized, block_length), 4 + 50);
    }

    #[test]
    fn a_classic_file_keeps_the_default_cache() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let time = coordinate(&mut builder, "time", &[0.0, 1.0], TIME);
        variable(&mut builder, "temp", &[station, time], &[1.0; 4], &[("coordinates", "lat lon station_name")]);
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(&builder, &path, NcWriteFormat::Classic);

        let file = NcFile::open(&path).unwrap();
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let sizing = station_walk_cache(&file, &path, &series, NonZeroUsize::MIN).unwrap();
        assert!(matches!(sizing, CacheSizing::Default));
    }
}
