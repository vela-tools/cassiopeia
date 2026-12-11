use crate::geopackage::error::GeoPackageIngestError;
use cassiopeia_crs::source::SourceCrs;
use geopackage::{GeoPackage, Layer, Srs};

/// The definition `gpkg_spatial_ref_sys` stores for a CRS it cannot describe: the required `srs_id`
/// rows -1 (undefined Cartesian) and 0 (undefined geographic) carry it (OGC 12-128r19 Requirement 11).
const UNDEFINED_DEFINITION: &str = "undefined";

/// How a table's geometries reach EPSG:4326, the WGS84 longitude and latitude RFC 7946 clause 4
/// requires.
#[derive(Debug)]
pub enum TableCrs {
    /// They need no reprojection: the table is an `attributes` table, which has no geometry, or its
    /// CRS is EPSG:4326 (a `GeoPackage` geometry stores x before y, so longitude comes first).
    Unchanged,
    /// The table's CRS is `undefined`, so its coordinates are assumed to be EPSG:4326 and emitted
    /// unchanged, matching how a shapefile without a `.prj` is read.
    Undefined,
    /// They are reprojected from the table's CRS, boxed because its two prepared projections are
    /// large beside the other variants, which carry nothing.
    Reprojected(Box<SourceCrs>),
}

impl TableCrs {
    /// The CRS the geometries are reprojected from, or `None` when they are emitted unchanged.
    #[must_use]
    pub fn reprojection(&self) -> Option<&SourceCrs> {
        match self {
            TableCrs::Reprojected(crs) => Some(crs.as_ref()),
            TableCrs::Unchanged | TableCrs::Undefined => None,
        }
    }
}

/// Reads the CRS of a table's geometry column from `gpkg_spatial_ref_sys` and decides how its
/// geometries reach EPSG:4326.
///
/// A table whose CRS is neither EPSG:4326 nor `undefined` is reprojected from its definition, the WKT2
/// one of the `gpkg_crs_wkt` extension preferred over the WKT1 one when both are present, as that
/// extension directs (OGC 12-128r19 Annex F.10).
///
/// # Errors
///
/// Returns [`GeoPackageIngestError::UnknownSrs`] when the column's `srs_id` has no
/// `gpkg_spatial_ref_sys` row, [`GeoPackageIngestError::Read`] when that table cannot be read, or
/// [`GeoPackageIngestError::Crs`] when the definition cannot be parsed into a supported CRS.
pub fn read_source_crs(gpkg: &GeoPackage, layer: &Layer<'_>) -> Result<TableCrs, GeoPackageIngestError> {
    let Some(geometry_column) = layer.geometry_column() else {
        return Ok(TableCrs::Unchanged);
    };
    let srs_id = geometry_column.srs_id;
    let srs = gpkg.srs(srs_id)?.ok_or_else(|| GeoPackageIngestError::UnknownSrs {
        table: layer.table_name().to_string(),
        srs_id,
    })?;
    if is_wgs84(&srs) {
        return Ok(TableCrs::Unchanged);
    }

    let definition = srs.definition_wkt2.as_deref().unwrap_or(&srs.definition);
    if definition.trim().eq_ignore_ascii_case(UNDEFINED_DEFINITION) {
        return Ok(TableCrs::Undefined);
    }

    Ok(TableCrs::Reprojected(Box::new(SourceCrs::from_wkt(definition)?)))
}

/// Whether `srs` is EPSG:4326, the WGS84 geographic CRS every emitted geometry is expressed in.
fn is_wgs84(srs: &Srs) -> bool {
    srs.organization.eq_ignore_ascii_case("EPSG") && srs.organization_coordsys_id == 4326
}
