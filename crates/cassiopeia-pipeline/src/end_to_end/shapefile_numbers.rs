use crate::end_to_end::{
    harness::{RunBinding, RunSchemas, RunSetup, STORES, attempt_source_end_to_end, entity_ids},
    mapping_format_deprecation::V4_DEPRECATION,
};
use pretty_assertions::assert_eq;
use serde_json::json;
use std::path::Path;

/// An identifier and a name built from the point's integer `id`, and its `Integer64` `osm_id` read as
/// an integer.
const POINT: &str = r#"{
    version: "v4",
    dataModel: "PointOfInterest",
    identity: {
        entityName: "Point-{{ properties.id }}",
    },
    attributes: {
        name: { source: "Stop {{ properties.id }}" },
        osmId: { source: "{{ properties.osm_id }}", transformation: "integer" },
    },
}"#;

/// The schemas the point validates against: the run checks the numbers the mapping writes, not what a
/// `PointOfInterest` schema requires.
const POINT_SCHEMAS: RunSchemas<'static> = RunSchemas::Permissive(&["PointOfInterest"]);

#[test]
fn a_shapefile_s_integer_fields_reach_the_entity_as_the_integers_they_store() {
    // GDAL 3.13 wrote the shapefile from `point.geojson` beside it, with
    // `ogr2ogr -f "ESRI Shapefile" point.shp point.geojson`. Its `id` is an `Integer (9.0)` field
    // storing `1` and its `osm_id` an `Integer64 (18.0)` field storing `9007199254740993`, both
    // written as `N` fields without decimals.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shapefile/point.shp");

    for store in STORES {
        let (result, outcome) = attempt_source_end_to_end(
            store,
            &source.display().to_string(),
            &RunBinding::Mapping(POINT),
            &RunSetup::files(&POINT_SCHEMAS, ""),
        );
        result.unwrap();

        assert_eq!(entity_ids(&outcome), ["urn:ngsi-ld:PointOfInterest:Point-1"], "{store:?}");
        let entity = &outcome.entities[0];
        assert_eq!(entity["name"]["value"], json!("Stop 1"), "{store:?}: {entity:?}");
        assert_eq!(entity["osmId"]["value"], json!(9_007_199_254_740_993_i64), "{store:?}: {entity:?}");
        assert_eq!(outcome.warnings, V4_DEPRECATION, "{store:?}: {:?}", outcome.diagnostics);
    }
}
