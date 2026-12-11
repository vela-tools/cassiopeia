use crate::{
    location_record::{facets::LocationFacets, longitude::normalize_longitude, parameter_name::ParameterName, record::location_record},
    netcdf::{
        coordinate_facets::CoordinateKey,
        error::NetCdfIngestError,
        nonexistent_dates::NonexistentDateLog,
        time_series::{
            blocks::ObservationBlock,
            layout::{Observation, ObservationLayout},
            read_values::{ReadFacet, ReadValues, Reading},
            series::TimeSeries,
        },
    },
};
use cassiopeia_ir::record::Record;
use netcdf_reader::{NcFile, NcVariable};
use std::borrow::Cow;

/// The variables of a time series read whole, once for the whole file: those that do not vary by
/// observation, such as a station's position and name, the text variables, and those over the element
/// dimension alone that several stations share, such as the time of the orthogonal layout. Each is
/// `None` when it is read block by block instead.
#[derive(Debug)]
pub struct StationValues<'k> {
    latitude: Option<ReadValues<'k>>,
    longitude: Option<ReadValues<'k>>,
    time: Option<ReadFacet<'k>>,
    facets: Vec<Option<ReadFacet<'k>>>,
}

impl<'k> StationValues<'k> {
    /// Reads every variable of `series` that is read whole, recording in `nonexistent` the dates of its
    /// time variables the Gregorian calendar does not have.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError`] when a variable cannot be read or decoded.
    pub fn read(file: &NcFile, series: &'k TimeSeries<'_>, nonexistent: &mut NonexistentDateLog) -> Result<StationValues<'k>, NetCdfIngestError> {
        let layout = &series.layout;
        let location = |variable: &'k NcVariable| if_whole(layout, variable, || ReadValues::whole(file, variable, layout));
        let facets = series
            .facets
            .iter()
            .map(|(variable, key)| if_whole(layout, variable, || ReadFacet::whole(file, variable, key, layout, nonexistent)))
            .collect::<Result<_, _>>()?;
        Ok(StationValues {
            latitude: location(series.latitude)?,
            longitude: location(series.longitude)?.map(|longitudes| longitudes.map(normalize_longitude)),
            time: if_whole(layout, series.time, || {
                ReadFacet::whole(file, series.time, &series.time_key, layout, nonexistent)
            })?,
            facets,
        })
    }
}

/// The values one block of observations is built from: those read whole, borrowed, and those read for
/// the block.
#[derive(Debug)]
pub struct BlockValues<'s, 'k> {
    /// The station latitudes.
    latitude: Cow<'s, ReadValues<'k>>,
    /// The station longitudes, folded into `[-180, 180)`.
    longitude: Cow<'s, ReadValues<'k>>,
    /// The observation times.
    time: Cow<'s, ReadFacet<'k>>,
    /// The other coordinates and the text observation variables.
    facets: Vec<Cow<'s, ReadFacet<'k>>>,
    /// The numeric data variables, with the names their columns carry.
    columns: Vec<(&'k ParameterName, ReadValues<'k>)>,
}

