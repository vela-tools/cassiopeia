use crate::{
    end_to_end::{
        harness::{RunBinding, RunOutcome, RunSchemas, RunSetup, STORES, attempt_source_end_to_end, entity_ids},
        mapping_format_deprecation::V4_DEPRECATION,
    },
    test_reporter::RecordedDiagnostic,
};
use cassiopeia_common::store_kind::StoreKind;
use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode};
use pretty_assertions::assert_eq;
use std::{
    fs,
    path::{Path, PathBuf},
};
use temp_dir::TempDir;

/// One entity per grid cell, named by its position, carrying the cell's `t2m`.
const CELL: &str = r#"{
    version: "v4",
    dataModel: "Cell",
    identity: {
        entityName: "C-{{ latitude }}-{{ longitude }}",
    },
    attributes: {
        t: { source: "{{ t2m }}" },
    },
}"#;

/// One entity per station observation, named by its temperature, which no two observations share.
const READING: &str = r#"{
    version: "v4",
    dataModel: "Reading",
    identity: {
        entityName: "R-{{ temp }}",
    },
    attributes: {
        temperature: { source: "{{ temp }}" },
    },
}"#;

/// One entity per feature, named by its `id`.
const POINT: &str = r#"{
    version: "v4",
    dataModel: "PointOfInterest",
    identity: {
        entityName: "Point-{{ properties.id }}",
    },
    attributes: {
        name: { source: "Stop {{ properties.id }}" },
    },
}"#;

/// The schemas every entity of these runs validates against: the runs check what is reported, not
/// what a schema requires.
const SCHEMAS: RunSchemas<'static> = RunSchemas::Permissive(&["Cell", "Reading", "PointOfInterest"]);

/// The fixture `name` of this crate's test fixtures.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// Maps `source` with `mapping` on `store` into files, which must succeed.
fn mapped(store: StoreKind, source: &Path, mapping: &'static str) -> RunOutcome {
    let (result, outcome) = attempt_source_end_to_end(
        store,
        &source.display().to_string(),
        &RunBinding::Mapping(mapping),
        &RunSetup::files(&SCHEMAS, ""),
    );
    result.unwrap();
    outcome
}

/// The run's one warning under the ingest code `code`.
fn the_warning(outcome: &RunOutcome, code: IngestCode) -> &RecordedDiagnostic {
    let reported = outcome.coded(DiagnosticCode::Ingest(code));
    assert_eq!(reported.len(), 1, "{code}: {:?}", outcome.diagnostics);
    reported[0]
}

