use crate::stages::source_warning::report_source_warning;
use cassiopeia_common::input::Input;
use cassiopeia_diagnostic::code::ingest_code::IngestCode;
use cassiopeia_ingestor::{loss_tally::LossTally, ngsi_v2::ingest_losses::UnreadableLocation};
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::num::NonZeroU64;

/// The one-line summary: the source, how many location attributes gave no geometry, and the first of
/// them with its type, its entity and its line.
fn headline(source: &Input, first: &UnreadableLocation, total: NonZeroU64) -> String {
    match total.get() {
        1 => format!("In `{source}`, 1 location attribute gives no geometry, so it has no `geometry` member: {first}"),
        count => format!(
            "In `{source}`, {count} location attributes give no geometry, so they have no `geometry` member: {first}, and {} more",
            count.saturating_sub(1)
        ),
    }
}

/// Warns once for an NGSI-v2 snapshot whose attributes of a location type hold values that give no
/// geometry, and returns how many attributes that was.
///
/// One diagnostic per snapshot, carrying every such attribute as an occurrence. Each record keeps the
/// attribute's `type` and `value`, so a mapping still reads what the broker served, but a
/// `GeoProperty` reading its `geometry` is left out, since a `GeoProperty`'s value is a `GeoJSON`
/// geometry (ETSI GS CIM 009 v1.9.1 clause 4.7.1). The snapshot is named by its `source`.
pub(crate) fn report_unreadable_ngsi_v2_locations(sink: &dyn DiagnosticSink, source: &Input, locations: &LossTally<UnreadableLocation>) -> u64 {
    let (Some(total), Some(first)) = (NonZeroU64::new(locations.total()), locations.named().first()) else {
        return 0;
    };
    report_source_warning(sink, source, IngestCode::LocationsUnreadable, headline(source, first, total), total)
}

#[cfg(test)]
mod tests {
    use crate::{stages::unreadable_ngsi_v2_locations_report::report_unreadable_ngsi_v2_locations, test_reporter::RecordingReporter};
    use cassiopeia_common::input::Input;
    use cassiopeia_diagnostic::{
        code::{diagnostic_code::DiagnosticCode, ingest_code::IngestCode},
        context_field::ContextField,
    };
    use cassiopeia_ingestor::ngsi_v2::ingest_losses::{NgsiV2Losses, UnreadableLocation};
    use cassiopeia_json_lines::line_number::LineNumber;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_id::EntityId, location_type::LocationType};
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;

    fn source() -> Input {
        Input::Local(PathBuf::from("/data/legacy-locations.jsonl"))
    }

    /// The losses of a snapshot whose `Zone` entities, one per line from line 2, each hold a
    /// `location` of a type of `kinds` that gives no geometry.
    fn losses(kinds: &[LocationType]) -> NgsiV2Losses {
        let mut losses = NgsiV2Losses::default();
        let mut line = LineNumber::FIRST;
        for (index, &kind) in kinds.iter().enumerate() {
            line = line.next();
            losses.unreadable_location(UnreadableLocation {
                line,
                entity: EntityId::from(format!("Zone-{}", index + 11)),
                attribute: AttributeName::from("location".to_owned()),
                kind,
            });
        }
        losses
    }

    #[test]
    fn readable_locations_say_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_unreadable_ngsi_v2_locations(&sink, &source(), losses(&[]).unreadable_locations()), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn one_unreadable_location_names_its_attribute_its_type_and_its_entity() {
        let sink = RecordingReporter::new();

        let total = report_unreadable_ngsi_v2_locations(&sink, &source(), losses(&[LocationType::GeoPoint]).unreadable_locations());

        let reported = sink.diagnostics();
        assert_eq!(total, 1);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code, DiagnosticCode::Ingest(IngestCode::LocationsUnreadable));
        assert_eq!(reported[0].code.to_string(), "ingest-locations-unreadable");
        assert_eq!(
            reported[0].headline,
            "In `/data/legacy-locations.jsonl`, 1 location attribute gives no geometry, so it has no `geometry` member: the attribute `location` (`geo:point`) of the entity `Zone-11` on line 2"
        );
        assert_eq!(reported[0].occurrences, 1);
        assert_eq!(reported[0].defining, [ContextField::Source(source())]);
    }

    #[test]
    fn several_unreadable_locations_name_the_first_and_count_every_attribute() {
        let sink = RecordingReporter::new();

        let total = report_unreadable_ngsi_v2_locations(
            &sink,
            &source(),
            losses(&[LocationType::GeoPoint, LocationType::GeoLine, LocationType::GeoJson]).unreadable_locations(),
        );

        assert_eq!(total, 3);
        assert_eq!(
            sink.diagnostics()[0].headline,
            "In `/data/legacy-locations.jsonl`, 3 location attributes give no geometry, so they have no `geometry` member: the attribute `location` (`geo:point`) of the entity `Zone-11` on line 2, and 2 more"
        );
        assert_eq!(sink.diagnostics()[0].occurrences, 3);
    }
}