impl<'s, 'k> BlockValues<'s, 'k> {
    /// Reads the variables of `series` that are read block by block within `block`'s window, and borrows
    /// the rest from `station`. The dates the Gregorian calendar does not have among the values read are
    /// recorded in `nonexistent`: the blocks read each such value once.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError`] when a variable cannot be read or decoded.
    pub fn read(
        file: &NcFile,
        series: &'k TimeSeries<'_>,
        station: &'s StationValues<'k>,
        block: &ObservationBlock,
        nonexistent: &mut NonexistentDateLog,
    ) -> Result<BlockValues<'s, 'k>, NetCdfIngestError> {
        let layout = &series.layout;
        let window = block.window();
        let mut facet =
            |whole: Option<&'s ReadFacet<'k>>, variable: &'k NcVariable, key: &'k CoordinateKey| -> Result<Cow<'s, ReadFacet<'k>>, NetCdfIngestError> {
                if let Some(read) = whole {
                    return Ok(Cow::Borrowed(read));
                }
                let (read, dates) = ReadFacet::within(file, variable, key, layout, window)?;
                if let Some(dates) = dates {
                    nonexistent.record_part(dates);
                }
                Ok(Cow::Owned(read))
            };
        let time = facet(station.time.as_ref(), series.time, &series.time_key)?;
        let facets = station
            .facets
            .iter()
            .zip(&series.facets)
            .map(|(whole, (variable, key))| facet(whole.as_ref(), variable, key))
            .collect::<Result<_, _>>()?;
        let location = |whole: Option<&'s ReadValues<'k>>, variable: &'k NcVariable| match whole {
            Some(read) => Ok(Cow::Borrowed(read)),
            None => ReadValues::within(file, variable, layout, window).map(Cow::Owned),
        };
        let longitude = match location(station.longitude.as_ref(), series.longitude)? {
            Cow::Borrowed(longitudes) => Cow::Borrowed(longitudes),
            Cow::Owned(longitudes) => Cow::Owned(longitudes.map(normalize_longitude)),
        };
        let columns = series
            .columns
            .iter()
            .map(|(variable, name)| Ok((name, ReadValues::within(file, variable, layout, window)?)))
            .collect::<Result<_, NetCdfIngestError>>()?;
        Ok(BlockValues {
            latitude: location(station.latitude.as_ref(), series.latitude)?,
            longitude,
            time,
            facets,
            columns,
        })
    }

    /// The record of one observation, or `None` when its time or position is missing or every value is.
    #[must_use]
    pub fn record(&self, layout: &ObservationLayout<'_>, observation: Observation) -> Option<Record> {
        let time_index = self.time.index(layout, observation).filter(|index| self.time.facets().has_value(*index))?;
        let latitude = self.latitude.at(layout, observation)?;
        let longitude = self.longitude.at(layout, observation)?;
        let facets = self
            .facets
            .iter()
            .fold(self.time.facets().stamp(time_index, LocationFacets::default()), |facets, facet| {
                match facet.index(layout, observation) {
                    Some(index) => facet.facets().stamp(index, facets),
                    None => facets,
                }
            });
        let values = self
            .columns
            .iter()
            .filter_map(|(name, column)| column.at(layout, observation).map(|value| (*name, value)));
        location_record(latitude, longitude, &facets, values)
    }
}

/// Reads `variable` with `read` when it is read whole, and leaves it to the blocks otherwise.
fn if_whole<T>(
    layout: &ObservationLayout<'_>,
    variable: &NcVariable,
    read: impl FnOnce() -> Result<T, NetCdfIngestError>,
) -> Result<Option<T>, NetCdfIngestError> {
    match Reading::of(layout, variable) {
        Reading::Whole => read().map(Some),
        Reading::ByBlock => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use crate::netcdf::{
        nonexistent_dates::NonexistentDateLog,
        skipped_variables::SkippedVariableLog,
        time_series::{
            block_values::{BlockValues, StationValues},
            fixture::{Order, opened, orthogonal},
            layout::Observation,
            series::TimeSeries,
        },
    };
    use netcdf_writer::NcWriteFormat;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{borrow::Cow, num::NonZeroUsize};

    #[test]
    fn a_block_borrows_the_values_read_whole_and_reads_its_own_observations() {
        let (_dir, file) = opened(&orthogonal(&Order::StationTime), NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();
        let mut nonexistent = NonexistentDateLog::default();
        let station = StationValues::read(&file, &series, &mut nonexistent).unwrap();
        assert!(station.latitude.is_some() && station.time.is_some());

        let block = series.layout.blocks(&file, NonZeroUsize::new(2).unwrap()).nth(2).unwrap().unwrap();
        let values = BlockValues::read(&file, &series, &station, &block, &mut nonexistent).unwrap();
        assert!(matches!(values.latitude, Cow::Borrowed(_)) && matches!(values.time, Cow::Borrowed(_)));
        assert_eq!(values.columns.len(), 1);

        let record = values.record(&series.layout, Observation { station: 1, element: 1 }).unwrap();
        assert_eq!(
            Value::Object(record.into_data()),
            json!({"latitude": 47.0, "longitude": 15.0, "time": "2026-01-01T01:00:00+00:00", "station_name": "MBX", "temp": 21.0})
        );
        assert!(values.record(&series.layout, Observation { station: 0, element: 1 }).is_none());
    }
}
