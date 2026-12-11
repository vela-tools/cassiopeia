use crate::netcdf::{
    cf_attribute::CfAttribute,
    decode::Decode,
    dimension_length::{dimension_length, too_long},
    error::NetCdfIngestError,
    ingest_losses::UnassignedElements,
    time_series::{
        blocks::{ObservationBlocks, Window},
        stations::TimeSeriesCoordinates,
    },
    value_kind::value_dimensions,
    variable_name::VariableName,
};
use netcdf_reader::{NcDimension, NcFile, NcGroup, NcSliceInfo, NcSliceInfoElem, NcVariable};
use num_traits::ToPrimitive;
use std::{
    num::{NonZeroU64, NonZeroUsize},
    ops::Range,
    range,
};

/// One observation of a time series: the station it belongs to and its place along the element
/// dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observation {
    /// The station's index along the instance dimension; 0 in the single layout, which has none.
    pub station: usize,
    /// The observation's index along the element dimension.
    pub element: usize,
}

/// What a dimension of a time series variable indexes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservationAxis {
    /// The instance dimension: one index per station.
    Instance,
    /// The element dimension: one index per element.
    Element,
    /// A further dimension of length one, indexed at zero for every observation.
    Single,
}

/// Which observations a variable has a value of its own for, told by whether it ranges over the
/// instance dimension, the element dimension, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// Neither: one value every observation shares, such as the scalar position of the single layout.
    Constant,
    /// The instance dimension alone: one value per station.
    Station,
    /// The element dimension alone: one value per element, which in a multidimensional layout every
    /// station shares, such as the `time(time)` of the orthogonal layout.
    Element,
    /// Both: one value per observation.
    Observation,
}

/// Whether a layout places a variable, so every observation has one value in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Each of the variable's dimensions is the instance dimension, the element dimension, or of
    /// length one.
    Placed,
    /// The variable ranges over a further dimension with more than one index, so an observation has
    /// several values in it.
    Outside,
}

/// How a layout assigns its elements to stations.
#[derive(Debug, Clone)]
pub enum Arrangement<'f> {
    /// The single, orthogonal and incomplete multidimensional layouts: every station has an
    /// observation at every element, padding included.
    Multidimensional,
    /// The contiguous ragged layout: each station's observations are one run of elements, and the runs
    /// follow one another from the first element.
    Contiguous {
        /// Each station's run of elements, in station order.
        runs: Vec<Range<usize>>,
        /// The variable holding each station's count of elements.
        counts: &'f NcVariable,
    },
    /// The indexed ragged layout: each element names its station in the index variable, and an element
    /// whose index is masked belongs to no station.
    Indexed {
        /// The variable holding each element's station.
        index: &'f NcVariable,
    },
}

/// The dimensions a `timeSeries` file's observations range over, and how its elements are assigned to
/// stations, resolved from whichever of the five CF 1.11 Appendix H.2 layouts the file uses.
///
/// Every variable of the file is indexed through these two dimensions alone: a station variable
/// along the instance dimension, an observation variable along the element dimension, the station
/// dimension, or both. So once the layout is known, one observation's values are found the same way
/// in all five layouts. A further dimension of length one, such as the single `HEIGHT`, `LATITUDE` or
/// `LONGITUDE` an `OceanSITES` station file declares, holds one value for every observation, so it is
/// indexed at zero rather than refused.
///
/// The observations themselves are never listed whole: [`ObservationLayout::blocks`] produces them a
/// block at a time.
#[derive(Debug, Clone)]
pub struct ObservationLayout<'f> {
    instance: Option<&'f NcDimension>,
    element: &'f NcDimension,
    /// The number of stations: the length of the instance dimension, or one in the single layout.
    stations: usize,
    /// The length of the element dimension.
    elements: usize,
    arrangement: Arrangement<'f>,
}

