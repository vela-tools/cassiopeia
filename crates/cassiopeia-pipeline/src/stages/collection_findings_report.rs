use crate::stages::{
    cursor_selection_changed_report::report_cursor_selection_changed,
    empty_ranges_report::report_empty_ranges,
    entities_undated_report::report_entities_undated,
    limits_reached_report::report_limits_reached,
    missing_datastreams_report::report_missing_datastreams,
    service_paths_unreported_report::report_service_paths_unreported,
    unread_multi_datastreams_report::report_unread_multi_datastreams,
    unserved_features_of_interest_report::report_unserved_features_of_interest,
};
use cassiopeia_collector::{
    collection_findings::CollectionFindings,
    ngsi_v2::collection_findings::NgsiV2Findings,
    sensorthings::collection_findings::SensorThingsFindings,
};
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::slice;

/// Reports what the collector that ran found and did not fail on, one warning per finding, and
/// returns how many warnings that was.
pub(crate) fn report_collection_findings(sink: &dyn DiagnosticSink, findings: &CollectionFindings) -> u64 {
    match findings {
        CollectionFindings::Files => 0,
        CollectionFindings::SensorThings(findings) => report_sensorthings_findings(sink, findings),
        CollectionFindings::NgsiV2(findings) => report_ngsi_v2_findings(sink, findings),
    }
}

/// Reports what a read of a SensorThings server found, always in the same order: the collection
/// limits that stopped it, its empty ranges, the data streams its cursor keeps a position for that
/// are no longer listed, the `MultiDatastreams` it left unread, and the Observations served without
/// the `FeatureOfInterest` it asked for.
fn report_sensorthings_findings(sink: &dyn DiagnosticSink, findings: &SensorThingsFindings) -> u64 {
    report_limits_reached(sink, findings.limits_reached())
        + report_empty_ranges(sink, findings.empty_ranges())
        + report_missing_datastreams(sink, findings.missing_datastreams())
        + report_unread_multi_datastreams(sink, findings.unread_multi_datastreams())
        + report_unserved_features_of_interest(sink, findings.unserved_features_of_interest())
}

/// Reports what a read of an NGSI-v2 broker found, always in the same order: the collection limit
/// that stopped it, the selection that differs from the one its cursor recorded, the entities it
/// wrote without a time it can seek from, then those it wrote without their service path.
fn report_ngsi_v2_findings(sink: &dyn DiagnosticSink, findings: &NgsiV2Findings) -> u64 {
    report_limits_reached(sink, findings.limit_reached().map_or(&[], slice::from_ref))
        + report_cursor_selection_changed(sink, findings.cursor_selection_changed())
        + report_entities_undated(sink, findings.entities_undated())
        + report_service_paths_unreported(sink, findings.service_paths_unreported())
}

