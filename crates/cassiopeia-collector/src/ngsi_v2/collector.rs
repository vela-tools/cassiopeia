use crate::{
    collection_end::CollectionEnd,
    collection_findings::CollectionFindings,
    collector::Collector,
    downloader::Downloader,
    error::CollectorError,
    ngsi_v2::{collection_findings::NgsiV2Findings, seek_traversal::read_current},
    scratch_files::ScratchFiles,
    snapshot_failure::{unstartable, unwritable},
    stop_check::StopCheck,
};
use cassiopeia_common::{channel::ChannelSender, cycle_start::CycleStart, format::DataFormat, masked_url::MaskedUrl, signal::Signal};
use cassiopeia_encoding_detection::encoding_hint::EncodingHint;
use cassiopeia_ir::payload::{CollectedPayload, FilePayload};
use cassiopeia_ngsi_v2::{broker::NgsiV2Broker, selection::read_selection::Selection, snapshot::writer::SnapshotWriter};
use std::{fs::File, io::BufWriter, path::Path, sync::atomic::AtomicBool};

/// Collects one cycle of an NGSI-v2 broker into a snapshot file and hands the snapshot on as a
/// downloaded `ngsi-v2` file, whose source is the API root.
///
/// From there the snapshot is profiled and ingested as a local one would be, so a read of a broker
/// and a replay of its snapshot give the same records.
///
/// The snapshot is written to the collector's scratch file. A read that fails or is stopped leaves
/// what it wrote there, for the attempt to remove with the rest of its scratch folder.
pub struct NgsiV2Collector {
    /// The broker and how it is read.
    broker: NgsiV2Broker,
    /// What the read asks the broker for.
    selection: Selection,
    /// The instant the cycle started, which the snapshot records as its collection time.
    cycle_start: CycleStart,
    /// The downloader every page is fetched through, with the input's headers.
    downloader: Downloader,
    /// The process-wide shutdown flag, set while the run is being stopped.
    shutdown: &'static AtomicBool,
}

impl NgsiV2Collector {
    /// A collector of what `selection` asks for of `broker` for the cycle that started at
    /// `cycle_start`, fetching through `downloader` and stopping once `shutdown` is set.
    #[must_use]
    pub const fn new(
        broker: NgsiV2Broker,
        selection: Selection,
        cycle_start: CycleStart,
        downloader: Downloader,
        shutdown: &'static AtomicBool,
    ) -> NgsiV2Collector {
        NgsiV2Collector {
            broker,
            selection,
            cycle_start,
            downloader,
            shutdown,
        }
    }
}

impl Collector for NgsiV2Collector {
    fn collect(
        self: Box<Self>,
        scratch: ScratchFiles,
        sender: ChannelSender<Signal<CollectedPayload, CollectorError>>,
    ) -> Result<CollectionEnd, CollectorError> {
        let NgsiV2Collector {
            broker,
            selection,
            cycle_start,
            downloader,
            shutdown,
        } = *self;
        let path = scratch.only(DataFormat::NgsiV2.extension());

        let findings = match write_snapshot(&broker, &selection, cycle_start, downloader, shutdown, &path) {
            Ok(findings) => findings,
            Err(error) => return CollectionEnd::unwound_by(error),
        };

        let source = MaskedUrl::plain(broker.into_root().into());
        let payload = FilePayload::downloaded(path, source, Some(DataFormat::NgsiV2), EncodingHint::NONE);
        sender
            .send(Signal::Data(CollectedPayload::File(payload)))
            .map_err(|_| CollectorError::ChannelClosed)?;
        Ok(CollectionEnd::Collected(CollectionFindings::NgsiV2(Box::new(findings))))
    }
}

