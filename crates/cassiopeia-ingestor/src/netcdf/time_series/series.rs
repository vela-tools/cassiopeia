use crate::{
    location_record::{
        parameter_name::ParameterName,
        record::{LATITUDE, LONGITUDE},
    },
    netcdf::{
        cf_attribute::CfAttribute,
        coordinate_facets::CoordinateKey,
        coordinate_role::CoordinateRole,
        error::NetCdfIngestError,
        record_keys::{RecordKey, ensure_distinct},
        referenced_variables::referenced_variables,
        skipped_variables::{SkipReason, SkippedVariable, SkippedVariableLog},
        time_series::{
            layout::{Extent, ObservationLayout, Placement},
            stations::TimeSeriesCoordinates,
        },
        value_kind::{ValueKind, value_dimensions},
        variable_name::VariableName,
    },
};
use netcdf_reader::{NcFile, NcGroup, NcVariable};

/// A `timeSeries` file resolved from its metadata: where its stations and observations are, and which
/// variables its records carry under which keys.
#[derive(Debug)]
pub struct TimeSeries<'f> {
    /// Where each observation is along the instance and element dimensions.
    pub layout: ObservationLayout<'f>,
    /// The station latitude.
    pub latitude: &'f NcVariable,
    /// The station longitude.
    pub longitude: &'f NcVariable,
    /// The observation time.
    pub time: &'f NcVariable,
    /// The key the observation time is emitted under.
    pub time_key: CoordinateKey,
    /// The other coordinates and the text observation variables the layout places, with their keys.
    pub facets: Vec<(&'f NcVariable, CoordinateKey)>,
    /// The numeric data variables, with the names their columns carry.
    pub columns: Vec<(&'f NcVariable, ParameterName)>,
}

impl<'f> TimeSeries<'f> {
    /// Finds the coordinates, the layout and the data variables of the root group's time series,
    /// recording in `skipped` the coordinates and data variables its records cannot carry.
    ///
    /// # Errors
    ///
    /// Returns [`NetCdfIngestError`] when a coordinate is missing, the coordinates fit no layout or the
    /// layout cannot place the station position or the time, no data variable is found, two of the
    /// records' keys coincide, or a ragged array's counts cannot be read or point outside their
    /// dimension.
    pub fn resolve(file: &NcFile, root: &'f NcGroup, skipped: &mut SkippedVariableLog) -> Result<TimeSeries<'f>, NetCdfIngestError> {
        let coordinates = TimeSeriesCoordinates::find(root, skipped)?;
        let layout = ObservationLayout::detect(file, root, &coordinates)?;
        let DataVariables { columns, texts } = DataVariables::select(root, &coordinates, &layout, skipped);
        if columns.is_empty() {
            return Err(NetCdfIngestError::NoRecordVariables);
        }

        let TimeSeriesCoordinates {
            latitude,
            longitude,
            time,
            facets,
        } = coordinates;
        let texts = texts
            .into_iter()
            .map(|variable| (variable, CoordinateKey::Named(ParameterName::from(variable.name()))));
        let facets = facets
            .into_iter()
            .filter_map(|(variable, key)| match layout.placement(value_dimensions(variable)) {
                Placement::Placed => Some((variable, key)),
                Placement::Outside => {
                    skip(skipped, variable, SkipReason::OutsideStations);
                    None
                }
            })
            .chain(texts)
            .collect();
        let columns = columns.into_iter().map(|variable| (variable, ParameterName::from(variable.name()))).collect();
        let series = TimeSeries {
            layout,
            latitude,
            longitude,
            time,
            time_key: CoordinateKey::of(root, time, CoordinateRole::Time),
            facets,
            columns,
        };
        series.ensure_distinct_keys()?;
        if [series.latitude, series.longitude, series.time]
            .iter()
            .any(|variable| series.layout.placement(value_dimensions(variable)) == Placement::Outside)
        {
            return Err(NetCdfIngestError::UnrecognizedTimeSeriesLayout);
        }
        Ok(series)
    }

    /// Fails when two of the records' keys coincide.
    fn ensure_distinct_keys(&self) -> Result<(), NetCdfIngestError> {
        let position = [RecordKey::new(LATITUDE, self.latitude.name()), RecordKey::new(LONGITUDE, self.longitude.name())];
        let facets = self.facets.iter().flat_map(|(variable, key)| key.record_keys(variable));
        let columns = self.columns.iter().map(|(column, name)| RecordKey::new(name.as_str(), column.name()));
        ensure_distinct(position.into_iter().chain(self.time_key.record_keys(self.time)).chain(facets).chain(columns))
    }
}

/// The variables a time series' records carry besides its coordinates.
struct DataVariables<'f> {
    /// The numeric data variables, each a column of the records.
    columns: Vec<&'f NcVariable>,
    /// The text variables of the observations, each emitted under its own name.
    texts: Vec<&'f NcVariable>,
}

impl<'f> DataVariables<'f> {
    /// The variables that are not coordinates or auxiliary variables and vary along the element
    /// dimension. One the layout cannot place, or holding a user-defined type, is skipped and recorded
    /// in `skipped`.
    fn select(
        root: &'f NcGroup,
        coordinates: &TimeSeriesCoordinates<'f>,
        layout: &ObservationLayout<'f>,
        skipped: &mut SkippedVariableLog,
    ) -> DataVariables<'f> {
        let referenced = referenced_variables(root);
        let candidates = root.variables.iter().filter(|variable| {
            !variable.is_coordinate_variable()
                && !coordinates.contains(variable)
                && !referenced.contains(variable.name())
                && CfAttribute::SampleDimension.text(variable.attributes()).is_none()
                && CfAttribute::InstanceDimension.text(variable.attributes()).is_none()
                && matches!(layout.extent(value_dimensions(variable)), Extent::Element | Extent::Observation)
        });
        let mut selected = DataVariables {
            columns: Vec::new(),
            texts: Vec::new(),
        };
        for variable in candidates {
            match (layout.placement(value_dimensions(variable)), ValueKind::of(variable.dtype())) {
                (Placement::Outside, ValueKind::Numeric | ValueKind::Text | ValueKind::UserDefined) => skip(skipped, variable, SkipReason::OutsideStations),
                (Placement::Placed, ValueKind::Numeric) => selected.columns.push(variable),
                (Placement::Placed, ValueKind::Text) => selected.texts.push(variable),
                (Placement::Placed, ValueKind::UserDefined) => skip(skipped, variable, SkipReason::UserDefined),
            }
        }
        selected
    }
}

