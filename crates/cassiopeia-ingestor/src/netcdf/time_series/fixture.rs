use crate::netcdf::fixture::{annotate, coordinate, text, variable, write};
use netcdf_reader::NcFile;
use netcdf_writer::{DimensionId, NcFileBuilder, NcWriteFormat};
use temp_dir::TempDir;

/// The attributes of an hourly time coordinate.
pub(crate) const TIME: &[(&str, &str)] = &[("standard_name", "time"), ("units", "hours since 2026-01-01")];

/// The attributes of a latitude coordinate.
pub(crate) const LATITUDE: &[(&str, &str)] = &[("standard_name", "latitude"), ("units", "degrees_north")];

/// The attributes of a longitude coordinate.
pub(crate) const LONGITUDE: &[(&str, &str)] = &[("standard_name", "longitude"), ("units", "degrees_east")];

/// A builder declaring the given CF feature type.
pub(crate) fn feature(feature_type: &str) -> NcFileBuilder {
    let mut builder = NcFileBuilder::new();
    builder.add_attribute("featureType", text(feature_type)).unwrap();
    builder
}

/// Two stations along `station`: Ljubljana at 46 N 14 E and Maribor at 47 N 15 E, named by a
/// `timeseries_id` character variable.
pub(crate) fn stations(builder: &mut NcFileBuilder, station: DimensionId) {
    variable(builder, "lat", &[station], &[46.0, 47.0], LATITUDE);
    variable(builder, "lon", &[station], &[14.0, 15.0], LONGITUDE);
    let name_length = builder.add_dimension("name_strlen", 3).unwrap();
    let name = builder.add_char_variable("station_name", &[station, name_length]).unwrap();
    annotate(builder, name, &[("cf_role", "timeseries_id")]);
    builder.write_char_variable_strings(name, &["LJU", "MBX"]).unwrap();
}

/// The order of the dimensions of an orthogonal fixture's data variable.
pub(crate) enum Order {
    StationTime,
    TimeStation,
}

/// Two stations observed at the same three times, the orthogonal multidimensional layout.
pub(crate) fn orthogonal(order: &Order) -> NcFileBuilder {
    let mut builder = feature("timeSeries");
    let station = builder.add_dimension("station", 2).unwrap();
    stations(&mut builder, station);
    let time = coordinate(&mut builder, "time", &[0.0, 1.0, 2.0], TIME);
    let coordinates = [("coordinates", "lat lon station_name")];
    match order {
        Order::StationTime => variable(&mut builder, "temp", &[station, time], &[10.0, 11.0, 12.0, 20.0, 21.0, 22.0], &coordinates),
        Order::TimeStation => variable(&mut builder, "temp", &[time, station], &[10.0, 20.0, 11.0, 21.0, 12.0, 22.0], &coordinates),
    };
    builder
}

/// Writes the file `builder` holds in `format` and opens it, with the directory it lives in.
pub(crate) fn opened(builder: &NcFileBuilder, format: NcWriteFormat) -> (TempDir, NcFile) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("stations.nc");
    write(builder, &path, format);
    let file = NcFile::open(&path).unwrap();
    (dir, file)
}
