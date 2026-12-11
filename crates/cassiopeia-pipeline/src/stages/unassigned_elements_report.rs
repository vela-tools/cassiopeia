use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_ingestor::netcdf::ingest_losses::UnassignedElements;
use cassiopeia_reporter::reporter::DiagnosticSink;

/// The one-line summary: the file, how many elements belong to no station, and the count variable
/// whose runs they follow.
fn headline(source: &Input, unassigned: &UnassignedElements) -> String {
    let UnassignedElements { counts, count } = unassigned;
    match count.get() {
        1 => format!("1 element of `{source}` follows the last station's run that `{counts}` counts, so it belongs to no station and gave no record"),
        count => {
            format!("{count} elements of `{source}` follow the last station's run that `{counts}` counts, so they belong to no station and gave no records")
        }
    }
}

/// Warns once for a `NetCDF` contiguous ragged array with elements past the last station's run, and
/// returns how many elements that was.
///
/// One diagnostic per file, carrying every such element as an occurrence: the elements share one
/// cause, counts that add up to fewer elements than the sample dimension holds.
pub(crate) fn report_unassigned_elements(sink: &dyn DiagnosticSink, source: &Input, unassigned: Option<&UnassignedElements>) -> u64 {
    let Some(unassigned) = unassigned else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::ElementsUnassigned, headline(source, unassigned), unassigned.count)
}

#[cfg(test)]
mod tests {
    use crate::{stages::unassigned_elements_report::report_unassigned_elements, test_reporter::RecordingReporter};
    use cassiopeia_common::input::Input;
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
    };
    use cassiopeia_ingestor::netcdf::{ingest_losses::UnassignedElements, variable_name::VariableName};
    use pretty_assertions::assert_eq;
    use std::{num::NonZeroU64, path::PathBuf};

    fn source() -> Input {
        Input::Local(PathBuf::from("/data/stations.nc"))
    }

    fn unassigned(count: u64) -> UnassignedElements {
        UnassignedElements {
            counts: VariableName::from("row_size"),
            count: NonZeroU64::new(count).unwrap(),
        }
    }

    #[test]
    fn a_file_whose_elements_all_belong_to_a_station_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_unassigned_elements(&sink, &source(), None), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn one_unassigned_element_is_one_warning_naming_the_file_and_the_count_variable() {
        let sink = RecordingReporter::new();

        let total = report_unassigned_elements(&sink, &source(), Some(&unassigned(1)));

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::ElementsUnassigned));
        assert_eq!(reported[0].code.to_string(), "ingest-elements-unassigned");
        assert_eq!(
            reported[0].headline,
            "1 element of `/data/stations.nc` follows the last station's run that `row_size` counts, so it belongs to no station and gave no record"
        );
        assert_eq!(reported[0].defining, [ContextField::Source(source())]);
    }

    #[test]
    fn many_unassigned_elements_are_one_warning_counting_every_one() {
        let sink = RecordingReporter::new();

        let total = report_unassigned_elements(&sink, &source(), Some(&unassigned(120)));

        let reported = sink.diagnostics();
        assert_eq!(total, 120);
        assert_eq!(reported.len(), 1);
        assert_eq!(
            reported[0].headline,
            "120 elements of `/data/stations.nc` follow the last station's run that `row_size` counts, so they belong to no station and gave no records"
        );
        assert_eq!(reported[0].occurrences, 120);
    }
}
