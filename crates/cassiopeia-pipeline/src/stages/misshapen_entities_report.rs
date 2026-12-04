use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_ingestor::{loss_tally::LossTally, ngsi_v2::ingest_losses::MisshapenEntity};
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::num::NonZeroU64;

/// The one-line summary: the source, how many entity lines and members were left out, and the first
/// of them with its line.
fn headline(source: &Input, first: &MisshapenEntity, total: NonZeroU64) -> String {
    match total.get() {
        1 => format!("In `{source}`, 1 entity line or member was left out: {first}"),
        count => format!(
            "In `{source}`, {count} entity lines or members were left out: {first}, and {} more",
            count.saturating_sub(1)
        ),
    }
}

/// Warns once for an NGSI-v2 snapshot whose entity lines lack a text `id` or `type`, or whose
/// entities have members that are no attribute, and returns how many lines and members that was.
///
/// One diagnostic per snapshot, carrying every such line and member as an occurrence, since both
/// are a broker's entity that a record cannot hold as served. The snapshot is named by its `source`.
pub(crate) fn report_misshapen_entities(sink: &dyn DiagnosticSink, source: &Input, misshapen: &LossTally<MisshapenEntity>) -> u64 {
    let (Some(total), Some(first)) = (NonZeroU64::new(misshapen.total()), misshapen.named().first()) else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::EntitiesMisshapen, headline(source, first, total), total)
}

#[cfg(test)]
mod tests {
    use crate::{stages::misshapen_entities_report::report_misshapen_entities, test_reporter::RecordingReporter};
    use cassiopeia_common::input::Input;
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
    };
    use cassiopeia_ingestor::ngsi_v2::ingest_losses::{MisshapenEntity, NgsiV2Losses};
    use cassiopeia_json_lines::line_number::LineNumber;
    use cassiopeia_ngsi_v2::attribute_name::AttributeName;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    fn source() -> Input {
        Input::Local(PathBuf::from("/data/madrid-air-current.jsonl"))
    }

    #[test]
    fn a_snapshot_without_misshapen_entities_says_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_misshapen_entities(&sink, &source(), NgsiV2Losses::default().misshapen_entities()), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn misshapen_entity_lines_are_one_warning_naming_the_first_line() {
        let sink = RecordingReporter::new();
        let mut losses = NgsiV2Losses::default();
        let mut line = LineNumber::FIRST;
        for _ in 0..3 {
            line = line.next();
            losses.misshapen_entity(MisshapenEntity::Unidentified { line });
        }

        let total = report_misshapen_entities(&sink, &source(), losses.misshapen_entities());

        let reported = sink.diagnostics();
        assert_eq!(total, 3);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::EntitiesMisshapen));
        assert_eq!(reported[0].code.to_string(), "ingest-entities-misshapen");
        assert_eq!(
            reported[0].headline,
            "In `/data/madrid-air-current.jsonl`, 3 entity lines or members were left out: the entity on line 2 lacks an `id` or a `type` that is text, so it gives no record, and 2 more"
        );
        assert_eq!(reported[0].occurrences, 3);
        assert_eq!(reported[0].defining, [ContextField::Source(source())]);
    }

    #[test]
    fn one_member_that_is_no_attribute_is_named() {
        let sink = RecordingReporter::new();
        let mut losses = NgsiV2Losses::default();
        losses.misshapen_entity(MisshapenEntity::NoAttribute {
            line: LineNumber::FIRST.next(),
            member: AttributeName::from("x".to_owned()),
        });

        report_misshapen_entities(&sink, &source(), losses.misshapen_entities());

        assert_eq!(
            sink.diagnostics()[0].headline,
            "In `/data/madrid-air-current.jsonl`, 1 entity line or member was left out: the member `x` of the entity on line 2 is no object with a text `type`, so it is no attribute"
        );
    }
}
