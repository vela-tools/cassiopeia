use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_ingestor::netcdf::group_name::GroupName;
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::num::NonZeroU64;

/// The one-line summary: the file, how many subgroups it holds, and the first of them.
fn headline(source: &Input, first: &GroupName, total: NonZeroU64) -> String {
    match total.get() {
        1 => format!("`{source}` holds 1 subgroup, `{first}`, which is not read, so only its root group gave records"),
        count => format!("`{source}` holds {count} subgroups, the first `{first}`, which are not read, so only its root group gave records"),
    }
}

/// Warns once for a `NetCDF-4` file holding subgroups, which are not read, naming the first, and
/// returns how many subgroups that was.
///
/// One diagnostic per file, carrying every subgroup as an occurrence, whether the file is a grid or a
/// station file, since both read the root group alone.
pub(crate) fn report_unread_subgroups(sink: &dyn DiagnosticSink, source: &Input, subgroups: &[GroupName]) -> u64 {
    let (Some(total), Some(first)) = (u64::try_from(subgroups.len()).ok().and_then(NonZeroU64::new), subgroups.first()) else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::SubgroupsUnread, headline(source, first, total), total)
}

#[cfg(test)]
mod tests {
    use crate::{stages::unread_subgroups_report::report_unread_subgroups, test_reporter::RecordingReporter};
    use cassiopeia_common::input::Input;
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
    };
    use cassiopeia_ingestor::netcdf::group_name::GroupName;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    fn source() -> Input {
        Input::Local(PathBuf::from("/data/forecast.nc"))
    }

    #[test]
    fn a_file_without_subgroups_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_unread_subgroups(&sink, &source(), &[]), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn one_subgroup_is_one_warning_naming_it_and_the_file() {
        let sink = RecordingReporter::new();

        let total = report_unread_subgroups(&sink, &source(), &[GroupName::from("ensemble")]);

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::SubgroupsUnread));
        assert_eq!(reported[0].code.to_string(), "ingest-subgroups-unread");
        assert_eq!(
            reported[0].headline,
            "`/data/forecast.nc` holds 1 subgroup, `ensemble`, which is not read, so only its root group gave records"
        );
        assert_eq!(reported[0].defining, [ContextField::Source(source())]);
    }

    #[test]
    fn several_subgroups_are_one_warning_naming_the_first_and_counting_every_one() {
        let sink = RecordingReporter::new();

        let total = report_unread_subgroups(&sink, &source(), &[GroupName::from("ensemble"), GroupName::from("analysis")]);

        let reported = sink.diagnostics();
        assert_eq!(total, 2);
        assert_eq!(reported.len(), 1);
        assert_eq!(
            reported[0].headline,
            "`/data/forecast.nc` holds 2 subgroups, the first `ensemble`, which are not read, so only its root group gave records"
        );
        assert_eq!(reported[0].occurrences, 2);
    }
}