/// Records in `skipped` that the records do not carry `variable`, and why.
fn skip(skipped: &mut SkippedVariableLog, variable: &NcVariable, reason: SkipReason) {
    skipped.record(SkippedVariable {
        variable: VariableName::from(variable.name()),
        reason,
    });
}

#[cfg(test)]
mod tests {
    use crate::netcdf::{
        error::NetCdfIngestError,
        fixture::{coordinate, variable},
        skipped_variables::SkippedVariableLog,
        time_series::{
            fixture::{LATITUDE, LONGITUDE, Order, TIME, feature, opened, orthogonal},
            series::TimeSeries,
        },
    };
    use netcdf_writer::NcWriteFormat;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_time_series_names_its_coordinates_facets_and_columns() {
        let (_dir, file) = opened(&orthogonal(&Order::StationTime), NcWriteFormat::Classic);
        let series = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap();

        assert_eq!((series.latitude.name(), series.longitude.name(), series.time.name()), ("lat", "lon", "time"));
        let facets: Vec<&str> = series.facets.iter().map(|(variable, _)| variable.name()).collect();
        assert_eq!(facets, ["station_name"]);
        let columns: Vec<&str> = series.columns.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(columns, ["temp"]);
    }

    #[test]
    fn a_station_position_over_a_dimension_the_layout_cannot_place_is_an_unrecognized_layout() {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "time", &[0.0, 1.0], TIME);
        let band = builder.add_dimension("band", 2).unwrap();
        variable(&mut builder, "lat", &[], &[46.0], LATITUDE);
        variable(&mut builder, "lon", &[band], &[14.0, 15.0], LONGITUDE);
        variable(&mut builder, "temp", &[time], &[1.0, 2.0], &[("coordinates", "lat lon")]);
        let (_dir, file) = opened(&builder, NcWriteFormat::Classic);

        let error = TimeSeries::resolve(&file, file.root_group().unwrap(), &mut SkippedVariableLog::default()).unwrap_err();
        assert!(matches!(error, NetCdfIngestError::UnrecognizedTimeSeriesLayout), "{error:?}");
    }
}
