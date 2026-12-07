use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use strum::Display;

/// The source formats Cassiopeia can ingest.
///
/// One enum is shared by the profiler, the collector, the ingestors, and the CLI so a format is
/// named the same way at every stage.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ValueEnum, Display)]
#[serde(rename_all = "kebab-case")]
pub enum DataFormat {
    /// Detect the format from the file extension or the content.
    #[default]
    #[strum(serialize = "auto")]
    Auto,

    /// Comma-separated values.
    #[strum(serialize = "CSV")]
    Csv,

    /// A JSON document: an array of objects, or objects whose arrays of objects nest at any depth.
    #[strum(serialize = "JSON")]
    Json,

    /// A `GeoJSON` `FeatureCollection`.
    #[serde(alias = "geojson")]
    #[value(name = "geojson")]
    #[strum(serialize = "GeoJSON")]
    GeoJson,

    /// Keyhole Markup Language.
    #[serde(alias = "kml")]
    #[value(name = "kml")]
    #[strum(serialize = "KML")]
    Kml,

    /// Zipped Keyhole Markup Language.
    #[serde(alias = "kmz")]
    #[value(name = "kmz")]
    #[strum(serialize = "KMZ")]
    Kmz,

    /// WMO GRIB gridded binary (meteorological/climate fields).
    ///
    /// One user-facing format with no edition number; the edition (GRIB1 vs GRIB2) is inspected at
    /// runtime by the profiler, and read from the header by the ingestor as a fallback.
    #[serde(alias = "grib")]
    #[value(name = "grib")]
    #[strum(serialize = "GRIB")]
    Grib,

    /// ESRI Shapefile: a geometry `.shp` with its companion `.dbf`/`.shx`/`.prj`/`.cpg` files.
    ///
    /// One user-facing format covering both a bare local `.shp` (its siblings resolved from the same
    /// directory) and a `.zip` bundle of the companion set; the carrier is chosen at runtime by the
    /// ingestor from the leading bytes, not the declared format.
    #[serde(alias = "shapefile")]
    #[value(name = "shapefile")]
    #[strum(serialize = "Shapefile")]
    Shapefile,

    /// OGC `GeoPackage`: a SQLite database holding feature and attribute tables.
    ///
    /// Every `features` and `attributes` table listed in `gpkg_contents` is read; a file holding
    /// several of them routes each table to its own collection.
    #[serde(alias = "geopackage")]
    #[value(name = "geopackage")]
    #[strum(serialize = "GeoPackage")]
    GeoPackage,

    /// `NetCDF`: the classic CDF-1, CDF-2 and CDF-5 formats and `NetCDF-4` on HDF5.
    ///
    /// A gridded file pivots its data variables into columns of one location record per cell, and a
    /// CF discrete sampling geometry `timeSeries` file into one record per observation, so like GRIB
    /// it is a single flat table of locations.
    #[serde(alias = "netcdf")]
    #[value(name = "netcdf")]
    #[strum(serialize = "NetCDF")]
    NetCdf,

    /// Generic XML.
    ///
    /// Schemaless like JSON: the ingestor discovers records at parse time from a deterministic
    /// convention (a repeated child element under the root), so there is no configured parsing knob
    /// and no attached format metadata. KML, a specific XML dialect, is a distinct format detected
    /// ahead of this generic one.
    #[serde(alias = "xml")]
    #[value(name = "xml")]
    #[strum(serialize = "XML")]
    Xml,

    /// An OGC SensorThings API server, read from its service root, or a snapshot file: the readings
    /// one SensorThings read collected, as JSON Lines.
    ///
    /// A snapshot's first line is a header that states where, how and when the readings were read, so
    /// it is detected ahead of generic JSON, and its records are built from the Things, data streams
    /// and Observations it holds rather than split from collections.
    #[serde(alias = "sensorthings")]
    #[value(name = "sensorthings")]
    #[strum(serialize = "SensorThings")]
    SensorThings,

    /// An NGSI-v2 context broker, read from its API root, or a snapshot file: the entities one read of
    /// a broker collected, as JSON Lines.
    ///
    /// A snapshot's first line is a header that states the broker, the tenant and the service paths
    /// the entities were read from, and how and when, so it is detected ahead of generic JSON. Each
    /// further line is one entity, whose record is labelled with its entity type, so each type is one
    /// collection.
    #[strum(serialize = "NGSI-v2")]
    NgsiV2,
}

