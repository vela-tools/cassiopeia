use crate::netcdf::{
    decode::Decode,
    error::NetCdfIngestError,
    time_series::layout::{Arrangement, Observation, ObservationLayout, whole},
};
use derive_more::Debug;
use netcdf_reader::{NcDimension, NcFile, NcVariable};
use std::{num::NonZeroUsize, ops::Range};

/// The most observations one block holds: 65 536, so a block's values of one numeric variable take
/// half a mebibyte, whatever the size of the file.
pub const BLOCK_OBSERVATIONS: NonZeroUsize = NonZeroUsize::MIN.saturating_add(65_535);

/// The stations and elements a read covers: every one for a variable read whole, those of one block
/// for a variable read block by block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// The stations, as indices along the instance dimension.
    pub stations: Range<usize>,
    /// The elements, as indices along the element dimension.
    pub elements: Range<usize>,
}

/// Whether a block's elements were already read for the stations of an earlier block.
///
/// The stations of a multidimensional layout share its elements, and its blocks cover one station, or
/// one run of stations, after the other. A variable over the element dimension alone, such as the
/// `time(time)` of the orthogonal layout, is therefore read again for every later station.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementPass {
    /// The block holds the first station, or the layout is ragged, whose elements are each read once.
    First,
    /// The block's elements were read for an earlier station.
    Repeat,
}

/// A stretch of a time series' observations, read together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationBlock {
    /// The stations and elements the block's observations lie within.
    window: Window,
    /// Whether its elements were read before.
    pass: ElementPass,
    /// Its observations, in file order.
    observations: Vec<Observation>,
}

impl ObservationBlock {
    /// The stations and elements the block's observations lie within, over which a variable that varies
    /// by observation is read for it.
    #[must_use]
    pub const fn window(&self) -> &Window {
        &self.window
    }

    /// The block's observations, in file order.
    #[must_use]
    pub fn observations(&self) -> &[Observation] {
        &self.observations
    }

    /// Whether the block reads values of a variable over `dimensions` that no earlier block read: always
    /// in its first pass over its elements, and in a later one only for a variable that also varies by
    /// station.
    #[must_use]
    pub fn reads_anew(&self, layout: &ObservationLayout<'_>, dimensions: &[NcDimension]) -> bool {
        match self.pass {
            ElementPass::First => true,
            ElementPass::Repeat => layout.varies_by_station(dimensions),
        }
    }
}

/// Where the next block starts.
#[derive(Debug, Clone, Copy, Default)]
struct Cursor {
    station: usize,
    element: usize,
}

/// The observations of a time series, in file order, a block of at most a given number at a time.
///
/// A multidimensional layout is read station by station. A station with more elements than a block
/// holds is read in runs of elements, and stations with fewer are read several to a block, each with
/// all of its elements. A ragged layout is read in runs of elements, each observation with the station
/// its run or its index assigns it, and the indices of an indexed ragged array are read a run at a time.
#[derive(Debug)]
pub struct ObservationBlocks<'b, 'f> {
    #[debug(skip)]
    file: &'b NcFile,
    layout: &'b ObservationLayout<'f>,
    length: usize,
    next: Cursor,
}

impl<'b, 'f> ObservationBlocks<'b, 'f> {
    /// The blocks of at most `length` observations of `layout`, whose indices, if any, are read from
    /// `file`.
    #[must_use]
    pub fn new(file: &'b NcFile, layout: &'b ObservationLayout<'f>, length: NonZeroUsize) -> ObservationBlocks<'b, 'f> {
        ObservationBlocks {
            file,
            layout,
            length: length.get(),
            next: Cursor::default(),
        }
    }

