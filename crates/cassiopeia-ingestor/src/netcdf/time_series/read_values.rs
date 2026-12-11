use crate::netcdf::{
    coordinate_facets::{CoordinateFacets, CoordinateKey},
    decode::Decode,
    error::NetCdfIngestError,
    nonexistent_dates::{NonexistentDateLog, NonexistentDates},
    time_series::{
        blocks::Window,
        layout::{Arrangement, Extent, Observation, ObservationLayout},
    },
    value_kind::{ValueKind, value_dimensions},
};
use netcdf_reader::{NcFile, NcVariable};

/// How a variable of a time series is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Whole, once for the whole file: a variable that does not vary by observation, which holds at
    /// most one value per station; a text variable, which the reader reads only whole; and a numeric
    /// variable over the element dimension alone that several stations share, such as the `time(time)`
    /// of the orthogonal layout, which holds one value per element.
    Whole,
    /// Over the window of each block of observations: a numeric variable that varies by observation,
    /// each of whose values the blocks read once.
    ByBlock,
}

impl Reading {
    /// How `variable` of a time series of `layout` is read.
    ///
    /// The stations of a multidimensional layout share its elements, and its blocks cover one station,
    /// or one run of stations, after the other. Read block by block, a variable over the element
    /// dimension alone would be read and decoded again for every station, a time coordinate formatted
    /// into the same timestamps each time, so it is read whole instead.
    #[must_use]
    pub fn of(layout: &ObservationLayout<'_>, variable: &NcVariable) -> Reading {
        match (ValueKind::of(variable.dtype()), layout.extent(value_dimensions(variable))) {
            (ValueKind::Numeric, Extent::Observation) => Reading::ByBlock,
            (ValueKind::Numeric, Extent::Element) => match layout.arrangement() {
                Arrangement::Multidimensional if layout.stations() > 1 => Reading::Whole,
                Arrangement::Multidimensional | Arrangement::Contiguous { .. } | Arrangement::Indexed { .. } => Reading::ByBlock,
            },
            (ValueKind::Numeric, Extent::Constant | Extent::Station)
            | (ValueKind::Text | ValueKind::UserDefined, Extent::Constant | Extent::Station | Extent::Element | Extent::Observation) => Reading::Whole,
        }
    }
}

/// A numeric variable's values within a window, masked and unpacked, with masked values as `NaN`.
#[derive(Debug, Clone)]
pub struct ReadValues<'k> {
    /// The variable, whose dimensions locate each observation's value.
    variable: &'k NcVariable,
    /// The stations and elements the values cover.
    window: Window,
    /// The values, flattened in row-major order.
    values: Vec<f64>,
}

impl<'k> ReadValues<'k> {
    /// Reads the values of `variable` within `window`.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError`] when the variable cannot be read, or the layout does not place it.
    pub fn within(file: &NcFile, variable: &'k NcVariable, layout: &ObservationLayout<'_>, window: &Window) -> Result<ReadValues<'k>, NetCdfIngestError> {
        Ok(ReadValues {
            variable,
            window: *window,
            values: numbers_within(file, variable, layout, window)?,
        })
    }

    /// Reads every value of `variable`.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError::Read`] when the variable cannot be read.
    pub fn whole(file: &NcFile, variable: &'k NcVariable, layout: &ObservationLayout<'_>) -> Result<ReadValues<'k>, NetCdfIngestError> {
        Ok(ReadValues {
            variable,
            window: layout.whole(),
            values: Decode::MaskAndUnpack.read(file, variable)?,
        })
    }

    /// The same values, each passed through `convert`.
    #[must_use]
    pub fn map(self, convert: impl Fn(f64) -> f64) -> ReadValues<'k> {
        ReadValues {
            values: self.values.into_iter().map(convert).collect(),
            ..self
        }
    }

    /// The value for `observation`, or `None` when it is missing.
    #[must_use]
    pub fn at(&self, layout: &ObservationLayout<'_>, observation: Observation) -> Option<f64> {
        let index = layout.flat_index(self.variable.dimensions(), observation, &self.window)?;
        self.values.get(index).copied().filter(|value| !value.is_nan())
    }
}

/// A coordinate or text variable within a window, decoded into record facets.
#[derive(Debug, Clone)]
pub struct ReadFacet<'k> {
    /// The variable, whose value dimensions locate each observation's value.
    variable: &'k NcVariable,
    /// The stations and elements the facets cover.
    window: Window,
    /// The decoded values.
    facets: CoordinateFacets<'k>,
}

impl<'k> ReadFacet<'k> {
    /// Reads `variable` whole, masked and unpacked, to be emitted under `key`, recording in
    /// `nonexistent` the dates of a time variable the Gregorian calendar does not have.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError`] when the variable cannot be read or decoded.
    pub fn whole(
        file: &NcFile,
        variable: &'k NcVariable,
        key: &'k CoordinateKey,
        layout: &ObservationLayout<'_>,
        nonexistent: &mut NonexistentDateLog,
    ) -> Result<ReadFacet<'k>, NetCdfIngestError> {
        Ok(ReadFacet {
            variable,
            window: layout.whole(),
            facets: CoordinateFacets::read(file, variable, key, Decode::MaskAndUnpack, nonexistent)?,
        })
    }

    /// Reads the values of the numeric `variable` within `window`, masked and unpacked, to be emitted
    /// under `key`, with the dates among them that the Gregorian calendar does not have.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError`] when the variable cannot be read or decoded, or the layout does not
    /// place it.
    pub fn within(
        file: &NcFile,
        variable: &'k NcVariable,
        key: &'k CoordinateKey,
        layout: &ObservationLayout<'_>,
        window: &Window,
    ) -> Result<(ReadFacet<'k>, Option<NonexistentDates>), NetCdfIngestError> {
        let (facets, dates) = CoordinateFacets::from_numbers(variable, key, numbers_within(file, variable, layout, window)?)?;
        let read = ReadFacet {
            variable,
            window: *window,
            facets,
        };
        Ok((read, dates))
    }

    /// The variable the facets were read from.
    #[must_use]
    pub const fn variable(&self) -> &'k NcVariable {
        self.variable
    }

    /// The decoded values.
    #[must_use]
    pub const fn facets(&self) -> &CoordinateFacets<'k> {
        &self.facets
    }

    /// The position of `observation`'s value among the facets, or `None` when the layout does not place
    /// the variable.
    #[must_use]
    pub fn index(&self, layout: &ObservationLayout<'_>, observation: Observation) -> Option<usize> {
        layout.flat_index(value_dimensions(self.variable), observation, &self.window)
    }
}