impl DataFormat {
    /// The file extension the collector uses when it has to name a downloaded source.
    ///
    /// `Auto` has no extension of its own, because the format is not yet known when it is set.
    #[must_use]
    pub const fn extension(&self) -> &'static str {
        match self {
            DataFormat::Auto => "",
            DataFormat::Csv => "csv",
            DataFormat::Json => "json",
            DataFormat::GeoJson => "geojson",
            DataFormat::Kml => "kml",
            DataFormat::Kmz => "kmz",
            DataFormat::Grib => "grib",
            DataFormat::Shapefile => "shp",
            DataFormat::GeoPackage => "gpkg",
            DataFormat::NetCdf => "nc",
            DataFormat::Xml => "xml",
            DataFormat::SensorThings | DataFormat::NgsiV2 => "jsonl",
        }
    }

    /// Whether this format can pack several logical record collections into one source.
    ///
    /// KML nests placemarks under sibling `<Folder>`s, a shapefile `.zip` bundle can hold several
    /// `.shp` layers (each becoming one collection), a `GeoPackage` can hold several feature and
    /// attribute tables (each becoming one collection), and a JSON document can nest arrays of objects
    /// (each labelled by its member path), and an NGSI-v2 snapshot labels each entity with its entity
    /// type, so one source can carry collections a manifest routes to different entity types; CSV, `GeoJSON`, XML and a SensorThings snapshot are always a single collection.
    /// GRIB and `NetCDF` are single-collection too: their parameters are pivoted into columns of one
    /// location record (like a CSV row), not split into separate collections. This is the static, format-stated
    /// guarantee used for an early manifest check; when the format is `Auto`/omitted the runtime router
    /// in the expander is the backstop instead.
    #[must_use]
    pub const fn supports_collections(&self) -> bool {
        match self {
            DataFormat::Kml | DataFormat::Kmz | DataFormat::Shapefile | DataFormat::GeoPackage | DataFormat::Json | DataFormat::NgsiV2 => true,
            DataFormat::Auto | DataFormat::Csv | DataFormat::GeoJson | DataFormat::Grib | DataFormat::NetCdf | DataFormat::Xml | DataFormat::SensorThings => {
                false
            }
        }
    }

    /// The format as an `Option`, where `Auto` becomes `None`.
    ///
    /// `Auto` is a CLI-level placeholder for "not stated"; every stage past argument parsing works
    /// with `Option<DataFormat>` instead.
    #[must_use]
    pub const fn to_option(self) -> Option<DataFormat> {
        match self {
            DataFormat::Auto => None,
            DataFormat::Csv
            | DataFormat::Json
            | DataFormat::GeoJson
            | DataFormat::Kml
            | DataFormat::Kmz
            | DataFormat::Grib
            | DataFormat::Shapefile
            | DataFormat::GeoPackage
            | DataFormat::NetCdf
            | DataFormat::Xml
            | DataFormat::SensorThings
            | DataFormat::NgsiV2 => Some(self),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::format::DataFormat;
    use clap::ValueEnum;
    use pretty_assertions::assert_eq;

    #[test]
    fn auto_carries_no_extension_and_no_concrete_format() {
        assert_eq!(DataFormat::Auto.extension(), "");
        assert_eq!(DataFormat::Auto.to_option(), None);
    }

    #[test]
    fn a_concrete_format_survives_the_conversion_to_option() {
        assert_eq!(DataFormat::Csv.to_option(), Some(DataFormat::Csv));
    }

    #[test]
    fn display_uses_the_conventional_spelling_of_each_format() {
        assert_eq!(DataFormat::GeoJson.to_string(), "GeoJSON");
    }

    #[test]
    fn only_the_kml_family_shapefile_geopackage_json_and_ngsi_v2_support_multiple_collections() {
        assert!(DataFormat::Kml.supports_collections());
        assert!(DataFormat::GeoPackage.supports_collections());
        assert!(DataFormat::Kmz.supports_collections());
        assert!(!DataFormat::Auto.supports_collections());
        assert!(!DataFormat::Csv.supports_collections());
        assert!(DataFormat::Json.supports_collections());
        assert!(DataFormat::NgsiV2.supports_collections());
        assert!(!DataFormat::GeoJson.supports_collections());
        // GRIB pivots parameters into columns of one location record, so it is single-collection.
        assert!(!DataFormat::Grib.supports_collections());
        // XML is single-collection; records come from one repeated child element.
        assert!(!DataFormat::Xml.supports_collections());
    }

    #[test]
    fn grib_carries_its_extension_and_survives_the_conversion_to_option() {
        assert_eq!(DataFormat::Grib.extension(), "grib");
        assert_eq!(DataFormat::Grib.to_option(), Some(DataFormat::Grib));
    }

    #[test]
    fn shapefile_carries_its_extension_supports_collections_and_survives_to_option() {
        assert_eq!(DataFormat::Shapefile.extension(), "shp");
        assert!(DataFormat::Shapefile.supports_collections());
        assert_eq!(DataFormat::Shapefile.to_option(), Some(DataFormat::Shapefile));
    }

    #[test]
    fn shapefile_deserializes_from_its_lowercase_alias_and_displays_conventionally() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""shapefile""#).unwrap(), DataFormat::Shapefile);
        assert_eq!(DataFormat::Shapefile.to_string(), "Shapefile");
    }

    #[test]
    fn geopackage_carries_its_extension_supports_collections_and_survives_to_option() {
        assert_eq!(DataFormat::GeoPackage.extension(), "gpkg");
        assert!(DataFormat::GeoPackage.supports_collections());
        assert_eq!(DataFormat::GeoPackage.to_option(), Some(DataFormat::GeoPackage));
    }

    #[test]
    fn geopackage_deserializes_from_both_spellings_and_displays_conventionally() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""geopackage""#).unwrap(), DataFormat::GeoPackage);
        assert_eq!(serde_json::from_str::<DataFormat>(r#""geo-package""#).unwrap(), DataFormat::GeoPackage);
        assert_eq!(DataFormat::GeoPackage.to_string(), "GeoPackage");
    }

    #[test]
    fn netcdf_carries_its_extension_is_single_collection_and_survives_to_option() {
        assert_eq!(DataFormat::NetCdf.extension(), "nc");
        assert!(!DataFormat::NetCdf.supports_collections());
        assert_eq!(DataFormat::NetCdf.to_option(), Some(DataFormat::NetCdf));
    }

    #[test]
    fn netcdf_deserializes_from_both_spellings_and_displays_conventionally() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""netcdf""#).unwrap(), DataFormat::NetCdf);
        assert_eq!(serde_json::from_str::<DataFormat>(r#""net-cdf""#).unwrap(), DataFormat::NetCdf);
        assert_eq!(DataFormat::NetCdf.to_string(), "NetCDF");
    }

    #[test]
    fn xml_carries_its_extension_and_survives_the_conversion_to_option() {
        assert_eq!(DataFormat::Xml.extension(), "xml");
        assert_eq!(DataFormat::Xml.to_option(), Some(DataFormat::Xml));
    }

    #[test]
    fn xml_deserializes_from_its_lowercase_alias_and_displays_conventionally() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""xml""#).unwrap(), DataFormat::Xml);
        assert_eq!(DataFormat::Xml.to_string(), "XML");
    }

    #[test]
    fn sensorthings_carries_the_json_lines_extension_is_single_collection_and_survives_to_option() {
        assert_eq!(DataFormat::SensorThings.extension(), "jsonl");
        assert!(!DataFormat::SensorThings.supports_collections());
        assert_eq!(DataFormat::SensorThings.to_option(), Some(DataFormat::SensorThings));
    }

    #[test]
    fn sensorthings_deserializes_from_both_spellings_and_displays_conventionally() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""sensorthings""#).unwrap(), DataFormat::SensorThings);
        assert_eq!(serde_json::from_str::<DataFormat>(r#""sensor-things""#).unwrap(), DataFormat::SensorThings);
        assert_eq!(DataFormat::SensorThings.to_string(), "SensorThings");
    }

    #[test]
    fn ngsi_v2_carries_the_json_lines_extension_supports_collections_and_survives_to_option() {
        assert_eq!(DataFormat::NgsiV2.extension(), "jsonl");
        assert!(DataFormat::NgsiV2.supports_collections());
        assert_eq!(DataFormat::NgsiV2.to_option(), Some(DataFormat::NgsiV2));
    }

    #[test]
    fn the_format_is_spelled_ngsi_v2_and_displayed_ngsi_v2() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""ngsi-v2""#).unwrap(), DataFormat::NgsiV2);
        assert_eq!(serde_json::to_string(&DataFormat::NgsiV2).unwrap(), r#""ngsi-v2""#);
        assert_eq!(DataFormat::from_str("ngsi-v2", false), Ok(DataFormat::NgsiV2));
        assert_eq!(DataFormat::NgsiV2.to_string(), "NGSI-v2");
    }

    #[test]
    fn geojson_deserializes_from_both_the_kebab_case_and_the_conventional_spelling() {
        assert_eq!(serde_json::from_str::<DataFormat>(r#""geo-json""#).unwrap(), DataFormat::GeoJson);
        assert_eq!(serde_json::from_str::<DataFormat>(r#""geojson""#).unwrap(), DataFormat::GeoJson);
    }
}