    /// The next block of a layout whose every station has every element.
    fn multidimensional(&mut self) -> Option<ObservationBlock> {
        let (stations, elements) = (self.layout.stations(), self.layout.elements());
        let Cursor { station, element } = self.next;
        if station >= stations || elements == 0 {
            return None;
        }
        let window = if elements <= self.length {
            let end = station.saturating_add(self.length / elements).min(stations);
            self.next = Cursor { station: end, element: 0 };
            Window {
                stations: station..end,
                elements: 0..elements,
            }
        } else {
            let end = element.saturating_add(self.length).min(elements);
            self.next = if end == elements {
                Cursor {
                    station: station + 1,
                    element: 0,
                }
            } else {
                Cursor { station, element: end }
            };
            Window {
                stations: station..station + 1,
                elements: element..end,
            }
        };
        let observations = window
            .stations
            .clone()
            .flat_map(|station| window.elements.clone().map(move |element| Observation { station, element }))
            .collect();
        let pass = if window.stations.start == 0 {
            ElementPass::First
        } else {
            ElementPass::Repeat
        };
        Some(ObservationBlock { window, pass, observations })
    }

    /// The next block of the contiguous ragged layout, whose stations' `runs` follow one another.
    fn contiguous(&mut self, runs: &[Range<usize>]) -> Option<ObservationBlock> {
        let end = runs.last().map_or(0, |run| run.end);
        let start = self.next.element;
        if start >= end {
            return None;
        }
        let elements = start..start.saturating_add(self.length).min(end);
        // Runs that end before the block, such as those of stations without observations, are passed.
        let first = (self.next.station..runs.len()).find(|&station| runs.get(station).is_some_and(|run| run.end > start))?;
        let observations: Vec<Observation> = runs
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(_, run)| run.start < elements.end)
            .flat_map(|(station, run)| (run.start.max(elements.start)..run.end.min(elements.end)).map(move |element| Observation { station, element }))
            .collect();
        let last = observations.last().map_or(first, |observation| observation.station);
        self.next = Cursor {
            station: first,
            element: elements.end,
        };
        Some(ObservationBlock {
            window: Window {
                stations: first..last + 1,
                elements,
            },
            pass: ElementPass::First,
            observations,
        })
    }

    /// The next block of the indexed ragged layout, whose elements name their stations in `index`.
    fn indexed(&mut self, index: &NcVariable) -> Option<Result<ObservationBlock, NetCdfIngestError>> {
        let elements = self.layout.elements();
        let start = self.next.element;
        if start >= elements {
            return None;
        }
        let block = start..start.saturating_add(self.length).min(elements);
        self.next.element = block.end;
        Some(indexed_block(self.file, self.layout, index, block))
    }
}

impl Iterator for ObservationBlocks<'_, '_> {
    type Item = Result<ObservationBlock, NetCdfIngestError>;

    fn next(&mut self) -> Option<Result<ObservationBlock, NetCdfIngestError>> {
        let layout = self.layout;
        match layout.arrangement() {
            Arrangement::Multidimensional => self.multidimensional().map(Ok),
            Arrangement::Contiguous { runs, .. } => self.contiguous(runs).map(Ok),
            Arrangement::Indexed { index } => self.indexed(index),
        }
    }
}

/// The block of the indexed ragged layout over `elements`: each element whose index is not masked, with
/// the station it names. An element whose index is masked belongs to no station and is no observation.
fn indexed_block(file: &NcFile, layout: &ObservationLayout<'_>, index: &NcVariable, elements: Range<usize>) -> Result<ObservationBlock, NetCdfIngestError> {
    let invalid = || NetCdfIngestError::InvalidRaggedArray {
        variable: index.name().to_owned(),
    };
    let read = Window {
        stations: 0..layout.stations(),
        elements: elements.clone(),
    };
    let selection = layout.selection(index.dimensions(), &read)?;
    let observations = Decode::MaskAndUnpack
        .read_slice(file, index, &selection)?
        .into_iter()
        .zip(elements.clone())
        .filter(|(station, _)| !station.is_nan())
        .map(|(station, element)| {
            let station = whole(station).filter(|station| *station < layout.stations()).ok_or_else(invalid)?;
            Ok(Observation { station, element })
        })
        .collect::<Result<Vec<_>, NetCdfIngestError>>()?;
    let stations = observations.iter().map(|observation| observation.station);
    let stations = match stations.clone().min().zip(stations.max()) {
        Some((first, last)) => first..last + 1,
        None => 0..0,
    };
    Ok(ObservationBlock {
        window: Window { stations, elements },
        pass: ElementPass::First,
        observations,
    })
}

