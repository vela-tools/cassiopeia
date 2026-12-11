use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::{collection::CollectionName, input::Input};
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::num::NonZeroU64;

/// The one-line summary: the file, and how many of its tables have an `undefined` coordinate reference
/// system with the first of them.
fn headline(source: &Input, first: &CollectionName, total: NonZeroU64) -> String {
    match total.get() {
        1 => format!(
            "The table `{first}` of `{source}` has an `undefined` coordinate reference system, so its coordinates were taken as EPSG:4326 and kept as stored"
        ),
        count => format!(
            "{count} tables of `{source}` have an `undefined` coordinate reference system, the first `{first}`, so their coordinates were taken as EPSG:4326 and kept as stored"
        ),
    }
}

/// Warns once for a `GeoPackage` whose tables read have an `undefined` coordinate reference system,
/// naming the first such table, and returns how many tables that was.
///
/// One diagnostic per file, carrying every such table as an occurrence, since the tables share one
/// assumption: that the file's undefined coordinates are EPSG:4326.
pub(crate) fn report_undefined_crs_tables(sink: &dyn DiagnosticSink, source: &Input, tables: &[CollectionName]) -> u64 {
    let (Some(total), Some(first)) = (u64::try_from(tables.len()).ok().and_then(NonZeroU64::new), tables.first()) else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::CrsAssumed, headline(source, first, total), total)
}

#[cfg(test)]
mod tests {
    use crate::{stages::undefined_crs_tables_report::report_undefined_crs_tables, test_reporter::RecordingReporter};
    use cassiopeia_common::{collection::CollectionName, input::Input};
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
    };
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    fn source() -> Input {
        Input::Local(PathBuf::from("/data/wells.gpkg"))
    }

    #[test]
    fn a_file_whose_tables_all_state_their_crs_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_undefined_crs_tables(&sink, &source(), &[]), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn one_table_of_an_undefined_crs_is_one_warning_naming_it_and_the_file() {
        let sink = RecordingReporter::new();

        let total = report_undefined_crs_tables(&sink, &source(), &[CollectionName::from("wells")]);

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::CrsAssumed));
        assert_eq!(
            reported[0].headline,
            "The table `wells` of `/data/wells.gpkg` has an `undefined` coordinate reference system, so its coordinates were taken as EPSG:4326 and kept as stored"
        );
        assert_eq!(reported[0].defining, [ContextField::Source(source())]);
    }

    #[test]
    fn several_tables_of_an_undefined_crs_are_one_warning_naming_the_first_and_counting_every_one() {
        let sink = RecordingReporter::new();

        let total = report_undefined_crs_tables(&sink, &source(), &[CollectionName::from("gauges"), CollectionName::from("wells")]);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 1);
        assert_eq!(
            reported[0].headline,
            "2 tables of `/data/wells.gpkg` have an `undefined` coordinate reference system, the first `gauges`, so their coordinates were taken as EPSG:4326 and kept as stored"
        );
        assert_eq!(reported[0].occurrences, 2);
    }
}
