use crate::{
    content::Content,
    detectors::{
        csv::CsvDetector,
        geopackage::GeoPackageDetector,
        grib::GribDetector,
        json::JsonDetector,
        kml::KmlDetector,
        netcdf::NetCdfDetector,
        shapefile::ShapefileDetector,
        snapshot::SnapshotDetector,
        xml::XmlDetector,
    },
    profile::Profile,
};

pub mod csv;
pub mod geopackage;
pub mod grib;
pub mod json;
pub mod json_lines;
pub mod kml;
pub mod netcdf;
pub mod shapefile;
pub mod snapshot;
pub mod xml;

/// A single-format detector: inspects a byte buffer and reports a [`Profile`] when it recognises it.
pub trait Detector: Send + Sync {
    /// Attempts to detect the format of `content`, returning a [`Profile`] on a match.
    ///
    /// # Arguments
    /// * `content` - The full content of the file or buffer being profiled, with the encoding context
    ///   its source supplied.
    fn detect(&self, content: &Content<'_>) -> Option<Profile>;
}

/// The detectors run by [`crate::profile_path`] and [`crate::profile_bytes`], in order.
///
/// Order is significant: the cheapest and most specific check runs first. GRIB is an unambiguous
/// four-octet binary magic, so it leads; then the `GeoPackage` (the SQLite header and its `application_id`),
/// then `NetCDF` (the classic `CDF` magic, or the HDF5 signature at its user-block offsets), then the
/// shapefile (its own four-octet file code, or a `.shp` zip member), then KML, the SensorThings and
/// NGSI-v2 snapshots and the JSON family. KML is itself XML, so the specific KML check must precede
/// the permissive generic-XML detector, which in turn precedes the CSV detector, which would otherwise
/// accept many delimited text files. A snapshot's header line is a JSON object, so the snapshot checks
/// must precede the JSON detector. The slice is `'static`: no per-call allocation occurs.
#[must_use]
pub const fn default_detectors() -> &'static [&'static dyn Detector] {
    &[
        &GribDetector,
        &GeoPackageDetector,
        &NetCdfDetector,
        &ShapefileDetector,
        &KmlDetector,
        &SnapshotDetector::SENSORTHINGS,
        &SnapshotDetector::NGSI_V2,
        &JsonDetector,
        &XmlDetector,
        &CsvDetector,
    ]
}

#[cfg(test)]
mod tests {
    use crate::{content::Content, detectors::default_detectors};
    use cassiopeia_common::format::DataFormat;
    use pretty_assertions::assert_eq;

    #[test]
    fn detectors_run_kml_then_json_then_xml_then_csv() {
        let formats: Vec<DataFormat> = [
            b"<?xml version=\"1.0\"?><kml xmlns=\"http://www.opengis.net/kml/2.2\"/>".as_slice(),
            br#"{"a":1}"#.as_slice(),
            b"<root/>".as_slice(),
            b"id,name\n1,alpha\n".as_slice(),
        ]
        .iter()
        .filter_map(|bytes| default_detectors().iter().find_map(|d| d.detect(&Content::new(bytes))))
        .map(|profile| *profile.format())
        .collect();

        // The KML sample is XML too, but the specific KML detector precedes the generic XML one.
        assert_eq!(formats, vec![DataFormat::Kml, DataFormat::Json, DataFormat::Xml, DataFormat::Csv]);
    }

    #[test]
    fn there_are_exactly_ten_detectors() {
        assert_eq!(default_detectors().len(), 10);
    }

    #[test]
    fn grib_magic_is_detected_ahead_of_the_text_detectors() {
        let profile = default_detectors()
            .iter()
            .find_map(|d| d.detect(&Content::new(b"GRIB\x00\x00\x00\x02")))
            .expect("GRIB magic is recognised");
        assert_eq!(*profile.format(), DataFormat::Grib);
    }
}