#[cfg(test)]
mod tests {
    use crate::netcdf::{
        fixture::{annotate, variable, write},
        skipped_variables::SkippedVariableLog,
        time_series::{
            blocks::{ElementPass, ObservationBlock, Window},
            fixture::{LATITUDE, LONGITUDE, TIME, feature},
            layout::{Arrangement, Observation, ObservationLayout},
            stations::TimeSeriesCoordinates,
        },
    };
    use netcdf_reader::NcFile;
    use netcdf_writer::{DimensionId, NcFileBuilder, NcWriteFormat};
    use pretty_assertions::assert_eq;
    use std::{num::NonZeroUsize, ops::Range, path::PathBuf};
    use temp_dir::TempDir;

    /// Writes a `timeSeries` file of `stations` stations that `layout` completes, returning its path.
    fn written(dir: &TempDir, stations: u64, layout: impl FnOnce(&mut NcFileBuilder, DimensionId)) -> PathBuf {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", stations).unwrap();
        let positions: Vec<f64> = (0..stations).map(|index| 46.0 + f64::from(u32::try_from(index).unwrap())).collect();
        variable(&mut builder, "lat", &[station], &positions, LATITUDE);
        variable(&mut builder, "lon", &[station], &positions, LONGITUDE);
        layout(&mut builder, station);
        let path = dir.path().join("stations.nc");
        write(&builder, &path, NcWriteFormat::Classic);
        path
    }

    /// The blocks of at most `length` observations of the file at `path`.
    fn blocks(path: &PathBuf, length: usize) -> Vec<ObservationBlock> {
        let file = NcFile::open(path).unwrap();
        let root = file.root_group().unwrap();
        let coordinates = TimeSeriesCoordinates::find(root, &mut SkippedVariableLog::default()).unwrap();
        let layout = ObservationLayout::detect(&file, root, &coordinates).unwrap();
        layout.blocks(&file, NonZeroUsize::new(length).unwrap()).collect::<Result<_, _>>().unwrap()
    }

    /// Two stations observed at three times, the orthogonal layout.
    fn orthogonal(dir: &TempDir) -> PathBuf {
        written(dir, 2, |builder, station| {
            let time = builder.add_dimension("time", 3).unwrap();
            variable(builder, "time", &[time], &[0.0, 1.0, 2.0], TIME);
            variable(
                builder,
                "temp",
                &[station, time],
                &[10.0, 11.0, 12.0, 20.0, 21.0, 22.0],
                &[("coordinates", "lat lon")],
            );
        })
    }

    fn observations(pairs: &[(usize, usize)]) -> Vec<Observation> {
        pairs.iter().map(|&(station, element)| Observation { station, element }).collect()
    }

    fn block(stations: Range<usize>, elements: Range<usize>, pass: ElementPass, pairs: &[(usize, usize)]) -> ObservationBlock {
        ObservationBlock {
            window: Window { stations, elements },
            pass,
            observations: observations(pairs),
        }
    }

