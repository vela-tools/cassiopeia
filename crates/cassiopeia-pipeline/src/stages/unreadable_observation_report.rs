use crate::stages::{batch_sink_report::report_sink, unreadable_timestamp_report::unreadable_timestamp_diagnostic};
use cassiopeia_ir::{entity_site::EntitySite, sited_ref::SitedRef};
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use cassiopeia_reporter::reporter::DiagnosticSink;
use cassiopeia_resolver::unreadable_observations::UnreadableObservations;
use cassiopeia_unreadable_timestamps::{timestamp_loss::TimestampLoss, unreadable_timestamps::UnreadableTimestamps};

/// Names the unreadable `observedAt` text of the records a current-state store discarded, and
/// returns how many losses that is.
///
/// A discarded record never reaches the extractor or the transformer, which report the same text
/// when its record is the one kept. Each `observedAt` that reads the text is named here as the
/// qualifier loss the record would have cost its attribute had it been kept, whatever
/// transformation it declares, so unreadable text reads the same in a report whichever record of
/// an entity won its ranking, under the same code and on the same line.
pub(crate) fn report_unreadable_observations(sink: &dyn DiagnosticSink, unreadable: UnreadableObservations) -> u64 {
    if unreadable.is_empty() {
        return 0;
    }

    let timestamps = UnreadableTimestamps::new();
    for entry in unreadable.into_entries() {
        // The discarded records are tallied across every entity of the template, so the attribute
        // is named beneath the template's label alone, without the item of any one entity.
        let site = EntitySite::of_template(entry.mapping());
        for attribute in entry.attributes() {
            // The path owns the attribute's name, which the entry keeps.
            let path = AttributePath::top_level(attribute.clone());
            timestamps.record_occurrences(
                TimestampLoss::ObservedAt,
                SitedRef::new(site.as_ref(), &path),
                entry.example.as_str(),
                entry.records,
            );
        }
    }
    report_sink(sink, timestamps, unreadable_timestamp_diagnostic)
}

#[cfg(test)]
mod tests {
    use crate::{stages::unreadable_observation_report::report_unreadable_observations, test_reporter::RecordingReporter};
    use cassiopeia_diagnostic::code::{diagnostic_code::DiagnosticCode, transform_code::TransformCode};
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        observed_at::ObservedAt,
        observed_template::ObservedTemplateIndex,
        template::runner::TemplateRunner,
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_mapping_v5::read::compile as compile_v5;
    use cassiopeia_resolver::{entity_store::discarded_timestamps::UnreadableDiscards, mapping_id::MappingId, unreadable_observations::UnreadableObservations};
    use pretty_assertions::assert_eq;
    use std::{num::NonZeroU64, path::Path, sync::Arc};

    /// A mapping whose `reading` reads its `observedAt` from `time` as a date-time and whose `status`
    /// reads it from `time` as written.
    const SENSOR: &str = r#"{
        version: "v4",
        dataModel: "Sensor",
        identity: { entityName: "{{ code }}" },
        attributes: {
            reading: { source: "{{ reading }}", properties: { observedAt: { source: "{{ time }}", transformation: "datetime" } } },
            status: { source: "{{ status }}", properties: { observedAt: { source: "{{ time }}" } } },
        },
    }"#;

    /// A mapping format v5 entity template labelled `forecast`, whose `temperature` reads its
    /// `observedAt` from `time`.
    const FORECAST: &str = r#"{
        version: "v5",
        entities: {
            forecast: {
                id: "urn:ngsi-ld:Forecast:{{ code }}",
                type: "Forecast",
                temperature: { type: "Property", value: "{{ t }}", observedAt: "{{ time }}" },
            },
        },
    }"#;

    fn sensor() -> Arc<CompiledEntityTemplate> {
        Arc::clone(
            compile(SENSOR, Path::new("sensor.json5"), &mut TemplateRunner::new())
                .unwrap()
                .0
                .entities()
                .last()
                .unwrap(),
        )
    }

    fn forecast() -> Arc<CompiledEntityTemplate> {
        Arc::clone(
            &compile_v5(FORECAST, Path::new("forecast.json5"), &mut TemplateRunner::new())
                .unwrap()
                .0
                .entities()[0],
        )
    }

    /// What `mapping` cost when a store released `records` of its records for the text `soon`.
    fn unreadable_of(mapping: &Arc<CompiledEntityTemplate>, records: u64) -> UnreadableObservations {
        let mut unreadable = UnreadableObservations::new();
        unreadable.record(
            MappingId::new(1),
            mapping,
            &UnreadableDiscards {
                template: ObservedTemplateIndex::new(0),
                example: ObservedAt::new("soon"),
                records: NonZeroU64::new(records).unwrap(),
            },
        );
        unreadable
    }

    #[test]
    fn nothing_discarded_reports_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_unreadable_observations(&sink, UnreadableObservations::new()), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn each_attribute_whose_observed_at_reads_the_text_is_named_with_the_qualifier_a_kept_record_would_have_cost_it() {
        let sink = RecordingReporter::new();

        let total = report_unreadable_observations(&sink, unreadable_of(&sensor(), 3));

        let reported = sink.diagnostics();
        assert_eq!(total, 6);
        assert_eq!(reported.len(), 2);
        assert_eq!(reported[0].code, DiagnosticCode::Transform(TransformCode::ObservedAtUnreadable));
        assert_eq!(
            reported[0].headline,
            "Attribute `reading` emitted without `observedAt`: `soon` is not a date-time in any spelling Cassiopeia reads"
        );
        assert_eq!(reported[0].occurrences, 3);
        assert_eq!(reported[1].code, DiagnosticCode::Transform(TransformCode::ObservedAtUnreadable));
        assert_eq!(
            reported[1].headline,
            "Attribute `status` emitted without `observedAt`: `soon` is not a date-time in any spelling Cassiopeia reads"
        );
        assert_eq!(reported[1].occurrences, 3);
    }

    #[test]
    fn a_v5_attribute_is_named_beneath_the_label_of_its_entity_template_as_a_kept_record_names_it() {
        let sink = RecordingReporter::new();

        report_unreadable_observations(&sink, unreadable_of(&forecast(), 2));

        let reported = sink.diagnostics();
        assert_eq!(reported.len(), 1);
        assert_eq!(
            reported[0].headline,
            "Attribute `forecast.temperature` emitted without `observedAt`: `soon` is not a date-time in any spelling Cassiopeia reads"
        );
        assert_eq!(reported[0].occurrences, 2);
    }
}