#[cfg(test)]
mod tests {
    use crate::{
        stages::{collection_findings_report::report_collection_findings, missing_datastreams_report::tests::missing},
        test_reporter::RecordingReporter,
    };
    use cassiopeia_collector::{
        collection_findings::CollectionFindings,
        limit_reached::LimitReached,
        ngsi_v2::{
            collection_findings::NgsiV2Findings,
            cursor_selection_changed::CursorSelectionChanged,
            entities_undated::EntitiesUndated,
            service_paths_unreported::{ServicePathsUnreported, UnreportedCause},
        },
        sensorthings::{
            collection_findings::SensorThingsFindings,
            features_of_interest_unserved::{FeaturesOfInterestUnserved, UnservedObservation},
            multi_datastreams_unread::MultiDatastreamsUnread,
            range_empty::RangeEmpty,
        },
    };
    use cassiopeia_common::masked_url::MaskedUrl;
    use cassiopeia_diagnostic::code::{collect_code::CollectCode, diagnostic_code::DiagnosticCode};
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, request::seek_key::SeekKey, settings::entity_limit::EntityLimit};
    use cassiopeia_paged_read::page_limit::PageLimit;
    use cassiopeia_sensorthings::{
        entity_id::EntityId,
        observation_name::ObservationName,
        read_window::ReadWindow,
        service_root::ServiceRoot,
        stream_id::StreamId,
    };
    use chrono::{DateTime, Utc};
    use pretty_assertions::assert_eq;
    use std::num::NonZeroU64;
    use url::Url;

    fn root() -> ServiceRoot {
        ServiceRoot::try_from(Url::parse("https://h.example/v1.1").unwrap()).unwrap()
    }

    fn instant(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    }

    #[test]
    fn a_collection_of_files_reports_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_collection_findings(&sink, &CollectionFindings::Files), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn an_ngsi_v2_read_reports_its_limit_its_changed_selection_its_undated_entities_then_its_unreported_paths() {
        let sink = RecordingReporter::new();
        let broker = ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap();
        let findings = NgsiV2Findings::builder()
            .limit_reached(LimitReached::after_entity(
                MaskedUrl::plain(broker.url().clone()),
                EntityLimit::try_from(3).unwrap(),
            ))
            .cursor_selection_changed(CursorSelectionChanged::new(broker.clone(), "madrid-air".parse().unwrap()))
            .entities_undated(EntitiesUndated::new(broker.clone(), SeekKey::DateModified, None, NonZeroU64::MIN))
            .service_paths_unreported(ServicePathsUnreported::new(broker, UnreportedCause::NotServed(NonZeroU64::MIN)))
            .build();

        let total = report_collection_findings(&sink, &CollectionFindings::NgsiV2(Box::new(findings)));

        let codes: Vec<DiagnosticCode> = sink.diagnostics().iter().map(|diagnostic| diagnostic.code).collect();
        assert_eq!(total, 4);
        assert_eq!(
            codes,
            [
                DiagnosticCode::Collect(CollectCode::LimitReached),
                DiagnosticCode::Collect(CollectCode::CursorSelectionChanged),
                DiagnosticCode::Collect(CollectCode::EntitiesUndated),
                DiagnosticCode::Collect(CollectCode::ServicePathsUnreported),
            ]
        );
    }

    #[test]
    fn an_ngsi_v2_read_that_found_nothing_reports_nothing() {
        let sink = RecordingReporter::new();

        assert_eq!(report_collection_findings(&sink, &CollectionFindings::NgsiV2(Box::default())), 0);
        assert!(sink.diagnostics().is_empty());
    }

    #[test]
    fn a_sensorthings_read_reports_its_findings_in_a_fixed_order_whatever_order_it_found_them_in() {
        let sink = RecordingReporter::new();
        let mut findings = SensorThingsFindings::default();
        findings.features_of_interest_unserved(FeaturesOfInterestUnserved::new(
            root(),
            UnservedObservation {
                observation: ObservationName::Id(EntityId::Integer(70)),
                datastream: StreamId::Datastream(EntityId::Integer(7)),
            },
            NonZeroU64::MIN,
        ));
        findings.multi_datastreams_unread(MultiDatastreamsUnread::new(root()));
        findings.datastreams_missing(missing(&[5]));
        let empty = ReadWindow::new(instant("2026-11-13T00:00:00Z"), instant("2026-11-12T10:00:00Z")).unwrap_err();
        findings.range_empty(RangeEmpty::new(root(), empty));
        findings.limit_reached(LimitReached::at_next_link(
            MaskedUrl::plain(Url::parse("https://h.example/v1.1").unwrap()),
            PageLimit::try_from(2).unwrap(),
            Url::parse("https://h.example/v1.1/Datastreams?$skip=2000").unwrap(),
        ));

        let total = report_collection_findings(&sink, &CollectionFindings::SensorThings(findings));

        let codes: Vec<DiagnosticCode> = sink.diagnostics().iter().map(|diagnostic| diagnostic.code).collect();
        assert_eq!(total, 5);
        assert_eq!(
            codes,
            [
                DiagnosticCode::Collect(CollectCode::LimitReached),
                DiagnosticCode::Collect(CollectCode::RangeEmpty),
                DiagnosticCode::Collect(CollectCode::DatastreamsMissing),
                DiagnosticCode::Collect(CollectCode::MultiDatastreamsUnread),
                DiagnosticCode::Collect(CollectCode::FeaturesOfInterestUnserved),
            ]
        );
    }
}
