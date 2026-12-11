use crate::{
    error::IngestorError,
    netcdf::{
        error::NetCdfIngestError,
        ingest_losses::NetCdfLosses,
        nonexistent_dates::NonexistentDateLog,
        time_series::{
            block_values::{BlockValues, StationValues},
            series::TimeSeries,
        },
    },
    record_batches::RecordBatches,
};
use netcdf_reader::NcFile;
use std::num::NonZeroUsize;

/// Emits one location record per observation of a CF `timeSeries` file (CF 1.11 §9, Appendix H.2).
///
/// Each record carries its station's latitude and longitude, the observation's `time`, the station's
/// other coordinates (its level, identifier and name), the text variables of the observation, such as
/// the per-observation station name ERDDAP writes or the data mode flags of `OceanSITES`, and one column
/// per numeric data variable. A data variable is a variable that is not a coordinate, a ragged
/// array's count or index, or a bounds or grid mapping variable, and that varies along the element
/// dimension. An observation whose time is masked is padding (the incomplete layout fills unused
/// slots) and is skipped, as is one where every numeric value is masked. The dates of its time
/// coordinates that the Gregorian calendar does not have are recorded in `nonexistent`, and the
/// variables the records cannot carry and the elements of a contiguous ragged array that belong to no
/// station in `losses`.
///
/// The observations are read in blocks of at most `block_length`: the numeric variables that vary by
/// observation are read for one block at a time, so memory holds a block of their values whatever the
/// length of the file. The variables that do not vary by observation, at most one value per station,
/// and the text variables, which the reader reads only whole, are read once, and so is a numeric
/// variable over the element dimension alone that several stations share, such as the time of the
/// orthogonal layout, one value per element, so its values are decoded once rather than once for every
/// station.
///
/// # Errors
///
/// Returns [`IngestorError::NetCdf`] when the coordinates or layout cannot be resolved or a variable
/// cannot be read, and [`IngestorError::ChannelClosed`] when the downstream channel has closed.
pub fn ingest_time_series(
    file: &NcFile,
    block_length: NonZeroUsize,
    nonexistent: &mut NonexistentDateLog,
    losses: &mut NetCdfLosses,
    batches: &mut RecordBatches<'_>,
) -> Result<(), IngestorError> {
    let root = file.root_group().map_err(NetCdfIngestError::from)?;
    let series = TimeSeries::resolve(file, root, &mut losses.skipped_variables)?;
    losses.unassigned_elements = series.layout.unassigned_elements();
    let station = StationValues::read(file, &series, nonexistent)?;
    for block in series.layout.blocks(file, block_length) {
        let block = block?;
        if block.observations().is_empty() {
            continue;
        }
        let values = BlockValues::read(file, &series, &station, &block, nonexistent)?;
        block
            .observations()
            .iter()
            .filter_map(|&observation| values.record(&series.layout, observation))
            .try_for_each(|record| batches.push(record))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        error::IngestorError,
        netcdf::{
            calendar::Calendar,
            coordinate_role::CoordinateRole,
            error::NetCdfIngestError,
            fixture::{annotate, coordinate, filled_variable, ingest, ingest_logged, ingest_losses, variable, write},
            ingest_losses::{NetCdfLosses, UnassignedElements},
            nonexistent_dates::{NonexistentDateLog, NonexistentDates},
            skipped_variables::{SkipReason, SkippedVariable},
            time_series::{
                fixture::{LATITUDE, LONGITUDE, Order, TIME, feature, opened, orthogonal, stations},
                observations::ingest_time_series,
            },
            variable_name::VariableName,
        },
        record_batches::RecordBatches,
    };
    use cassiopeia_common::{channel::ChannelSender, signal::Signal};
    use cassiopeia_ir::record::Record;
    use netcdf_writer::{DimensionId, NC_FILL_INT, NcFileBuilder, NcWriteFormat};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};
    use std::{
        num::{NonZeroU64, NonZeroUsize},
        sync::mpsc::sync_channel,
    };
    use temp_dir::TempDir;

    const FILL: f64 = -999.0;

    fn ingested(builder: &NcFileBuilder) -> Result<Vec<Record>, IngestorError> {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(builder, &path, NcWriteFormat::Classic);
        ingest(&path)
    }

    fn data(records: &[Record]) -> Vec<Map<String, Value>> {
        records.iter().map(|record| record.data().clone()).collect()
    }

    /// The station name, time and temperature of each record.
    fn readings(records: &[Record]) -> Vec<(Value, Value, Value)> {
        records
            .iter()
            .map(|record| {
                let field = |key: &str| record.data().get(key).cloned().unwrap_or(Value::Null);
                (field("station_name"), field("time"), field("temp"))
            })
            .collect()
    }

    /// Two stations' observations stored one after the other, counted by `row_size`.
    fn contiguous(row_sizes: &[i32], observations: u64) -> NcFileBuilder {
        contiguous_along(row_sizes, observations).0
    }

    /// The contiguous fixture, with its observation dimension.
    fn contiguous_along(row_sizes: &[i32], observations: u64) -> (NcFileBuilder, DimensionId) {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let obs = builder.add_dimension("obs", observations).unwrap();
        let counts = builder.add_variable::<i32>("row_size", &[station]).unwrap();
        annotate(&mut builder, counts, &[("sample_dimension", "obs")]);
        builder.write_variable(counts, row_sizes).unwrap();
        variable(&mut builder, "time", &[obs], &[0.0, 1.0, 0.0, 1.0, 2.0], TIME);
        variable(
            &mut builder,
            "temp",
            &[obs],
            &[10.0, 11.0, 20.0, 21.0, 22.0],
            &[("coordinates", "time lat lon station_name")],
        );
        (builder, obs)
    }

    /// One station observed at three times, the single layout, identified by a `timeseries_id`.
    fn single() -> NcFileBuilder {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "time", &[0.0, 1.0, 2.0], TIME);
        variable(&mut builder, "lat", &[], &[46.05], LATITUDE);
        variable(&mut builder, "lon", &[], &[14.5], LONGITUDE);
        let id_length = builder.add_dimension("id_strlen", 3).unwrap();
        let id = builder.add_char_variable("station_id", &[id_length]).unwrap();
        annotate(&mut builder, id, &[("cf_role", "timeseries_id")]);
        builder.write_char_variable_strings(id, &["LJU"]).unwrap();
        variable(&mut builder, "temp", &[time], &[10.0, 11.0, 12.0], &[("coordinates", "lat lon")]);
        builder
    }

    /// Two stations with three and two observations, the incomplete layout, padded with a fill value.
    fn incomplete() -> NcFileBuilder {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let obs = builder.add_dimension("obs", 3).unwrap();
        filled_variable(&mut builder, "time", &[station, obs], &[0.0, 1.0, 2.0, 5.0, 6.0, FILL], FILL, TIME);
        filled_variable(
            &mut builder,
            "temp",
            &[station, obs],
            &[10.0, 11.0, 12.0, 20.0, 21.0, FILL],
            FILL,
            &[("coordinates", "time lat lon station_name")],
        );
        builder
    }

    /// Three observations, each naming its station, the indexed ragged layout.
    fn indexed() -> NcFileBuilder {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let obs = builder.add_dimension("obs", 3).unwrap();
        let index = builder.add_variable::<i32>("stationIndex", &[obs]).unwrap();
        annotate(&mut builder, index, &[("instance_dimension", "station")]);
        builder.write_variable(index, &[1, 0, 1]).unwrap();
        variable(&mut builder, "time", &[obs], &[0.0, 0.0, 1.0], TIME);
        variable(
            &mut builder,
            "temp",
            &[obs],
            &[20.0, 10.0, 21.0],
            &[("coordinates", "time lat lon station_name")],
        );
        builder
    }

    /// The records of the file `builder` writes in `format`, read in blocks of at most `length`
    /// observations, and the nonexistent dates the read logged.
    fn in_blocks(builder: &NcFileBuilder, format: NcWriteFormat, length: usize) -> (Vec<Value>, NonexistentDateLog) {
        let (_dir, file) = opened(builder, format);
        let (sender, receiver) = sync_channel(1024);
        let sender = ChannelSender::bounded(sender);
        let mut nonexistent = NonexistentDateLog::default();
        let mut batches = RecordBatches::new(&sender, 4);
        ingest_time_series(
            &file,
            NonZeroUsize::new(length).unwrap(),
            &mut nonexistent,
            &mut NetCdfLosses::default(),
            &mut batches,
        )
        .unwrap();
        batches.finish().unwrap();
        drop(sender);
        let records = receiver
            .iter()
            .flat_map(|signal| match signal {
                Signal::Data(records) => records,
                Signal::Start | Signal::Stop | Signal::Meta(_) | Signal::Error(_) => panic!("expected a data signal"),
            })
            .map(|record| Value::Object(record.into_data()))
            .collect();
        (records, nonexistent)
    }

    #[test]
    fn every_layout_gives_the_same_records_in_the_same_order_whatever_the_block_length() {
        let layouts = [
            ("single", single()),
            ("orthogonal station by time", orthogonal(&Order::StationTime)),
            ("orthogonal time by station", orthogonal(&Order::TimeStation)),
            ("incomplete", incomplete()),
            ("contiguous ragged", contiguous(&[2, 3], 5)),
            ("indexed ragged", indexed()),
        ];
        for (layout, builder) in layouts {
            let expected: Vec<Value> = ingested(&builder)
                .unwrap()
                .into_iter()
                .map(|record| Value::Object(record.into_data()))
                .collect();
            assert!(!expected.is_empty(), "{layout}");
            for length in [1, 2, 3, 4, 5, 7] {
                assert_eq!(
                    in_blocks(&builder, NcWriteFormat::Classic, length).0,
                    expected,
                    "{layout} in blocks of {length}"
                );
            }
        }
    }

    #[test]
    fn a_netcdf4_archive_chunked_across_stations_gives_the_same_records_in_blocks() {
        let mut chunked = feature("timeSeries");
        let station = chunked.add_dimension("station", 2).unwrap();
        stations(&mut chunked, station);
        let time = coordinate(&mut chunked, "time", &[0.0, 1.0, 2.0], TIME);
        let temp = variable(
            &mut chunked,
            "temp",
            &[time, station],
            &[10.0, 20.0, 11.0, 21.0, 12.0, 22.0],
            &[("coordinates", "lat lon station_name")],
        );
        chunked.set_variable_chunking(temp, [2_u64, 2]).unwrap();
        chunked.set_variable_deflate(temp, Some(4), true).unwrap();

        let expected = in_blocks(&orthogonal(&Order::StationTime), NcWriteFormat::Classic, 64).0;
        for length in [1, 2, 64] {
            assert_eq!(in_blocks(&chunked, NcWriteFormat::Nc4, length).0, expected, "blocks of {length}");
        }
    }

    #[test]
    fn a_time_coordinate_every_station_shares_logs_its_dates_once_however_often_it_is_read() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let time = coordinate(
            &mut builder,
            "time",
            &[58.0, 59.0, 60.0],
            &[("standard_name", "time"), ("units", "days since 2026-01-01"), ("calendar", "360_day")],
        );
        variable(
            &mut builder,
            "temp",
            &[station, time],
            &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            &[("coordinates", "lat lon")],
        );

        for length in [1, 2, 3, 6] {
            let (records, nonexistent) = in_blocks(&builder, NcWriteFormat::Classic, length);
            assert_eq!(records.len(), 6);
            assert_eq!(
                nonexistent.variables(),
                [NonexistentDates {
                    variable: VariableName::from("time"),
                    calendar: Calendar::Day360,
                    first: "2026-02-29T00:00:00+00:00".to_owned(),
                    count: NonZeroU64::new(2).unwrap(),
                }],
                "blocks of {length}"
            );
        }
    }

    #[test]
    fn a_time_of_every_observation_read_in_blocks_counts_each_of_its_dates() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let obs = builder.add_dimension("obs", 2).unwrap();
        variable(
            &mut builder,
            "time",
            &[station, obs],
            &[58.0, 59.0, 59.0, 60.0],
            &[("standard_name", "time"), ("units", "days since 2026-01-01"), ("calendar", "360_day")],
        );
        variable(&mut builder, "temp", &[station, obs], &[1.0, 2.0, 3.0, 4.0], &[("coordinates", "time lat lon")]);

        // Days 58 and 59 of a 360-day year are February 29 and 30, and day 60 is March 1.
        let (_, nonexistent) = in_blocks(&builder, NcWriteFormat::Classic, 1);
        assert_eq!(nonexistent.variables().len(), 1);
        assert_eq!(nonexistent.variables()[0].first, "2026-02-29T00:00:00+00:00");
        assert_eq!(nonexistent.variables()[0].count, NonZeroU64::new(3).unwrap());
    }

    #[test]
    fn a_station_series_in_a_360_day_calendar_keeps_its_labels_and_logs_the_dates_the_gregorian_calendar_lacks() {
        let mut builder = feature("timeSeries");
        let time = coordinate(
            &mut builder,
            "time",
            &[58.0, 59.0, 60.0],
            &[("standard_name", "time"), ("units", "days since 2026-01-01"), ("calendar", "360_day")],
        );
        variable(&mut builder, "lat", &[], &[46.05], LATITUDE);
        variable(&mut builder, "lon", &[], &[14.5], LONGITUDE);
        variable(&mut builder, "temp", &[time], &[10.0, 11.0, 12.0], &[("coordinates", "lat lon")]);
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(&builder, &path, NcWriteFormat::Classic);

        let (records, nonexistent) = ingest_logged(&path);
        let times: Vec<Option<&Value>> = records.iter().map(|record| record.data().get("time")).collect();
        assert_eq!(
            times,
            [
                Some(&json!("2026-02-29T00:00:00+00:00")),
                Some(&json!("2026-02-30T00:00:00+00:00")),
                Some(&json!("2026-03-01T00:00:00+00:00")),
            ]
        );
        assert_eq!(
            nonexistent.lock().variables(),
            [NonexistentDates {
                variable: VariableName::from("time"),
                calendar: Calendar::Day360,
                first: "2026-02-29T00:00:00+00:00".to_owned(),
                count: NonZeroU64::new(2).unwrap(),
            }]
        );
    }

    #[test]
    fn a_single_station_becomes_one_record_per_time_with_its_identifier() {
        let records = ingested(&single()).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(
            Value::Object(records[1].data().clone()),
            json!({"latitude": 46.05, "longitude": 14.5, "time": "2026-01-01T01:00:00+00:00", "station_id": "LJU", "temp": 11.0})
        );
        assert!(records.iter().all(|record| record.data().get("station_id") == Some(&json!("LJU"))));
    }

    #[test]
    fn an_orthogonal_station_by_time_layout_gives_each_station_its_own_position_and_name() {
        let records = ingested(&orthogonal(&Order::StationTime)).unwrap();
        assert_eq!(records.len(), 6);
        assert_eq!(
            Value::Object(records[0].data().clone()),
            json!({"latitude": 46.0, "longitude": 14.0, "time": "2026-01-01T00:00:00+00:00", "station_name": "LJU", "temp": 10.0})
        );
        assert_eq!(
            Value::Object(records[5].data().clone()),
            json!({"latitude": 47.0, "longitude": 15.0, "time": "2026-01-01T02:00:00+00:00", "station_name": "MBX", "temp": 22.0})
        );
    }

    #[test]
    fn an_orthogonal_time_by_station_layout_gives_the_same_records() {
        let station_time = ingested(&orthogonal(&Order::StationTime)).unwrap();
        let time_station = ingested(&orthogonal(&Order::TimeStation)).unwrap();
        assert_eq!(data(&time_station), data(&station_time));
    }

    #[test]
    fn an_incomplete_layout_skips_the_fill_padded_slots() {
        let records = ingested(&incomplete()).unwrap();
        assert_eq!(
            readings(&records),
            vec![
                (json!("LJU"), json!("2026-01-01T00:00:00+00:00"), json!(10.0)),
                (json!("LJU"), json!("2026-01-01T01:00:00+00:00"), json!(11.0)),
                (json!("LJU"), json!("2026-01-01T02:00:00+00:00"), json!(12.0)),
                (json!("MBX"), json!("2026-01-01T05:00:00+00:00"), json!(20.0)),
                (json!("MBX"), json!("2026-01-01T06:00:00+00:00"), json!(21.0)),
            ]
        );
    }

    #[test]
    fn a_contiguous_ragged_array_assigns_each_run_of_observations_to_its_station() {
        let records = ingested(&contiguous(&[2, 3], 5)).unwrap();
        assert_eq!(
            readings(&records),
            vec![
                (json!("LJU"), json!("2026-01-01T00:00:00+00:00"), json!(10.0)),
                (json!("LJU"), json!("2026-01-01T01:00:00+00:00"), json!(11.0)),
                (json!("MBX"), json!("2026-01-01T00:00:00+00:00"), json!(20.0)),
                (json!("MBX"), json!("2026-01-01T01:00:00+00:00"), json!(21.0)),
                (json!("MBX"), json!("2026-01-01T02:00:00+00:00"), json!(22.0)),
            ]
        );
        assert_eq!(records[2].data().get("latitude"), Some(&json!(47.0)));
    }

    #[test]
    fn an_indexed_ragged_array_assigns_each_observation_to_its_indexed_station() {
        let records = ingested(&indexed()).unwrap();
        assert_eq!(
            readings(&records),
            vec![
                (json!("MBX"), json!("2026-01-01T00:00:00+00:00"), json!(20.0)),
                (json!("LJU"), json!("2026-01-01T00:00:00+00:00"), json!(10.0)),
                (json!("MBX"), json!("2026-01-01T01:00:00+00:00"), json!(21.0)),
            ]
        );
        assert_eq!(records[0].data().get("longitude"), Some(&json!(15.0)));
    }

    #[test]
    fn row_sizes_running_past_the_observation_dimension_are_an_invalid_ragged_array() {
        let error = ingested(&contiguous(&[2, 4], 5)).unwrap_err();
        assert!(
            matches!(&error, IngestorError::NetCdf(NetCdfIngestError::InvalidRaggedArray { variable }) if variable == "row_size"),
            "{error:?}"
        );
    }

    #[test]
    fn a_text_observation_variable_is_emitted_under_its_own_name_and_an_empty_one_is_omitted() {
        let (mut builder, obs) = contiguous_along(&[2, 3], 5);
        let flag_length = builder.add_dimension("flag_strlen", 1).unwrap();
        let flag = builder.add_char_variable("temp_dm", &[obs, flag_length]).unwrap();
        builder.write_char_variable_strings(flag, &["D", "", "R", "R", "D"]).unwrap();

        let records = ingested(&builder).unwrap();
        let flags: Vec<Option<&Value>> = records.iter().map(|record| record.data().get("temp_dm")).collect();
        assert_eq!(flags, vec![Some(&json!("D")), None, Some(&json!("R")), Some(&json!("R")), Some(&json!("D"))]);
        assert_eq!(records[1].data().get("temp"), Some(&json!(11.0)));
    }

    #[test]
    fn an_oceansites_station_with_length_one_position_and_height_dimensions_is_one_series() {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "TIME", &[0.0, 1.0, 2.0], TIME);
        let height = coordinate(
            &mut builder,
            "HEIGHT",
            &[4.0],
            &[("standard_name", "height"), ("units", "meters"), ("positive", "up"), ("axis", "Z")],
        );
        coordinate(&mut builder, "LATITUDE", &[0.0], LATITUDE);
        coordinate(&mut builder, "LONGITUDE", &[-140.0], LONGITUDE);
        variable(&mut builder, "AIRT", &[time, height], &[24.5, 24.6, 24.7], &[("units", "degree_Celsius")]);

        let records = ingested(&builder).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(
            Value::Object(records[2].data().clone()),
            json!({"latitude": 0.0, "longitude": -140.0, "time": "2026-01-01T02:00:00+00:00", "level_type": "height_above_ground", "level": 4, "AIRT": 24.7})
        );
    }

    #[test]
    fn a_mooring_depth_under_a_sea_water_temperature_and_its_unnamed_flag_is_a_depth_below_the_sea() {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "TIME", &[0.0, 1.0, 2.0], TIME);
        let depth = coordinate(
            &mut builder,
            "DEPTH",
            &[1.5],
            &[("standard_name", "depth"), ("units", "meters"), ("positive", "down"), ("axis", "Z")],
        );
        coordinate(&mut builder, "LATITUDE", &[0.0], LATITUDE);
        coordinate(&mut builder, "LONGITUDE", &[-140.0], LONGITUDE);
        variable(
            &mut builder,
            "TEMP",
            &[time, depth],
            &[24.5, 24.6, 24.7],
            &[("standard_name", "sea_water_temperature"), ("units", "degree_Celsius")],
        );
        variable(&mut builder, "TEMP_QC", &[time, depth], &[1.0, 1.0, 4.0], &[("long_name", "quality flag")]);

        let records = ingested(&builder).unwrap();
        assert_eq!(
            Value::Object(records[2].data().clone()),
            json!({
                "latitude": 0.0,
                "longitude": -140.0,
                "time": "2026-01-01T02:00:00+00:00",
                "level_type": "depth_below_sea",
                "level": 1.5,
                "TEMP": 24.7,
                "TEMP_QC": 4.0
            })
        );
    }

    #[test]
    fn a_ragged_file_whose_counts_lack_their_sample_dimension_is_an_unrecognized_layout() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let obs = builder.add_dimension("obs", 5).unwrap();
        let counts = builder.add_variable::<i32>("row_size", &[station]).unwrap();
        builder.write_variable(counts, &[2, 3]).unwrap();
        variable(&mut builder, "time", &[obs], &[0.0, 1.0, 0.0, 1.0, 2.0], TIME);
        variable(
            &mut builder,
            "temp",
            &[obs],
            &[10.0, 11.0, 20.0, 21.0, 22.0],
            &[("coordinates", "time lat lon")],
        );

        let error = ingested(&builder).unwrap_err();
        assert!(
            matches!(error, IngestorError::NetCdf(NetCdfIngestError::UnrecognizedTimeSeriesLayout)),
            "{error:?}"
        );
    }

    #[test]
    fn elements_past_the_last_station_count_belong_to_no_station_and_are_counted_as_lost() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(&contiguous(&[2, 2], 5), &path, NcWriteFormat::Classic);

        let (records, losses) = ingest_losses(&path);

        assert_eq!(records.len(), 4);
        assert_eq!(records[3].data().get("temp"), Some(&json!(21.0)));
        assert_eq!(
            losses.unassigned_elements,
            Some(UnassignedElements {
                counts: VariableName::from("row_size"),
                count: NonZeroU64::MIN,
            })
        );
    }

    #[test]
    fn counts_that_cover_every_element_leave_none_unassigned() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(&contiguous(&[2, 3], 5), &path, NcWriteFormat::Classic);

        let (records, losses) = ingest_losses(&path);

        assert_eq!(records.len(), 5);
        assert_eq!(losses, NetCdfLosses::default());
    }

    #[test]
    fn a_variable_over_a_dimension_outside_the_stations_and_observations_is_skipped_and_logged_with_its_reason() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let time = coordinate(&mut builder, "time", &[0.0, 1.0, 2.0], TIME);
        let coordinates = [("coordinates", "lat lon station_name")];
        variable(&mut builder, "temp", &[station, time], &[10.0, 11.0, 12.0, 20.0, 21.0, 22.0], &coordinates);
        let band = builder.add_dimension("band", 2).unwrap();
        variable(&mut builder, "radiance", &[station, time, band], &[0.0; 12], &coordinates);
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("stations.nc");
        write(&builder, &path, NcWriteFormat::Classic);

        let (records, losses) = ingest_losses(&path);

        assert_eq!(records.len(), 6);
        assert!(records.iter().all(|record| !record.data().contains_key("radiance")));
        assert_eq!(
            losses.skipped_variables.variables(),
            [SkippedVariable {
                variable: VariableName::from("radiance"),
                reason: SkipReason::OutsideStations,
            }]
        );
    }

    #[test]
    fn a_station_altitude_becomes_the_level() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 2).unwrap();
        stations(&mut builder, station);
        let time = coordinate(&mut builder, "time", &[0.0], TIME);
        variable(
            &mut builder,
            "alt",
            &[station],
            &[295.0, 275.0],
            &[("standard_name", "altitude"), ("units", "m")],
        );
        variable(
            &mut builder,
            "temp",
            &[station, time],
            &[10.0, 20.0],
            &[("coordinates", "lat lon alt station_name")],
        );

        let records = ingested(&builder).unwrap();
        assert_eq!(records[0].data().get("level_type"), Some(&json!("altitude_above_mean_sea")));
        assert_eq!(records[0].data().get("level"), Some(&json!(295)));
        assert_eq!(records[1].data().get("level"), Some(&json!(275)));
    }

    #[test]
    fn a_trajectory_is_an_unsupported_feature_type() {
        let mut builder = feature("trajectory");
        let time = coordinate(&mut builder, "time", &[0.0], TIME);
        variable(&mut builder, "temp", &[time], &[10.0], &[]);

        let error = ingested(&builder).unwrap_err();
        assert!(matches!(error, IngestorError::NetCdf(NetCdfIngestError::UnsupportedFeatureType { .. })));
    }

    #[test]
    fn a_time_series_without_a_latitude_is_missing_that_coordinate() {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "time", &[0.0], TIME);
        variable(&mut builder, "lat", &[], &[46.0], &[]);
        variable(&mut builder, "lon", &[], &[14.0], LONGITUDE);
        variable(&mut builder, "temp", &[time], &[10.0], &[("coordinates", "lat lon")]);

        let error = ingested(&builder).unwrap_err();
        assert!(matches!(
            error,
            IngestorError::NetCdf(NetCdfIngestError::MissingTimeSeriesCoordinate {
                role: CoordinateRole::Latitude
            })
        ));
    }

    #[test]
    fn a_masked_value_is_omitted_and_an_observation_masked_everywhere_yields_no_record() {
        let mut builder = feature("timeSeries");
        let time = coordinate(&mut builder, "time", &[0.0, 1.0, 2.0], TIME);
        variable(&mut builder, "lat", &[], &[46.0], LATITUDE);
        variable(&mut builder, "lon", &[], &[14.0], LONGITUDE);
        let coordinates = [("coordinates", "lat lon")];
        filled_variable(&mut builder, "temp", &[time], &[FILL, 11.0, FILL], FILL, &coordinates);
        filled_variable(&mut builder, "rh", &[time], &[60.0, 61.0, FILL], FILL, &coordinates);

        let records = ingested(&builder).unwrap();
        assert_eq!(records.len(), 2);
        assert!(!records[0].data().contains_key("temp"));
        assert_eq!(records[0].data().get("rh"), Some(&json!(60.0)));
        assert_eq!(records[1].data().get("temp"), Some(&json!(11.0)));
    }

    #[test]
    fn an_unset_station_identifier_without_a_fill_value_is_omitted() {
        let mut builder = feature("timeSeries");
        let station = builder.add_dimension("station", 1).unwrap();
        let identifier = builder.add_variable::<i32>("station", &[station]).unwrap();
        annotate(&mut builder, identifier, &[("cf_role", "timeseries_id")]);
        builder.write_variable(identifier, &[NC_FILL_INT]).unwrap();
        let time = coordinate(&mut builder, "time", &[0.0], TIME);
        variable(&mut builder, "lat", &[station], &[46.0], LATITUDE);
        variable(&mut builder, "lon", &[station], &[14.0], LONGITUDE);
        variable(&mut builder, "temp", &[station, time], &[10.0], &[("coordinates", "lat lon")]);

        let records = ingested(&builder).unwrap();
        assert_eq!(records.len(), 1);
        assert!(!records[0].data().contains_key("station"));
        assert_eq!(records[0].data().get("temp"), Some(&json!(10.0)));
    }
}