/// The values of the numeric `variable` within `window`, masked and unpacked and flattened in row-major
/// order.
fn numbers_within(file: &NcFile, variable: &NcVariable, layout: &ObservationLayout<'_>, window: &Window) -> Result<Vec<f64>, NetCdfIngestError> {
    let selection = layout.selection(variable.dimensions(), window)?;
    Ok(Decode::MaskAndUnpack.read_slice(file, variable, &selection)?.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use crate::netcdf::{
        calendar::Calendar,
        fixture::{coordinate, variable},
        skipped_variables::SkippedVariableLog,
        time_series::{
            blocks::Window,
            fixture::{LATITUDE, LONGITUDE, Order, TIME, feature, opened, orthogonal, stations},
            layout::Observation,
            read_values::{ReadFacet, ReadValues, Reading},
            series::TimeSeries,
        },
    };
    use netcdf_writer::NcWriteFormat;
    use pretty_assertions::assert_eq;
    use std::num::NonZeroU64;

    #[test]
    fn station_variables_text_variables_and_a_time_the_stations_share_are_read_whole_and_the_observations_by_block() {
        let (_dir, file) = opened(&orthogonal(&Order::StationTime), NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let reading = |name: &str| Reading::of(&series.layout, file.variable(name).unwrap());

        assert_eq!(reading("lat"), Reading::Whole);
        assert_eq!(reading("station_name"), Reading::Whole);
        assert_eq!(reading("time"), Reading::Whole);
        assert_eq!(reading("temp"), Reading::ByBlock);
    }

    #[test]
    fn a_time_over_the_element_dimension_of_a_single_station_is_read_by_block() {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "time", &[0.0, 1.0, 2.0], TIME);
        variable(&mut builder, "lat", &[], &[46.0], LATITUDE);
        variable(&mut builder, "lon", &[], &[14.0], LONGITUDE);
        variable(&mut builder, "temp", &[time], &[10.0, 11.0, 12.0], &[("coordinates", "lat lon")]);
        let (_dir, file) = opened(&builder, NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();

        assert_eq!(Reading::of(&series.layout, series.time), Reading::ByBlock);
    }

    #[test]
    fn a_time_of_each_station_and_element_is_read_by_block() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let obs = builder.add_dimension("obs", 2).unwrap();
        variable(&mut builder, "time", &[station, obs], &[0.0, 1.0, 5.0, 6.0], TIME);
        variable(&mut builder, "temp", &[station, obs], &[1.0, 2.0, 3.0, 4.0], &[("coordinates", "time lat lon")]);
        let (_dir, file) = opened(&builder, NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();

        assert_eq!(Reading::of(&series.layout, series.time), Reading::ByBlock);
    }

    #[test]
    fn values_read_within_a_window_hold_the_observations_inside_it_only() {
        let (_dir, file) = opened(&orthogonal(&Order::TimeStation), NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let window = Window {
            stations: (1..2).into(),
            elements: (1..3).into(),
        };
        let temperatures = ReadValues::within(&file, file.variable("temp").unwrap(), &series.layout, &window).unwrap();

        let at = |station, element| temperatures.at(&series.layout, Observation { station, element });
        assert_eq!((at(1, 1), at(1, 2)), (Some(21.0), Some(22.0)));
        assert_eq!((at(0, 1), at(1, 0)), (None, None));
        let whole = ReadValues::whole(&file, file.variable("lat").unwrap(), &series.layout).unwrap();
        assert_eq!(whole.at(&series.layout, Observation { station: 1, element: 2 }), Some(47.0));
    }

    #[test]
    fn a_time_read_within_a_window_gives_the_dates_of_that_window_the_gregorian_calendar_lacks() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let time = coordinate(
            &mut builder,
            "time",
            &[57.0, 58.0, 59.0],
            &[("standard_name", "time"), ("units", "days since 2026-01-01"), ("calendar", "360_day")],
        );
        variable(&mut builder, "temp", &[station, time], &[1.0; 6], &[("coordinates", "lat lon")]);
        let (_dir, file) = opened(&builder, NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let window = Window {
            stations: (0..1).into(),
            elements: (2..3).into(),
        };

        let (read, dates) = ReadFacet::within(&file, series.time, &series.time_key, &series.layout, &window).unwrap();
        let dates = dates.unwrap();
        assert_eq!(
            (dates.calendar, dates.first.as_str(), dates.count),
            (Calendar::Day360, "2026-02-30T00:00:00+00:00", NonZeroU64::MIN)
        );
        assert_eq!(read.index(&series.layout, Observation { station: 0, element: 2 }), Some(0));
        assert!(read.facets().has_value(0));
    }
}
