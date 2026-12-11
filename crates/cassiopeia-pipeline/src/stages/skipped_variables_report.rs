use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_ingestor::netcdf::skipped_variables::{SkippedVariable, SkippedVariableLog};
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::num::NonZeroU64;

/// The one-line summary: the file, how many variables were skipped, and the first with its reason.
///
/// The first variable rides on the headline because the concise form shows nothing else, and its name
/// and reason are what let a reader find it in the file and see why it was left out.
fn headline(source: &Input, first: &SkippedVariable, total: NonZeroU64) -> String {
    match total.get() {
        1 => format!("1 variable of `{source}` was skipped, so the records do not carry it: {first}"),
        count => format!(
            "{count} variables of `{source}` were skipped, so the records do not carry them: {first}, and {} more",
            count.saturating_sub(1)
        ),
    }
}

/// Warns once for a `NetCDF` file whose records do not carry some of its variables, naming the first
/// with its reason, and returns how many variables that was.
///
/// One diagnostic per file, carrying every skipped variable as an occurrence, so a curvilinear model
/// output that skips dozens of variables is one warning and its variables are still counted.
pub(crate) fn report_skipped_variables(sink: &dyn DiagnosticSink, source: &Input, skipped: &SkippedVariableLog) -> u64 {
    let variables = skipped.variables();
    let (Some(total), Some(first)) = (u64::try_from(variables.len()).ok().and_then(NonZeroU64::new), variables.first()) else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::VariablesSkipped, headline(source, first, total), total)
}

#[cfg(test)]
mod tests {
    use crate::{stages::skipped_variables_report::report_skipped_variables, test_reporter::RecordingReporter};
    use cassiopeia_common::input::Input;
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
        diagnostic::Diagnostic,
        reason_tally::ReasonTally,
    };
    use cassiopeia_ingestor::netcdf::{
        dimension_name::DimensionName,
        skipped_variables::{SkipReason, SkippedVariable, SkippedVariableLog},
        variable_name::VariableName,
    };
    use cassiopeia_reporter::reporter::DiagnosticSink;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    fn source() -> Input {
        Input::Local(PathBuf::from("/data/mix.nc"))
    }

    fn log(variables: &[&str]) -> SkippedVariableLog {
        let mut log = SkippedVariableLog::default();
        for variable in variables {
            log.record(SkippedVariable {
                variable: VariableName::from(*variable),
                reason: SkipReason::MissingCoordinate(DimensionName::from("nj")),
            });
        }
        log
    }

    /// A sink that folds what it is sent into the run summary's reason table, as the deduplicating
    /// middleware does.
    struct SummarySink(ReasonTally);

    impl DiagnosticSink for SummarySink {
        fn report(&self, diagnostic: &Diagnostic) {
            let _ = self.0.record(diagnostic);
        }
    }

    #[test]
    fn a_file_whose_variables_are_all_read_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_skipped_variables(&sink, &source(), &log(&[])), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn one_skipped_variable_is_one_warning_naming_it_the_file_and_the_reason() {
        let sink = RecordingReporter::new();

        let total = report_skipped_variables(&sink, &source(), &log(&["sst"]));

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::VariablesSkipped));
        assert_eq!(reported[0].code.to_string(), "ingest-variables-skipped");
        assert_eq!(
            reported[0].headline,
            "1 variable of `/data/mix.nc` was skipped, so the records do not carry it: `sst`, as its dimension `nj` has no coordinate variable"
        );
        assert_eq!(reported[0].occurrences, 1);
        assert_eq!(reported[0].defining, [ContextField::Source(source())]);
    }

    #[test]
    fn several_skipped_variables_are_one_warning_naming_the_first_and_counting_every_one() {
        let sink = RecordingReporter::new();

        let total = report_skipped_variables(&sink, &source(), &log(&["nav_lat", "nav_lon", "sst"]));

        let reported = sink.diagnostics();
        assert_eq!(total, 3);
        assert_eq!(reported.len(), 1);
        assert_eq!(
            reported[0].headline,
            "3 variables of `/data/mix.nc` were skipped, so the records do not carry them: `nav_lat`, as its dimension `nj` has no coordinate variable, and 2 more"
        );
        assert_eq!(reported[0].occurrences, 3);
    }

    #[test]
    fn the_run_summary_counts_two_skipped_variables_under_one_code_with_the_first_as_its_example() {
        let sink = SummarySink(ReasonTally::new());

        report_skipped_variables(&sink, &source(), &log(&["nav_lat", "sst"]));

        let reasons = sink.0.drain();
        assert_eq!(reasons.len(), 1);
        assert_eq!(reasons[0].code(), DiagnosticCode::Ingest(IngestCode::VariablesSkipped));
        assert_eq!(reasons[0].count(), 2);
        assert_eq!(
            reasons[0].example(),
            "2 variables of `/data/mix.nc` were skipped, so the records do not carry them: `nav_lat`, as its dimension `nj` has no coordinate variable, and 1 more"
        );
    }
}