impl<'f> ObservationLayout<'f> {
    /// Detects the layout of the root group's time series (CF 1.11 §9.3):
    ///
    /// - contiguous ragged: a count variable carries `sample_dimension`, and each station's
    ///   observations are the next `count` elements;
    /// - indexed ragged: an index variable carries `instance_dimension`, and each element names its
    ///   station;
    /// - single: the latitude is a scalar, and the time runs along the element dimension;
    /// - orthogonal multidimensional: the latitude runs along the station dimension, and the time
    ///   along a dimension of its own shared by every station;
    /// - incomplete multidimensional: the time runs along the station dimension and the element
    ///   dimension, padded with fill values where a station has fewer observations.
    ///
    /// The counts of a contiguous ragged array, one per station, are read and checked here. The indices
    /// of an indexed ragged array, one per element, are read and checked a block at a time.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError::InvalidRaggedArray`] when a count points outside its dimension,
    /// [`NetCdfIngestError::UnrecognizedTimeSeriesLayout`] when the coordinates fit no layout, and
    /// [`NetCdfIngestError::Read`] when a count variable cannot be read.
    pub fn detect(file: &NcFile, root: &'f NcGroup, coordinates: &TimeSeriesCoordinates<'f>) -> Result<ObservationLayout<'f>, NetCdfIngestError> {
        let carrying = |attribute: CfAttribute| {
            root.variables
                .iter()
                .find_map(|variable| attribute.text(variable.attributes()).map(|dimension| (variable, dimension)))
        };
        if let Some((counts, sample_dimension)) = carrying(CfAttribute::SampleDimension) {
            return contiguous(file, root, counts, sample_dimension);
        }
        if let Some((index, instance_dimension)) = carrying(CfAttribute::InstanceDimension) {
            return indexed(root, index, instance_dimension);
        }
        multidimensional(root, coordinates)
    }

    /// The number of stations: the length of the instance dimension, or one in the single layout.
    #[must_use]
    pub const fn stations(&self) -> usize {
        self.stations
    }

    /// The length of the element dimension.
    #[must_use]
    pub const fn elements(&self) -> usize {
        self.elements
    }

    /// How the layout assigns its elements to stations.
    #[must_use]
    pub const fn arrangement(&self) -> &Arrangement<'f> {
        &self.arrangement
    }

    /// The elements of a contiguous ragged array past the last station's run, which belong to no
    /// station, or `None` when every element belongs to one.
    ///
    /// Only the contiguous layout can leave elements over: the multidimensional layouts give every
    /// station every element, and the indexed layout names each element's station, a masked index
    /// marking an element that is padding rather than an observation.
    #[must_use]
    pub fn unassigned_elements(&self) -> Option<UnassignedElements> {
        let Arrangement::Contiguous { runs, counts } = &self.arrangement else {
            return None;
        };
        let assigned = runs.last().map_or(0, |run| run.end);
        let count = u64::try_from(self.elements.saturating_sub(assigned)).ok().and_then(NonZeroU64::new)?;
        Some(UnassignedElements {
            counts: VariableName::from(counts.name()),
            count,
        })
    }

    /// The file's observations, in file order, a block of at most `length` at a time.
    #[must_use]
    pub fn blocks<'b>(&'b self, file: &'b NcFile, length: NonZeroUsize) -> ObservationBlocks<'b, 'f> {
        ObservationBlocks::new(file, self, length)
    }

    /// The window of a variable read whole: every station and every element.
    #[must_use]
    pub const fn whole(&self) -> Window {
        Window {
            stations: range::Range { start: 0, end: self.stations },
            elements: range::Range { start: 0, end: self.elements },
        }
    }

    /// Whether the layout places a variable over `dimensions`.
    #[must_use]
    pub fn placement(&self, dimensions: &[NcDimension]) -> Placement {
        if dimensions.iter().all(|dimension| self.axis(dimension).is_some()) {
            Placement::Placed
        } else {
            Placement::Outside
        }
    }

    /// Which observations a variable over `dimensions` has a value of its own for.
    #[must_use]
    pub fn extent(&self, dimensions: &[NcDimension]) -> Extent {
        let over = |axis: ObservationAxis| dimensions.iter().any(|dimension| self.axis(dimension) == Some(axis));
        match (over(ObservationAxis::Instance), over(ObservationAxis::Element)) {
            (false, false) => Extent::Constant,
            (true, false) => Extent::Station,
            (false, true) => Extent::Element,
            (true, true) => Extent::Observation,
        }
    }

    /// What `dimension` indexes, or `None` for a dimension the layout cannot place: one that is neither
    /// the instance nor the element dimension and has more than one index.
    #[must_use]
    pub fn axis(&self, dimension: &NcDimension) -> Option<ObservationAxis> {
        if self.instance.is_some_and(|instance| instance.name == dimension.name) {
            Some(ObservationAxis::Instance)
        } else if self.element.name == dimension.name {
            Some(ObservationAxis::Element)
        } else if dimension.size == 1 {
            Some(ObservationAxis::Single)
        } else {
            None
        }
    }

    /// The row-major position of `observation`'s value among the values a variable over `dimensions`
    /// holds within `window`, or `None` when the layout does not place the variable or the window does
    /// not hold the observation.
    #[must_use]
    pub fn flat_index(&self, dimensions: &[NcDimension], observation: Observation, window: &Window) -> Option<usize> {
        dimensions.iter().try_fold(0_usize, |flat, dimension| {
            let (index, length) = match self.axis(dimension)? {
                ObservationAxis::Instance => (observation.station.checked_sub(window.stations.start)?, window.stations.iter().len()),
                ObservationAxis::Element => (observation.element.checked_sub(window.elements.start)?, window.elements.iter().len()),
                ObservationAxis::Single => (0, 1),
            };
            if index >= length {
                return None;
            }
            flat.checked_mul(length)?.checked_add(index)
        })
    }

    /// The hyperslab of a variable over `dimensions` that `window` covers: its stations along the
    /// instance dimension, its elements along the element dimension, and the one index of a dimension of
    /// length one.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError::UnrecognizedTimeSeriesLayout`] when the layout does not place the
    /// variable, and [`NetCdfIngestError::DimensionTooLong`] when an index does not fit the reader's.
    pub fn selection(&self, dimensions: &[NcDimension], window: &Window) -> Result<NcSliceInfo, NetCdfIngestError> {
        let selections = dimensions
            .iter()
            .map(|dimension| {
                let range = match self.axis(dimension) {
                    Some(ObservationAxis::Instance) => window.stations,
                    Some(ObservationAxis::Element) => window.elements,
                    Some(ObservationAxis::Single) => range::Range { start: 0, end: 1 },
                    None => return Err(NetCdfIngestError::UnrecognizedTimeSeriesLayout),
                };
                let bound = |index: usize| u64::try_from(index).map_err(|_| too_long(dimension));
                Ok(NcSliceInfoElem::Slice {
                    start: bound(range.start)?,
                    end: bound(range.end)?,
                    step: 1,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(NcSliceInfo { selections })
    }
}

/// The contiguous ragged layout (CF 1.11 §9.3.3): station `i`'s observations are the `counts[i]`
/// elements following those of the stations before it. Elements past the last station's run belong to
/// no station, so they are skipped, and [`ObservationLayout::unassigned_elements`] counts them.
fn contiguous<'f>(file: &NcFile, root: &'f NcGroup, counts: &'f NcVariable, sample_dimension: &str) -> Result<ObservationLayout<'f>, NetCdfIngestError> {
    let invalid = || NetCdfIngestError::InvalidRaggedArray {
        variable: counts.name().to_owned(),
    };
    let [instance] = counts.dimensions() else {
        return Err(invalid());
    };
    let element = root
        .dimensions
        .iter()
        .find(|dimension| dimension.name == sample_dimension)
        .ok_or_else(invalid)?;
    let elements = dimension_length(element)?;

    let mut runs = Vec::new();
    let mut start = 0_usize;
    for count in Decode::Unpack.read(file, counts)? {
        let end = whole(count)
            .and_then(|count| start.checked_add(count))
            .filter(|end| *end <= elements)
            .ok_or_else(invalid)?;
        runs.push(start..end);
        start = end;
    }
    Ok(ObservationLayout {
        instance: Some(instance),
        element,
        stations: dimension_length(instance)?,
        elements,
        arrangement: Arrangement::Contiguous { runs, counts },
    })
}

/// The indexed ragged layout (CF 1.11 §9.3.4): element `j` belongs to station `index[j]`.
fn indexed<'f>(root: &'f NcGroup, index: &'f NcVariable, instance_dimension: &str) -> Result<ObservationLayout<'f>, NetCdfIngestError> {
    let invalid = || NetCdfIngestError::InvalidRaggedArray {
        variable: index.name().to_owned(),
    };
    let [element] = index.dimensions() else {
        return Err(invalid());
    };
    let instance = root
        .dimensions
        .iter()
        .find(|dimension| dimension.name == instance_dimension)
        .ok_or_else(invalid)?;
    Ok(ObservationLayout {
        instance: Some(instance),
        element,
        stations: dimension_length(instance)?,
        elements: dimension_length(element)?,
        arrangement: Arrangement::Indexed { index },
    })
}

/// The single, orthogonal and incomplete multidimensional layouts (CF 1.11 §9.3.1, §9.3.2), told
/// apart by the shapes of the latitude and time coordinates.
///
/// A station latitude and a time over a dimension of its own look the same in the orthogonal layout
/// and in a ragged one whose count or index variable lacks its `sample_dimension` or
/// `instance_dimension` attribute. Read as orthogonal, the ragged file would repeat every observation
/// at every station, so the orthogonal layout of more than one station is accepted only when some
/// variable of `root` ranges over both the station and the time dimension, as its data variables do.
fn multidimensional<'f>(root: &'f NcGroup, coordinates: &TimeSeriesCoordinates<'f>) -> Result<ObservationLayout<'f>, NetCdfIngestError> {
    let time = value_dimensions(coordinates.time);
    let (instance, element) = match (value_dimensions(coordinates.latitude), time) {
        ([], [element]) => (None, element),
        ([instance], [element]) if instance.name != element.name => {
            let over = |dimensions: &[NcDimension], wanted: &NcDimension| dimensions.iter().any(|dimension| dimension.name == wanted.name);
            let spans_both = root.variables.iter().any(|variable| {
                let dimensions = value_dimensions(variable);
                over(dimensions, instance) && over(dimensions, element)
            });
            if instance.size > 1 && !spans_both {
                return Err(NetCdfIngestError::UnrecognizedTimeSeriesLayout);
            }
            (Some(instance), element)
        }
        ([instance], [first, second]) if first.name == instance.name => (Some(instance), second),
        ([instance], [first, second]) if second.name == instance.name => (Some(instance), first),
        (_, _) => return Err(NetCdfIngestError::UnrecognizedTimeSeriesLayout),
    };
    Ok(ObservationLayout {
        instance,
        element,
        stations: instance.map_or(Ok(1), dimension_length)?,
        elements: dimension_length(element)?,
        arrangement: Arrangement::Multidimensional,
    })
}

/// A count or index read as a float, when it is a non-negative whole number.
#[must_use]
pub fn whole(value: f64) -> Option<usize> {
    (value.fract() == 0.0).then(|| value.to_usize()).flatten()
}

#[cfg(test)]
mod tests {
    use crate::netcdf::time_series::{
        blocks::Window,
        layout::{Arrangement, Extent, Observation, ObservationLayout, Placement, whole},
    };
    use netcdf_reader::{NcDimension, NcSliceInfoElem};
    use pretty_assertions::assert_eq;

    fn dimension(name: &str, size: u64) -> NcDimension {
        NcDimension {
            name: name.to_string(),
            size,
            is_unlimited: false,
        }
    }

    /// An orthogonal layout of `stations` stations observed at `times` times.
    fn orthogonal<'f>(station: &'f NcDimension, time: &'f NcDimension) -> ObservationLayout<'f> {
        ObservationLayout {
            instance: Some(station),
            element: time,
            stations: usize::try_from(station.size).unwrap(),
            elements: usize::try_from(time.size).unwrap(),
            arrangement: Arrangement::Multidimensional,
        }
    }

    #[test]
    fn a_whole_non_negative_float_is_a_count() {
        assert_eq!(whole(3.0), Some(3));
        assert_eq!(whole(0.0), Some(0));
    }

    #[test]
    fn a_fractional_negative_or_missing_float_is_no_count() {
        assert_eq!(whole(2.5), None);
        assert_eq!(whole(-1.0), None);
        assert_eq!(whole(f64::NAN), None);
        assert_eq!(whole(f64::INFINITY), None);
    }

    #[test]
    fn a_value_is_found_within_the_window_it_was_read_over_in_either_dimension_order() {
        let (station, time) = (dimension("station", 4), dimension("time", 10));
        let layout = orthogonal(&station, &time);
        let window = Window {
            stations: (1..3).into(),
            elements: (4..7).into(),
        };
        let observation = Observation { station: 2, element: 5 };

        let station_major = [dimension("station", 4), dimension("time", 10), dimension("height", 1)];
        assert_eq!(layout.flat_index(&station_major, observation, &window), Some(3 + 1));
        let time_major = [dimension("time", 10), dimension("station", 4)];
        assert_eq!(layout.flat_index(&time_major, observation, &window), Some(2 + 1));
        assert_eq!(layout.flat_index(&station_major, observation, &layout.whole()), Some(2 * 10 + 5));
    }

    #[test]
    fn an_observation_outside_the_window_has_no_value_in_it() {
        let (station, time) = (dimension("station", 4), dimension("time", 10));
        let layout = orthogonal(&station, &time);
        let window = Window {
            stations: (1..3).into(),
            elements: (4..7).into(),
        };
        let dimensions = [dimension("station", 4), dimension("time", 10)];
        assert_eq!(layout.flat_index(&dimensions, Observation { station: 0, element: 5 }, &window), None);
        assert_eq!(layout.flat_index(&dimensions, Observation { station: 1, element: 7 }, &window), None);
    }

    #[test]
    fn a_window_selects_its_stations_and_elements_and_the_one_index_of_a_dimension_of_length_one() {
        let (station, time) = (dimension("station", 4), dimension("time", 10));
        let layout = orthogonal(&station, &time);
        let window = Window {
            stations: (1..3).into(),
            elements: (4..7).into(),
        };
        let dimensions = [dimension("time", 10), dimension("height", 1), dimension("station", 4)];
        let selection = layout.selection(&dimensions, &window).unwrap();
        let slice = |start, end| NcSliceInfoElem::Slice { start, end, step: 1 };
        assert_eq!(selection.selections, vec![slice(4, 7), slice(0, 1), slice(1, 3)]);
        assert!(layout.selection(&[dimension("band", 2)], &window).is_err());
    }

    #[test]
    fn a_variable_is_placed_when_each_dimension_is_the_station_the_element_or_of_length_one() {
        let (station, time) = (dimension("station", 4), dimension("time", 10));
        let layout = orthogonal(&station, &time);
        let placement = |dimensions: &[NcDimension]| layout.placement(dimensions);
        assert_eq!(placement(&[dimension("time", 10), dimension("height", 1)]), Placement::Placed);
        assert_eq!(placement(&[]), Placement::Placed);
        assert_eq!(placement(&[dimension("station", 4), dimension("band", 2)]), Placement::Outside);
    }

    #[test]
    fn a_variable_has_a_value_per_station_per_element_or_per_observation_as_its_dimensions_say() {
        let (station, time) = (dimension("station", 4), dimension("time", 10));
        let layout = orthogonal(&station, &time);
        let extent = |dimensions: &[NcDimension]| layout.extent(dimensions);
        assert_eq!(extent(&[dimension("height", 1)]), Extent::Constant);
        assert_eq!(extent(&[dimension("station", 4)]), Extent::Station);
        assert_eq!(extent(&[dimension("time", 10)]), Extent::Element);
        assert_eq!(extent(&[dimension("time", 10), dimension("station", 4)]), Extent::Observation);
    }
}