#[test]
fn a_regular_grid_beside_a_curvilinear_one_writes_the_regular_cell_and_warns_once_that_three_variables_were_skipped() {
    // `ncgen -o mix.nc mix.cdl` wrote the file from `mix.cdl` beside it: a regular `t2m` and a
    // curvilinear `sst` located by `nav_lat` and `nav_lon`, whose dimensions `nj` and `ni` have no
    // coordinate variable.
    let source = fixture("netcdf/mix.nc");

    for store in STORES {
        let outcome = mapped(store, &source, CELL);

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Cell:C-480-160"], "{store:?}");
        let skipped = the_warning(&outcome, IngestCode::VariablesSkipped);
        assert_eq!(skipped.code.to_string(), "ingest-variables-skipped");
        assert_eq!(
            skipped.headline,
            format!(
                "3 variables of `{}` were skipped, so the records do not carry them: `nav_lat`, as its dimension `nj` has no coordinate variable, and 2 more",
                source.display()
            )
        );
        assert_eq!(skipped.occurrences, 3, "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION + 3, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_netcdf4_grid_with_a_subgroup_writes_its_root_group_and_warns_that_the_subgroup_is_not_read() {
    // `ncgen -k nc4 -o grid-subgroup.nc grid-subgroup.cdl` wrote the file from the CDL beside it: a
    // root `t2m` and a `t2m` of its own in the subgroup `forecast`.
    let source = fixture("netcdf/grid-subgroup.nc");

    for store in STORES {
        let outcome = mapped(store, &source, CELL);

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:Cell:C-480-160"], "{store:?}");
        assert_eq!(
            the_warning(&outcome, IngestCode::SubgroupsUnread).headline,
            format!(
                "`{}` holds 1 subgroup, `forecast`, which is not read, so only its root group gave records",
                source.display()
            )
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION + 1, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_netcdf4_station_file_with_a_subgroup_writes_its_root_group_and_warns_that_the_subgroup_is_not_read() {
    // `ncgen -k nc4 -o stations-subgroup.nc stations-subgroup.cdl` wrote the file from the CDL beside
    // it: one station observed twice, with its quality flags in the subgroup `quality`.
    let source = fixture("netcdf/stations-subgroup.nc");

    for store in STORES {
        let outcome = mapped(store, &source, READING);

        assert_eq!(entity_ids(&outcome).len(), 2, "{store:?}");
        assert_eq!(
            the_warning(&outcome, IngestCode::SubgroupsUnread).headline,
            format!(
                "`{}` holds 1 subgroup, `quality`, which is not read, so only its root group gave records",
                source.display()
            )
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION + 1, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_contiguous_ragged_array_with_an_element_past_the_last_station_warns_how_many_elements_were_left_out() {
    // `ncgen -o ragged-leftover.nc ragged-leftover.cdl` wrote the file from the CDL beside it: two
    // stations of two observations each over five elements, so the fifth belongs to no station.
    let source = fixture("netcdf/ragged-leftover.nc");

    for store in STORES {
        let outcome = mapped(store, &source, READING);

        assert_eq!(entity_ids(&outcome).len(), 4, "{store:?}");
        let unassigned = the_warning(&outcome, IngestCode::ElementsUnassigned);
        assert_eq!(
            unassigned.headline,
            format!(
                "1 element of `{}` follows the last station's run that `row_size` counts, so it belongs to no station and gave no record",
                source.display()
            )
        );
        assert_eq!(unassigned.occurrences, 1, "{store:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION + 1, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[test]
fn a_shapefile_without_a_prj_warns_naming_the_file_that_its_coordinates_were_taken_as_epsg_4326() {
    // The point shapefile of the shapefile fixtures, copied without its `.prj`.
    let directory = TempDir::new().unwrap();
    for extension in ["shp", "shx", "dbf"] {
        fs::copy(
            fixture(&format!("shapefile/point.{extension}")),
            directory.path().join(format!("point.{extension}")),
        )
        .unwrap();
    }
    let source = directory.path().join("point.shp");

    for store in STORES {
        let outcome = mapped(store, &source, POINT);

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:PointOfInterest:Point-1"], "{store:?}");
        let assumed = the_warning(&outcome, IngestCode::CrsAssumed);
        assert_eq!(assumed.code.to_string(), "ingest-crs-assumed");
        assert_eq!(
            assumed.headline,
            format!(
                "`{}` has no `.prj`, so its coordinates were taken as EPSG:4326 and kept as stored",
                source.display()
            )
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION + 1, "{store:?}: {:?}", outcome.diagnostics);
    }
}

#[cfg(feature = "geopackage")]
#[test]
fn a_geopackage_table_of_an_undefined_crs_warns_naming_the_table_that_its_coordinates_were_taken_as_epsg_4326() {
    // GDAL 3.13 wrote the file from the shapefile fixtures' `point.geojson` with
    // `ogr2ogr -f GPKG undefined-crs.gpkg point.geojson -lco SRID=0 -lco SPATIAL_INDEX=NO`, so its
    // table `point` names the `srs_id` 0, whose definition is `undefined`.
    let source = fixture("geopackage/undefined-crs.gpkg");

    for store in STORES {
        let outcome = mapped(store, &source, POINT);

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:PointOfInterest:Point-1"], "{store:?}");
        assert_eq!(
            the_warning(&outcome, IngestCode::CrsAssumed).headline,
            format!(
                "The table `point` of `{}` has an `undefined` coordinate reference system, so its coordinates were taken as EPSG:4326 and kept as stored",
                source.display()
            )
        );
        assert_eq!(outcome.warnings, V4_DEPRECATION + 1, "{store:?}: {:?}", outcome.diagnostics);
    }
}