/// Reads one cycle of what `selection` asks for of `broker` into a snapshot at `path`, recording
/// `cycle_start` as its collection time, and returns what the read found that the cycle carries on
/// past.
fn write_snapshot(
    broker: &NgsiV2Broker,
    selection: &Selection,
    cycle_start: CycleStart,
    downloader: Downloader,
    shutdown: &'static AtomicBool,
    path: &Path,
) -> Result<NgsiV2Findings, CollectorError> {
    let header = broker.snapshot_header(cycle_start.instant());
    // The stop check names the root, while the broker keeps its own. An API root reads no secret from
    // the environment.
    let stop = StopCheck::new(MaskedUrl::plain(broker.root().url().clone()), shutdown);
    let file = File::create(path).map_err(unwritable(path))?;
    let snapshot = SnapshotWriter::start(BufWriter::new(file), &header).map_err(unstartable(path))?;
    read_current(broker, selection, downloader, &stop, snapshot, path)
}

#[cfg(test)]
mod tests {
    use crate::{
        collection_end::CollectionEnd,
        collector::Collector,
        error::CollectorError,
        ngsi_v2::test_collection::{
            MockBroker,
            collect,
            collector,
            created_at,
            entities_request,
            madrid_air,
            plain_collector,
            routing_collector,
            selected_request,
            undated,
            with_users_date_created,
            without_service_path,
        },
        scratch_files::ScratchFiles,
        test_collection::{RUNNING, collect_to_end, rendered, snapshot_lines},
    };
    use cassiopeia_common::{
        channel::{ChannelPolicy, channel},
        format::DataFormat,
        input::Input,
        request_header::{RequestHeader, RequestHeaders},
    };
    use cassiopeia_ir::payload::FilePayload;
    use cassiopeia_ngsi_v2::paging::entity_page::PageDefect;
    use mockito::Matcher;
    use pretty_assertions::assert_eq;
    use serde_json::Value;
    use std::{
        fs,
        sync::atomic::{AtomicBool, Ordering},
    };
    use tempfile::TempDir;

    const T0: &str = "2026-11-02T08:00:00.000Z";
    const T1: &str = "2026-11-02T08:00:01.000Z";
    const T2: &str = "2026-11-02T08:00:02.000Z";
    const T3: &str = "2026-11-02T08:00:03.000Z";
    const T5: &str = "2026-11-02T08:00:05.000Z";
    /// When E5 was created.
    const E5_CREATED: &str = "2026-12-02T09:00:00.000Z";

    /// The entities of the one snapshot `payloads` holds, after its header, each as served.
    fn written(payloads: Vec<FilePayload>) -> Vec<Value> {
        snapshot_lines(payloads).into_iter().skip(1).map(|mut line| line["entity"].take()).collect()
    }

    /// The ids of `entities`, in order.
    fn ids(entities: &[Value]) -> Vec<&str> {
        entities.iter().filter_map(|entity| entity["id"].as_str()).collect()
    }

    /// Serves E1 to E5 in five requests of two entities each, every request seeking from the last
    /// creation time of the page before it.
    fn serve_five_seeks(broker: &mut MockBroker) {
        let [e1, e2, e3, e4, e5] = madrid_air();
        broker.serves(&entities_request(None, 0, 2), &[e1, e2.clone()]);
        broker.serves(&entities_request(Some(T1), 0, 2), &[e2, e3.clone()]);
        broker.serves(&entities_request(Some(T2), 0, 2), &[e3, e4.clone()]);
        broker.serves(&entities_request(Some(T3), 0, 2), &[e4, e5.clone()]);
        broker.serves(&entities_request(Some(E5_CREATED), 0, 2), &[e5]);
    }

    /// Serves E1 and E2 in two requests of a read whose selection leads the query with `leading` and
    /// starts its `q` with `expression`, the second seeking from E2's creation time, and returns the
    /// requests, in order.
    fn serve_two_pages(broker: &mut MockBroker, leading: &str, expression: Option<&str>) -> Vec<String> {
        let [e1, e2, ..] = madrid_air();
        let first = selected_request(leading, expression, None, 0, 2);
        let second = selected_request(leading, expression, Some(T1), 0, 2);
        broker.serves(&first, &[e1, e2.clone()]);
        broker.serves(&second, &[e2]);
        vec![first, second]
    }

    /// The requests of [`serve_five_seeks`], in order.
    fn five_seeks() -> Vec<String> {
        vec![
            entities_request(None, 0, 2),
            entities_request(Some(T1), 0, 2),
            entities_request(Some(T2), 0, 2),
            entities_request(Some(T3), 0, 2),
            entities_request(Some(E5_CREATED), 0, 2),
        ]
    }