    #[test]
    fn a_station_with_more_elements_than_a_block_holds_is_read_in_runs_and_later_stations_repeat_them() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            blocks(&orthogonal(&dir), 2),
            vec![
                block(0..1, 0..2, ElementPass::First, &[(0, 0), (0, 1)]),
                block(0..1, 2..3, ElementPass::First, &[(0, 2)]),
                block(1..2, 0..2, ElementPass::Repeat, &[(1, 0), (1, 1)]),
                block(1..2, 2..3, ElementPass::Repeat, &[(1, 2)]),
            ]
        );
    }

    #[test]
    fn stations_with_fewer_elements_than_a_block_holds_are_read_several_to_a_block() {
        let dir = TempDir::new().unwrap();
        let path = orthogonal(&dir);
        assert_eq!(
            blocks(&path, 6),
            vec![block(0..2, 0..3, ElementPass::First, &[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)])]
        );
        assert_eq!(
            blocks(&path, 4),
            vec![
                block(0..1, 0..3, ElementPass::First, &[(0, 0), (0, 1), (0, 2)]),
                block(1..2, 0..3, ElementPass::Repeat, &[(1, 0), (1, 1), (1, 2)]),
            ]
        );
    }

    #[test]
    fn a_contiguous_ragged_block_assigns_each_element_to_the_run_holding_it() {
        let dir = TempDir::new().unwrap();
        // Three stations with 2, 0 and 3 observations, and one element past the last run.
        let path = written(&dir, 3, |builder, station| {
            let obs = builder.add_dimension("obs", 6).unwrap();
            let counts = builder.add_variable::<i32>("row_size", &[station]).unwrap();
            annotate(builder, counts, &[("sample_dimension", "obs")]);
            builder.write_variable(counts, &[2, 0, 3]).unwrap();
            variable(builder, "time", &[obs], &[0.0, 1.0, 0.0, 1.0, 2.0, 9.0], TIME);
            variable(builder, "temp", &[obs], &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], &[("coordinates", "time lat lon")]);
        });
        assert_eq!(
            blocks(&path, 3),
            vec![
                block(0..3, 0..3, ElementPass::First, &[(0, 0), (0, 1), (2, 2)]),
                block(2..3, 3..5, ElementPass::First, &[(2, 3), (2, 4)]),
            ]
        );
    }

    #[test]
    fn an_indexed_ragged_block_reads_its_indices_and_skips_masked_ones() {
        let dir = TempDir::new().unwrap();
        let path = written(&dir, 3, |builder, _station| {
            let obs = builder.add_dimension("obs", 5).unwrap();
            let index = builder.add_variable::<i32>("stationIndex", &[obs]).unwrap();
            annotate(builder, index, &[("instance_dimension", "station")]);
            builder.set_variable_fill_value(index, -1_i32).unwrap();
            builder.write_variable(index, &[2, -1, 0, 1, 1]).unwrap();
            variable(builder, "time", &[obs], &[0.0, 1.0, 2.0, 3.0, 4.0], TIME);
            variable(builder, "temp", &[obs], &[1.0, 2.0, 3.0, 4.0, 5.0], &[("coordinates", "time lat lon")]);
        });
        assert_eq!(
            blocks(&path, 2),
            vec![
                block(2..3, 0..2, ElementPass::First, &[(2, 0)]),
                block(0..2, 2..4, ElementPass::First, &[(0, 2), (1, 3)]),
                block(1..2, 4..5, ElementPass::First, &[(1, 4)]),
            ]
        );
    }

    #[test]
    fn an_index_naming_a_station_past_the_instance_dimension_is_an_invalid_ragged_array() {
        let dir = TempDir::new().unwrap();
        let path = written(&dir, 2, |builder, _station| {
            let obs = builder.add_dimension("obs", 2).unwrap();
            let index = builder.add_variable::<i32>("stationIndex", &[obs]).unwrap();
            annotate(builder, index, &[("instance_dimension", "station")]);
            builder.write_variable(index, &[0, 2]).unwrap();
            variable(builder, "time", &[obs], &[0.0, 1.0], TIME);
            variable(builder, "temp", &[obs], &[1.0, 2.0], &[("coordinates", "time lat lon")]);
        });
        let file = NcFile::open(&path).unwrap();
        let root = file.root_group().unwrap();
        let coordinates = TimeSeriesCoordinates::find(root, &mut SkippedVariableLog::default()).unwrap();
        let layout = ObservationLayout::detect(&file, root, &coordinates).unwrap();
        assert!(matches!(layout.arrangement(), Arrangement::Indexed { .. }));
        let error = layout.blocks(&file, NonZeroUsize::MIN).nth(1).unwrap().unwrap_err();
        assert_eq!(
            error.to_string(),
            "the NetCDF ragged array variable 'stationIndex' points outside its dimension"
        );
    }
}
