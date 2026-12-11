use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_ingestor::shapefile::unprojected_layer::UnprojectedLayer;
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::num::NonZeroU64;

/// The one-line summary: the source, and its lone layer or how many of its layers have no `.prj`
/// with the first of them.
fn headline(source: &Input, first: &UnprojectedLayer, total: NonZeroU64) -> String {
    match (&first.collection, total.get()) {
        (None, _) => format!("`{source}` has no `.prj`, so its coordinates were taken as EPSG:4326 and kept as stored"),
        (Some(layer), 1) => {
            format!("The layer `{layer}` of `{source}` has no `.prj`, so its coordinates were taken as EPSG:4326 and kept as stored")
        }
        (Some(layer), count) => {
            format!("{count} layers of `{source}` have no `.prj`, the first `{layer}`, so their coordinates were taken as EPSG:4326 and kept as stored")
        }
    }
}

/// Warns once for a shapefile source whose layers have no `.prj`, naming the first such layer, and
/// returns how many layers that was.
///
/// One diagnostic per source, carrying every such layer as an occurrence. A source's lone layer is
/// named by the source itself, and a layer of a bundle of several by the collection its records carry.
pub(crate) fn report_unprojected_layers(sink: &dyn DiagnosticSink, source: &Input, layers: &[UnprojectedLayer]) -> u64 {
    let (Some(total), Some(first)) = (u64::try_from(layers.len()).ok().and_then(NonZeroU64::new), layers.first()) else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::CrsAssumed, headline(source, first, total), total)
}

#[cfg(test)]
mod tests {
    use crate::{stages::unprojected_layers_report::report_unprojected_layers, test_reporter::RecordingReporter};
    use cassiopeia_common::{collection::CollectionName, input::Input};
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
    };
    use cassiopeia_ingestor::shapefile::unprojected_layer::UnprojectedLayer;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    fn layer(collection: &str) -> UnprojectedLayer {
        UnprojectedLayer {
            collection: Some(CollectionName::from(collection)),
        }
    }

    #[test]
    fn a_source_whose_layers_all_have_a_prj_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_unprojected_layers(&sink, &Input::Local(PathBuf::from("/data/roads.shp")), &[]), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn a_lone_layer_without_a_prj_is_one_warning_naming_the_source() {
        let sink = RecordingReporter::new();
        let source = Input::Local(PathBuf::from("/data/roads.shp"));

        let total = report_unprojected_layers(&sink, &source, &[UnprojectedLayer { collection: None }]);

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::CrsAssumed));
        assert_eq!(reported[0].code.to_string(), "ingest-crs-assumed");
        assert_eq!(
            reported[0].headline,
            "`/data/roads.shp` has no `.prj`, so its coordinates were taken as EPSG:4326 and kept as stored"
        );
        assert_eq!(reported[0].defining, [ContextField::Source(source)]);
    }

    #[test]
    fn one_layer_of_a_bundle_without_a_prj_is_named_with_its_bundle() {
        let sink = RecordingReporter::new();

        report_unprojected_layers(&sink, &Input::Local(PathBuf::from("/data/network.zip")), &[layer("roads")]);

        assert_eq!(
            sink.diagnostics()[0].headline,
            "The layer `roads` of `/data/network.zip` has no `.prj`, so its coordinates were taken as EPSG:4326 and kept as stored"
        );
    }

    #[test]
    fn several_layers_without_a_prj_are_one_warning_naming_the_first_and_counting_every_one() {
        let sink = RecordingReporter::new();

        let total = report_unprojected_layers(&sink, &Input::Local(PathBuf::from("/data/network.zip")), &[layer("areas"), layer("roads")]);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 1);
        assert_eq!(
            reported[0].headline,
            "2 layers of `/data/network.zip` have no `.prj`, the first `areas`, so their coordinates were taken as EPSG:4326 and kept as stored"
        );
        assert_eq!(reported[0].occurrences, 2);
    }
}