    #[test]
    fn a_page_of_a_thousand_reads_every_entity_in_one_request() {
        let mut broker = MockBroker::new();
        broker.serves(&entities_request(None, 0, 1000), &madrid_air());

        let (result, payloads, _scratch) = collect(plain_collector(&broker, "{}"));

        result.unwrap();
        assert_eq!(broker.requests(), [entities_request(None, 0, 1000)]);
        assert_eq!(written(payloads), madrid_air());
    }

    #[test]
    fn each_request_seeks_from_the_last_creation_time_of_the_page_before() {
        let mut broker = MockBroker::new();
        serve_five_seeks(&mut broker);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        let findings = result.unwrap();
        assert_eq!(broker.requests(), five_seeks());
        assert_eq!(written(payloads), madrid_air());
        assert_eq!(findings.entities_undated(), None);
        assert_eq!(findings.service_paths_unreported(), None);
    }

    #[test]
    fn an_entity_deleted_behind_the_read_skips_no_other() {
        let mut broker = MockBroker::new();
        let [e1, e2, e3, e4, e5] = madrid_air();
        broker.serves(&entities_request(None, 0, 2), &[e1, e2]);
        broker.serves(&entities_request(Some(T1), 0, 2), &[e3, e4.clone()]);
        broker.serves(&entities_request(Some(T3), 0, 2), &[e4, e5.clone()]);
        broker.serves(&entities_request(Some(E5_CREATED), 0, 2), &[e5]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        result.unwrap();
        assert_eq!(written(payloads), madrid_air());
    }

    #[test]
    fn an_entity_created_during_the_read_is_read() {
        let mut broker = MockBroker::new();
        let [e1, e2, e3, e4, e5] = madrid_air();
        let e6 = created_at("E6", "2026-12-02T10:00:30.000Z");
        broker.serves(&entities_request(None, 0, 2), &[e1, e2.clone()]);
        broker.serves(&entities_request(Some(T1), 0, 2), &[e2, e3.clone()]);
        broker.serves(&entities_request(Some(T2), 0, 2), &[e3, e4.clone()]);
        broker.serves(&entities_request(Some(T3), 0, 2), &[e4, e5.clone()]);
        broker.serves(&entities_request(Some(E5_CREATED), 0, 2), &[e5, e6.clone()]);
        broker.serves(&entities_request(Some("2026-12-02T10:00:30.000Z"), 0, 2), &[e6]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        result.unwrap();
        assert_eq!(
            broker.requests(),
            [
                entities_request(None, 0, 2),
                entities_request(Some(T1), 0, 2),
                entities_request(Some(T2), 0, 2),
                entities_request(Some(T3), 0, 2),
                entities_request(Some(E5_CREATED), 0, 2),
                entities_request(Some("2026-12-02T10:00:30.000Z"), 0, 2),
            ]
        );
        assert_eq!(
            ids(&written(payloads)),
            [
                "Madrid-28079004",
                "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
                "d-17",
                "urn:ngsi-ld:Device:d-18",
                "alert-7",
                "E6"
            ]
        );
    }

    #[test]
    fn entities_of_one_instant_beyond_a_page_are_read_by_offset_once_each() {
        let mut broker = MockBroker::new();
        let [first, second, third, fourth] = ["A", "B", "C", "D"].map(|id| created_at(id, T0));
        let later = created_at("X", T5);
        broker.serves(&entities_request(None, 0, 2), &[first.clone(), second.clone()]);
        broker.serves(&entities_request(Some(T0), 0, 2), &[first, second]);
        broker.serves(&entities_request(Some(T0), 2, 2), &[third, fourth]);
        broker.serves(&entities_request(Some(T0), 4, 2), &[later]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        result.unwrap();
        assert_eq!(
            broker.requests(),
            [
                entities_request(None, 0, 2),
                entities_request(Some(T0), 0, 2),
                entities_request(Some(T0), 2, 2),
                entities_request(Some(T0), 4, 2),
            ]
        );
        assert_eq!(ids(&written(payloads)), ["A", "B", "C", "D", "X"]);
    }

    #[test]
    fn a_users_date_created_is_never_sought_from() {
        let mut broker = MockBroker::new();
        let [e1, e2, e3, e4, e5] = madrid_air();
        let e2 = with_users_date_created(e2, "2050-01-01T00:00:00.000Z");
        broker.serves(&entities_request(None, 0, 2), &[e1.clone(), e2.clone()]);
        broker.serves(&entities_request(Some(T0), 0, 2), &[e1, e2]);
        broker.serves(&entities_request(Some(T0), 2, 2), &[e3, e4.clone()]);
        broker.serves(&entities_request(Some(T3), 0, 2), &[e4, e5.clone()]);
        broker.serves(&entities_request(Some(E5_CREATED), 0, 2), &[e5]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        let findings = result.unwrap();
        assert_eq!(
            broker.requests(),
            [
                entities_request(None, 0, 2),
                entities_request(Some(T0), 0, 2),
                entities_request(Some(T0), 2, 2),
                entities_request(Some(T3), 0, 2),
                entities_request(Some(E5_CREATED), 0, 2),
            ]
        );
        assert_eq!(
            ids(&written(payloads)),
            [
                "Madrid-28079004",
                "urn:ngsi-ld:AirQualityObserved:Madrid-28079008",
                "d-17",
                "urn:ngsi-ld:Device:d-18",
                "alert-7"
            ]
        );
        let undated = findings.entities_undated().unwrap();
        assert_eq!(undated.count().get(), 1);
        assert_eq!(
            undated.first().map(ToString::to_string),
            Some("`urn:ngsi-ld:AirQualityObserved:Madrid-28079008` of type `AirQualityObserved` in `/Madrid/Stations`".to_owned())
        );
    }

    #[test]
    fn entities_with_a_users_date_created_inside_an_instant_are_written_once() {
        let mut broker = MockBroker::new();
        let a = created_at("A", T0);
        let x1 = with_users_date_created(created_at("X1", T5), "2050-01-01T00:00:00.000Z");
        let x2 = with_users_date_created(created_at("X2", T5), "2050-01-01T00:00:00.000Z");
        let b = created_at("B", T5);
        broker.serves(&entities_request(None, 0, 2), &[a.clone(), x1.clone()]);
        broker.serves(&entities_request(Some(T0), 0, 2), &[a, x1.clone()]);
        broker.serves(&entities_request(Some(T0), 2, 2), &[x2.clone(), b.clone()]);
        broker.serves(&entities_request(Some(T5), 0, 2), &[x1, x2]);
        broker.serves(&entities_request(Some(T5), 2, 2), &[b]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        let findings = result.unwrap();
        assert_eq!(
            broker.requests(),
            [
                entities_request(None, 0, 2),
                entities_request(Some(T0), 0, 2),
                entities_request(Some(T0), 2, 2),
                entities_request(Some(T5), 0, 2),
                entities_request(Some(T5), 2, 2),
            ]
        );
        assert_eq!(ids(&written(payloads)), ["A", "X1", "X2", "B"]);
        assert_eq!(findings.entities_undated().map(|undated| undated.count().get()), Some(2));
    }

    #[test]
    fn entities_without_a_creation_time_are_remembered_until_the_read_ends() {
        let mut broker = MockBroker::new();
        let [e1, e2, ..] = madrid_air();
        broker.serves(&entities_request(None, 0, 2), &[undated("U1"), undated("U2")]);
        broker.serves(&entities_request(None, 2, 2), &[e1, e2.clone()]);
        broker.serves(&entities_request(Some(T1), 0, 2), &[e2]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        let findings = result.unwrap();
        assert_eq!(
            broker.requests(),
            [entities_request(None, 0, 2), entities_request(None, 2, 2), entities_request(Some(T1), 0, 2)]
        );
        assert_eq!(
            ids(&written(payloads)),
            ["U1", "U2", "Madrid-28079004", "urn:ngsi-ld:AirQualityObserved:Madrid-28079008"]
        );
        assert_eq!(findings.entities_undated().map(|undated| undated.count().get()), Some(2));
    }

    #[test]
    fn every_request_carries_the_tenancy_headers_beside_the_inputs_own() {
        let mut broker = MockBroker::requiring(vec![
            ("fiware-service", Matcher::Exact("smartcity".to_owned())),
            ("fiware-servicepath", Matcher::Exact("/Madrid/#,/Lisbon".to_owned())),
            ("x-auth-token", Matcher::Exact("t".to_owned())),
        ]);
        serve_five_seeks(&mut broker);
        let headers = RequestHeaders::new(vec![RequestHeader::new("X-Auth-Token", "t").unwrap()]);

        let (result, _payloads, _scratch) = collect(collector(
            &broker,
            r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#", "/Lisbon"], "pageSize": 2}"#,
            headers,
            &RUNNING,
        ));

        result.unwrap();
        assert_eq!(broker.requests(), five_seeks());
    }

    #[test]
    fn default_settings_send_no_tenancy_header() {
        let mut broker = MockBroker::requiring(vec![("fiware-service", Matcher::Missing), ("fiware-servicepath", Matcher::Missing)]);
        serve_five_seeks(&mut broker);

        let (result, _payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        result.unwrap();
        assert_eq!(broker.requests(), five_seeks());
    }

    #[test]
    fn a_broker_that_does_not_know_skip_forwarding_fails_the_input_naming_orion_3_1_0() {
        let mut broker = MockBroker::new();
        let request = entities_request(None, 0, 1000);
        broker
            .server()
            .mock("GET", request.as_str())
            .with_status(400)
            .with_body(r#"{"error":"BadRequest","description":"Invalid value for URI param /options/"}"#)
            .create();

        let (result, payloads, _scratch) = collect(plain_collector(&broker, "{}"));

        let error = result.unwrap_err();
        assert!(
            matches!(&error, CollectorError::SkipForwardingUnknown { url } if url.as_str() == format!("{}{request}", broker.server().url())),
            "{error:?}"
        );
        assert!(error.to_string().contains("older than Orion 3.1.0"), "{error}");
        assert_eq!(payloads.len(), 0);
    }

    /// Collects with `settings` from a broker that answers `request` with `400` and the description
    /// `description`, and asserts that the request is asked once and the input fails naming the
    /// request, the status and the description.
    fn assert_a_bad_request_fails_naming_it(request: &str, settings: &str, description: &str) {
        let mut broker = MockBroker::new();
        let refusal = broker
            .server()
            .mock("GET", request)
            .with_status(400)
            .with_body(format!(r#"{{"error":"BadRequest","description":"{description}"}}"#))
            .expect(1)
            .create();

        let (result, _payloads, _scratch) = collect(plain_collector(&broker, settings));

        refusal.assert();
        let error = result.unwrap_err();
        let CollectorError::HttpStatus { url, status, body } = &error else {
            panic!("expected a status failure, not {error:?}");
        };
        assert_eq!(url.to_string(), format!("{}{request}", broker.server().url()));
        assert_eq!(status.as_u16(), 400);
        assert!(body.text().contains(description), "{}", body.text());
    }

    #[test]
    fn another_bad_request_fails_with_the_brokers_description_and_the_url() {
        assert_a_bad_request_fails_naming_it(&entities_request(None, 0, 1000), "{}", "bad request");
    }

    #[test]
    fn an_expression_the_broker_cannot_read_fails_with_its_description_and_the_url() {
        assert_a_bad_request_fails_naming_it(
            &selected_request("", Some("temperature%3E%3E20"), None, 0, 1000),
            r#"{"q": "temperature>>20"}"#,
            "invalid query expression",
        );
    }

    #[test]
    fn the_selection_and_the_seek_share_one_expression() {
        let mut broker = MockBroker::new();
        let requests = serve_two_pages(&mut broker, "", Some("status%3D%3Dactive"));

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"q": "status==active", "pageSize": 2}"#));

        result.unwrap();
        assert_eq!(broker.requests(), requests);
        assert!(
            requests[1].contains(&format!("?q=status%3D%3Dactive%3BdateCreated%3E%3D{T1}&attrs=")),
            "{}",
            requests[1]
        );
        assert_eq!(ids(&written(payloads)), ["Madrid-28079004", "urn:ngsi-ld:AirQualityObserved:Madrid-28079008"]);
    }

    /// Reads two pages with `settings`, for an input whose mappings route `collections`, and asserts
    /// that each request leads its query with `leading`: the selection's encoded `type`, each
    /// parameter followed by `&`, or nothing.
    fn assert_every_request_leads_with(settings: &str, collections: &[&str], leading: &str) {
        let mut broker = MockBroker::new();
        let requests = serve_two_pages(&mut broker, leading, None);

        let (result, _payloads, _scratch) = collect(routing_collector(&broker, settings, collections));

        result.unwrap();
        assert_eq!(broker.requests(), requests);
    }

    #[test]
    fn collections_select_the_types_asked_for() {
        assert_every_request_leads_with(r#"{"pageSize": 2}"#, &["AirQualityObserved", "Device"], "type=AirQualityObserved,Device&");
    }

    #[test]
    fn stated_types_win_over_collections() {
        assert_every_request_leads_with(r#"{"types": ["Device"], "pageSize": 2}"#, &["AirQualityObserved", "Device"], "type=Device&");
    }

    #[test]
    fn a_collection_with_a_comma_sends_no_type_filter() {
        assert_every_request_leads_with(r#"{"pageSize": 2}"#, &["A,B", "Device"], "");
    }

    #[test]
    fn a_collection_with_a_refused_character_sends_no_type_filter() {
        assert_every_request_leads_with(r#"{"pageSize": 2}"#, &["A<B", "Device"], "");
    }

    #[test]
    fn an_input_of_one_mapping_sends_no_type_filter() {
        assert_every_request_leads_with(r#"{"pageSize": 2}"#, &[], "");
    }

    #[test]
    fn a_page_that_is_no_json_fails_naming_the_url() {
        let mut broker = MockBroker::new();
        let request = entities_request(None, 0, 1000);
        broker
            .server()
            .mock("GET", request.as_str())
            .with_body("<html><body>Welcome</body></html>")
            .create();

        let (result, _payloads, _scratch) = collect(plain_collector(&broker, "{}"));

        let error = result.unwrap_err();
        assert!(
            matches!(&error, CollectorError::NgsiV2Page { url, defect: PageDefect::NotJson { .. } } if url.as_str() == format!("{}{request}", broker.server().url())),
            "{error:?}"
        );
        assert!(rendered(&error).contains("the page is no JSON"), "{}", rendered(&error));
    }

    #[test]
    fn a_page_that_fails_once_is_asked_again() {
        let mut broker = MockBroker::new();
        let busy = broker
            .server()
            .mock("GET", entities_request(Some(T1), 0, 2).as_str())
            .with_status(503)
            .expect(1)
            .create();
        serve_five_seeks(&mut broker);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        result.unwrap();
        busy.assert();
        assert_eq!(written(payloads), madrid_air());
    }

    #[test]
    fn a_page_that_keeps_failing_fails_the_input_naming_that_page() {
        let mut broker = MockBroker::new();
        let [e1, e2, ..] = madrid_air();
        broker.serves(&entities_request(None, 0, 2), &[e1, e2]);
        let failing = entities_request(Some(T1), 0, 2);
        let refusals = broker.server().mock("GET", failing.as_str()).with_status(500).expect(3).create();

        let (result, _payloads, _scratch) = collect(plain_collector(&broker, r#"{"pageSize": 2}"#));

        let error = result.unwrap_err();
        refusals.assert();
        assert!(
            matches!(&error, CollectorError::HttpStatus { url, status, .. } if status.as_u16() == 500 && url.to_string() == format!("{}{failing}", broker.server().url())),
            "{error:?}"
        );
    }

    static STOPPED_AFTER_PAGE_ONE: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_stop_after_the_first_page_ends_collection_as_stopped_and_requests_no_other() {
        let mut broker = MockBroker::new();
        let [e1, e2, ..] = madrid_air();
        let body = Value::Array(vec![e1, e2]).to_string();
        broker
            .server()
            .mock("GET", entities_request(None, 0, 2).as_str())
            .with_body_from_request(move |_| {
                STOPPED_AFTER_PAGE_ONE.store(true, Ordering::Release);
                body.clone().into_bytes()
            })
            .expect(1)
            .create();
        let second = broker.server().mock("GET", entities_request(Some(T1), 0, 2).as_str()).expect(0).create();

        let (result, payloads, _scratch) = collect_to_end(collector(&broker, r#"{"pageSize": 2}"#, RequestHeaders::default(), &STOPPED_AFTER_PAGE_ONE));

        second.assert();
        assert_eq!(result.unwrap(), CollectionEnd::Stopped);
        assert_eq!(payloads.len(), 0);
    }

    #[test]
    fn entities_without_their_path_are_counted_when_the_read_spans_several_paths() {
        let mut broker = MockBroker::new();
        let [e1, e2, e3, e4, e5] = madrid_air();
        broker.serves(
            &entities_request(None, 0, 1000),
            &[without_service_path(e1), e2, without_service_path(e3), e4, e5],
        );

        let (result, _payloads, _scratch) = collect(plain_collector(&broker, "{}"));

        let findings = result.unwrap();
        assert_eq!(findings.service_paths_unreported().map(|unreported| unreported.count().get()), Some(2));
    }

    #[test]
    fn entities_without_their_path_are_not_counted_in_a_read_of_one_path() {
        let mut broker = MockBroker::new();
        let [e1, e2, e3, e4, e5] = madrid_air();
        broker.serves(
            &entities_request(None, 0, 1000),
            &[without_service_path(e1), e2, without_service_path(e3), e4, e5],
        );

        let (result, _payloads, _scratch) = collect(plain_collector(&broker, r#"{"servicePaths": ["/Madrid/Stations"]}"#));

        assert_eq!(result.unwrap().service_paths_unreported(), None);
    }

    #[test]
    fn the_snapshot_header_names_the_root_the_tenancy_and_the_start_of_the_cycle() {
        let mut broker = MockBroker::new();
        broker.serves(&entities_request(None, 0, 1000), &[]);

        let (result, payloads, _scratch) = collect(plain_collector(&broker, r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#"]}"#));

        result.unwrap();
        let [payload] = <[FilePayload; 1]>::try_from(payloads).unwrap();
        assert_eq!(
            fs::read_to_string(payload.path()).unwrap(),
            format!(
                "{{\"ngsiV2Snapshot\":1,\"apiRoot\":\"{}\",\"tenant\":\"smartcity\",\"servicePaths\":[\"/Madrid/#\"],\"read\":\"current\",\"collectedAt\":\"2026-12-02T10:00:00Z\"}}\n",
                broker.root()
            )
        );
    }

    #[test]
    fn the_snapshot_is_sent_as_an_ngsi_v2_file_whose_source_is_the_api_root() {
        let mut broker = MockBroker::new();
        broker.serves(&entities_request(None, 0, 1000), &madrid_air());

        let (result, payloads, scratch) = collect(plain_collector(&broker, "{}"));

        result.unwrap();
        let [payload] = <[FilePayload; 1]>::try_from(payloads).unwrap();
        assert_eq!(payload.format_hint(), &Some(DataFormat::NgsiV2));
        let (path, source) = payload.into_path_and_source();
        assert_eq!(path, scratch.path().join("input-0.jsonl"));
        assert_eq!(source.to_string(), broker.root().to_string());
        assert!(matches!(source, Input::Remote(_)));
    }

    #[test]
    fn a_read_whose_scratch_folder_cannot_be_written_fails_naming_the_path() {
        let broker = MockBroker::new();
        let scratch = TempDir::new().unwrap();
        let missing = scratch.path().join("missing");
        let (sender, _receiver) = channel(ChannelPolicy::Unbounded);

        let result = plain_collector(&broker, "{}").collect(ScratchFiles::new(missing.as_path().into(), 0), sender);

        let error = result.unwrap_err();
        assert!(
            matches!(&error, CollectorError::Io { path, .. } if path == &missing.join("input-0.jsonl")),
            "{error:?}"
        );
        assert!(error.to_string().contains("input-0.jsonl"), "{error}");
    }
}
