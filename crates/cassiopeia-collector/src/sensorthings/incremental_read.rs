use crate::{
    cursor_cycle::CursorCycle,
    error::CollectorError,
    sensorthings::{
        collection_findings::SensorThingsFindings,
        datastreams_missing::DatastreamsMissing,
        historical_location_read::read_historical_locations,
        observation_read::{ObservationSink, next_stream, read_observations},
        page_reader::PageReader,
        stream_discovery::discover_streams,
        traversal::TraversalEnd,
    },
    snapshot_failure::unwritable,
};
use cassiopeia_common::cycle_start::CycleStart;
use cassiopeia_cursor_store::seen_entities::SeenEntities;
use cassiopeia_sensorthings::{
    incremental_datastreams::IncrementalDatastreams,
    listed_things::ListedThings,
    phenomenon_time::PhenomenonTime,
    read_stream::ReadStream,
    read_window::ReadWindow,
    request::{discovery_request::metadata_discovery_request, observations_request::observations_request},
    service::SensorThingsService,
    settings::{historical_locations::HistoricalLocations, incremental_read::IncrementalRead},
    snapshot::{line::DatastreamLine, writer::SnapshotWriter},
    stream_id::StreamId,
};
use cassiopeia_sensorthings_cursor::{cursor_update::CursorUpdate, position::Position, positions::Positions};
use std::{io::Write, path::Path};

/// Reads every reading the data streams `service` selects gained since `cursor`'s committed
/// positions into `snapshot`, after its header, in the cycle that started at `cycle_start`, leaves
/// the cursor's update in its slot, and returns what the read found that the cycle carries on past.
///
/// The metadata discoveries come first, of the Datastreams and then of the `MultiDatastreams` the
/// settings select, and every data stream they serve is written as it was served. Each data stream
/// is then read on its own, oldest reading first, from a lookback behind its high-water mark, or
/// from the initial point when the cursor holds no position for it, to the cycle start, so a reading
/// stamped at or after the cycle start waits for a later cycle. The data streams furthest behind are
/// read first, whatever their kind. An Observation the position has seen, or this read already
/// wrote, is dropped; every other one is written as it was served, with its `FeatureOfInterest` when
/// the settings request features of interest, and those served without it are counted for one
/// warning. A page limit stops one data stream's read and the read
/// goes on with the next; the observation limit stops the reads of Observations, and what each data
/// stream wrote up to there moves its position, so the next cycle goes on from there.
///
/// When the settings request `HistoricalLocations`, those of each Thing a listed data stream belongs to
/// are read last, by ascending Thing id, oldest first, each with its Locations, from a lookback behind
/// the Thing's own high-water mark, or from the initial point when the cursor holds no position for
/// it, to the cycle start. They are dropped and written by the rules of Observations; a page limit
/// stops one Thing's read, and the observation limit, which counts Observations only, stops none.
///
/// The update records every data stream discovery listed with the Observations written for it, each
/// by its id and the instant its `phenomenonTime` stands for, and every Thing read with the
/// `HistoricalLocations` written for it, each by its id and its `time`. A discovery a collection limit
/// cut short marks no data stream of its kind missing, and no Thing. An entity without a readable id
/// or time is written but not recorded. The update is left only once the whole read has succeeded;
/// the read never commits it.
///
/// # Errors
///
/// Returns every [`CollectorError`] a traversal fails with, and [`CollectorError::Io`] when the
/// snapshot at `path` cannot be written.
pub(crate) fn read_incremental<W: Write>(
    reader: &mut PageReader,
    service: &SensorThingsService,
    incremental: &IncrementalRead,
    cursor: CursorCycle<Positions, CursorUpdate>,
    cycle_start: CycleStart,
    mut snapshot: SnapshotWriter<W>,
    path: &Path,
) -> Result<SensorThingsFindings, CollectorError> {
    let settings = service.settings();
    let start = cycle_start.instant();
    let (positions, slot) = cursor.into_parts();
    let mut update = CursorUpdate::new(start, incremental.lookback().get());
    let mut datastreams = IncrementalDatastreams::new(start);
    let mut things = ListedThings::default();
    let discoveries = discover_streams(reader, service, metadata_discovery_request, |kind, served| {
        if let Some(id) = StreamId::of(kind, &served) {
            // The reads and the update each keep the data stream.
            let stream = ReadStream::Data(id.clone());
            let from = incremental.start(positions.get(&stream).map(Position::high_water), start);
            datastreams.add(id, &served, from);
            update.record(stream, SeenEntities::default());
        }
        if settings.historical_locations() == HistoricalLocations::Requested {
            things.add(&served);
        }
        snapshot.datastream(&DatastreamLine::new(kind, served)).map_err(unwritable(path))
    })?;
    let mut findings = SensorThingsFindings::default();
    for (kind, end) in discoveries {
        if let TraversalEnd::LimitReached(limit) = end {
            findings.limit_reached(*limit);
            update.listing_cut_short(kind);
        }
    }
    if let Some(missing) = DatastreamsMissing::of(service.root(), incremental.cursor(), &positions, &update, start) {
        findings.datastreams_missing(missing);
    }
    let mut sink = ObservationSink::new(snapshot.into_observations(), service, path);
    let unseen = SeenEntities::default();
    for (datastream, window) in datastreams.into_reads() {
        let request = observations_request(service.root(), &datastream, window, settings.page_size(), settings.features_of_interest());
        // The update keeps the data stream as the stream it moves, while the read names it in each
        // line.
        let stream = ReadStream::Data(datastream.clone());
        let seen = positions.get(&stream).map_or(&unseen, Position::seen);
        let mut written = SeenEntities::default();
        let end = read_observations(reader, request, settings.limits().pages(), &datastream, seen, &mut sink, |id, observation| {
            if let Some(time) = PhenomenonTime::of(observation) {
                // The record of what was written keeps the id, while the read keeps it to drop repeats.
                written.insert(id.clone(), time.instant());
            }
        })?;
        update.record(stream, written);
        if next_stream(end, &mut findings).is_break() {
            break;
        }
    }
    let mut sink = sink.into_historical_locations(&mut findings);
    for thing in things.into_ids() {
        let stream = ReadStream::Thing(thing);
        let position = positions.get(&stream);
        let from = incremental.start(position.map(Position::high_water), start);
        let written = match ReadWindow::new(from, start) {
            Ok(window) => read_historical_locations(
                reader,
                service,
                stream.id(),
                window,
                position.map_or(&unseen, Position::seen),
                &mut sink,
                &mut findings,
            )?,
            // A Thing read from the cycle start on holds no HistoricalLocation this cycle reads.
            Err(_) => SeenEntities::default(),
        };
        update.record(stream, written);
    }
    sink.finish()?;
    slot.fill(update);
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use crate::{
        cursor_cycle::CursorCycle,
        cursor_update_slot::CursorUpdateSlot,
        error::CollectorError,
        limit_reached::{CollectLimit, LeftUnread, LimitReached},
        sensorthings::{
            collection_findings::SensorThingsFindings,
            features_of_interest_unserved::{FeaturesOfInterestUnserved, UnservedObservation},
            test_collection::{collect, collector, cycle_start, resuming_collector, root},
        },
        test_collection::{RUNNING, snapshot_lines},
    };
    use cassiopeia_common::request_header::RequestHeaders;
    use cassiopeia_cursor_store::seen_entities::SeenEntities;
    use cassiopeia_sensorthings::{
        entity_id::EntityId,
        observation_name::ObservationName,
        read_kind::ReadKind,
        read_stream::ReadStream,
        settings::collect_limits::ObservationLimit,
        snapshot::header::SnapshotHeader,
        stream_id::StreamId,
    };
    use cassiopeia_sensorthings_cursor::{cursor_update::CursorUpdate, positions::Positions};
    use chrono::{DateTime, Utc};
    use mockito::{Matcher, Mock, Request, ServerGuard};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{
        collections::BTreeMap,
        num::NonZeroU64,
        sync::{Arc, Mutex},
        time::Duration,
    };
    use url::Url;

    /// The path and query of the metadata discovery request with the default settings.
    const METADATA: &str = "/v1.1/Datastreams?$top=1000&$expand=Thing/Locations,ObservedProperty,Sensor&$orderby=id%20asc";

    /// The settings of an incremental read through the cursor `rivm-air`, with the members `extra`
    /// beside `read`.
    fn incremental(extra: &str) -> String {
        format!(r#"{{"read": {{"incremental": {{"cursor": "rivm-air"}}}}{extra}}}"#)
    }

    /// The instant `time` on 2026-11-12, in UTC, such as `09:30` or `10:00:05`.
    fn at(time: &str) -> DateTime<Utc> {
        let time = if time.len() == 5 { format!("{time}:00") } else { time.to_owned() };
        DateTime::parse_from_rfc3339(&format!("2026-11-12T{time}Z")).unwrap().to_utc()
    }

    fn id(id: i64) -> EntityId {
        EntityId::Integer(id)
    }

    /// The Datastream `id`.
    fn stream(id: i64) -> ReadStream {
        ReadStream::Data(StreamId::Datastream(EntityId::Integer(id)))
    }

    /// The Observations `observations`, each an id with the time it was written for.
    fn seen(observations: &[(i64, &str)]) -> SeenEntities<EntityId> {
        SeenEntities::from(
            observations
                .iter()
                .map(|(observation, time)| (id(*observation), at(time)))
                .collect::<BTreeMap<_, _>>(),
        )
    }

    /// The positions a cycle that started at 09:00 leaves for the data streams `held`, each listed
    /// with the Observations written for it, its latest the high-water mark.
    fn positions(held: &[(i64, &[(i64, &str)])]) -> Positions {
        let mut update = CursorUpdate::new(at("09:00"), Duration::from_hours(1));
        for (datastream, written) in held {
            update.record(stream(*datastream), seen(written));
        }
        update.apply(Positions::default())
    }

    /// `held` after a cycle that started at `cycle_start` listed none of its data streams.
    fn missed(held: Positions, cycle_start: &str) -> Positions {
        CursorUpdate::new(at(cycle_start), Duration::from_hours(1)).apply(held)
    }

    /// The paths and queries a mock server answered, in the order it answered them.
    #[derive(Clone, Default)]
    struct Answered(Arc<Mutex<Vec<String>>>);

    impl Answered {
        fn requests(&self) -> Vec<String> {
            self.0.lock().unwrap().clone()
        }
    }

    /// The `phenomenonTime` bounds the observations request `path_and_query` asks for.
    fn bounds(path_and_query: &str) -> (DateTime<Utc>, DateTime<Utc>) {
        let instant = |text: &str| DateTime::parse_from_rfc3339(text).unwrap().to_utc();
        let (_, filter) = path_and_query.split_once("phenomenonTime%20ge%20").unwrap();
        let (from, rest) = filter.split_once("%20and%20phenomenonTime%20lt%20").unwrap();
        let (to, _) = rest.split_once('&').unwrap();
        (instant(from), instant(to))
    }

    /// The `phenomenonTime` bounds every observations request answered asks for, in the order answered.
    fn requested_bounds(answered: &Answered) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
        answered.requests().iter().map(|request| bounds(request)).collect()
    }

    /// Serves the metadata discovery with Datastreams `ids`, each without a `phenomenonTime`, once.
    fn discovery(server: &mut ServerGuard, ids: &[i64]) -> Mock {
        let datastreams: Vec<Value> = ids.iter().map(|id| json!({"@iot.id": id, "name": format!("stream {id}")})).collect();
        server
            .mock("GET", METADATA)
            .with_body(json!({ "value": datastreams }).to_string())
            .expect(1)
            .create()
    }

    /// Serves the Observations `observations` of the data stream `datastream`, each an id and a time,
    /// as a server does, answering each request with those in its `phenomenonTime` bounds, oldest
    /// first, and recording it in `answered`.
    fn serve_observations(server: &mut ServerGuard, datastream: i64, observations: &[(i64, &str)], answered: &Answered) -> Mock {
        serve_collection_observations(server, "Datastreams", datastream, observations, answered)
    }

    /// Serves the Observations `observations` of the data stream `datastream` of the collection
    /// `collection`, as [`serve_observations`] serves those of a Datastream.
    fn serve_collection_observations(server: &mut ServerGuard, collection: &str, datastream: i64, observations: &[(i64, &str)], answered: &Answered) -> Mock {
        let held: Vec<(DateTime<Utc>, Value)> = observations
            .iter()
            .map(|(observation, time)| {
                (
                    at(time),
                    json!({"@iot.id": observation, "phenomenonTime": at(time).to_rfc3339(), "result": observation}),
                )
            })
            .collect();
        let answered = Arc::clone(&answered.0);
        server
            .mock("GET", Matcher::Regex(format!(r"^/v1\.1/{collection}\({datastream}\)/Observations\?")))
            .with_body_from_request(move |request: &Request| {
                let path = request.path_and_query().to_owned();
                let (from, to) = bounds(&path);
                answered.lock().unwrap().push(path);
                let mut answer: Vec<&(DateTime<Utc>, Value)> = held.iter().filter(|(time, _)| from <= *time && *time < to).collect();
                answer.sort_by_key(|(time, _)| *time);
                json!({ "value": answer.iter().map(|(_, observation)| observation).collect::<Vec<_>>() })
                    .to_string()
                    .into_bytes()
            })
            .create()
    }

    /// Reads the mock server incrementally with `settings` from `committed`, returning what the read
    /// returned, the ids of the Observations it wrote in file order, the header's read, and the
    /// positions its update moves `committed` to.
    fn read(server: &ServerGuard, settings: &str, committed: Positions) -> (Result<Vec<Value>, CollectorError>, Positions, ReadKind) {
        let slot = CursorUpdateSlot::default();
        let (result, payloads, _scratch) = collect(resuming_collector(server, settings, CursorCycle::new(committed.clone(), slot.clone())));
        match result {
            Ok(_) => {
                let lines = snapshot_lines(payloads);
                let read = SnapshotHeader::from_line(&lines[0].to_string()).unwrap().read();
                let written = lines
                    .iter()
                    .filter_map(|line| line.get("observation"))
                    .map(|observation| observation["@iot.id"].clone())
                    .collect();
                (Ok(written), slot.take().unwrap().apply(committed), read)
            }
            Err(error) => {
                assert_eq!(slot.take(), None);
                (Err(error), committed, ReadKind::Incremental)
            }
        }
    }

    #[test]
    fn a_new_stream_starts_at_the_initial_point() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        let mocks = [
            discovery(&mut server, &[5]),
            serve_observations(&mut server, 5, &[(1, "09:00"), (2, "09:30")], &answered),
        ];

        let (written, positions, read) = read(&server, &incremental(""), Positions::default());

        mocks.iter().for_each(Mock::assert);
        assert_eq!(read, ReadKind::Incremental);
        assert_eq!(written.unwrap(), [json!(1), json!(2)]);
        assert_eq!(
            requested_bounds(&answered),
            [(DateTime::parse_from_rfc3339("2026-11-11T10:00:00Z").unwrap().to_utc(), at("10:00"))]
        );
        let position = positions.get(&stream(5)).unwrap();
        assert_eq!(position.high_water(), at("09:30"));
        assert_eq!(position.seen(), &seen(&[(1, "09:00"), (2, "09:30")]));
    }

    #[test]
    fn an_incremental_read_keeps_each_sensor_inside_its_datastream_line() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        let datastream = json!({
            "@iot.id": 5,
            "name": "stream 5",
            "Sensor": {"@iot.id": 7, "name": "PM-200", "metadata": "https://sensors.example.org/pm-200.pdf"},
        });
        let discovered = server
            .mock("GET", METADATA)
            .with_body(json!({ "value": [&datastream] }).to_string())
            .expect(1)
            .create();
        serve_observations(&mut server, 5, &[(1, "09:00")], &answered);

        let (result, payloads, _scratch) = collect(resuming_collector(
            &server,
            &incremental(""),
            CursorCycle::new(Positions::default(), CursorUpdateSlot::default()),
        ));

        result.unwrap();
        discovered.assert();
        let lines = snapshot_lines(payloads);
        assert_eq!(lines[1], json!({ "datastream": datastream }));
        assert_eq!(lines[2]["observation"]["@iot.id"], 1);
    }

    #[test]
    fn requested_features_of_interest_are_expanded_on_every_observations_request() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[1, 2]);
        serve_observations(&mut server, 1, &[(11, "09:00")], &answered);
        serve_observations(&mut server, 2, &[(21, "09:30")], &answered);

        let (written, _, _) = read(&server, &incremental(r#", "featuresOfInterest": true"#), Positions::default());

        assert_eq!(written.unwrap(), [json!(11), json!(21)]);
        let requests = answered.requests();
        assert_eq!(requests.len(), 2);
        assert!(
            requests
                .iter()
                .all(|request| request.ends_with("&$orderby=phenomenonTime%20asc,id%20asc&$expand=FeatureOfInterest($select=id,name,description,properties,encodingType,feature)&$select=id,phenomenonTime,result,resultTime,validTime,resultQuality,parameters&$top=1000")),
            "{requests:?}"
        );
    }

    /// Reads the mock server incrementally with `settings` from no position, its Datastream 1
    /// answering every observations request with `observations`, and returns what the read found
    /// that the cycle carries on past.
    fn findings_of(server: &mut ServerGuard, settings: &str, observations: &Value) -> SensorThingsFindings {
        discovery(server, &[1]);
        let answer = server
            .mock("GET", Matcher::Regex(r"^/v1\.1/Datastreams\(1\)/Observations\?".to_owned()))
            .with_body(json!({ "value": observations }).to_string())
            .expect(1)
            .create();
        let (result, payloads, _scratch) = collect(resuming_collector(
            server,
            settings,
            CursorCycle::new(Positions::default(), CursorUpdateSlot::default()),
        ));
        answer.assert();
        snapshot_lines(payloads);
        result.unwrap()
    }

    #[test]
    fn an_incremental_read_of_features_of_interest_warns_once_for_the_observations_served_without_them() {
        let mut server = mockito::Server::new();
        let observations = json!([
            {"@iot.id": 11, "phenomenonTime": "2026-11-12T09:00:00Z", "result": 11},
            {"@iot.id": 12, "phenomenonTime": "2026-11-12T09:10:00Z", "result": 12, "FeatureOfInterest": null},
            {"@iot.id": 13, "phenomenonTime": "2026-11-12T09:20:00Z", "result": 13, "FeatureOfInterest": {"@iot.id": 4711}},
        ]);

        let findings = findings_of(&mut server, &incremental(r#", "featuresOfInterest": true"#), &observations);

        assert_eq!(
            findings.unserved_features_of_interest(),
            [FeaturesOfInterestUnserved::new(
                root(&server),
                UnservedObservation {
                    observation: ObservationName::Id(EntityId::Integer(11)),
                    datastream: StreamId::Datastream(EntityId::Integer(1)),
                },
                NonZeroU64::new(2).unwrap(),
            )]
        );
    }

    #[test]
    fn an_incremental_read_whose_observations_carry_their_features_of_interest_reports_nothing() {
        let mut server = mockito::Server::new();
        let observations = json!([{"@iot.id": 11, "phenomenonTime": "2026-11-12T09:00:00Z", "result": 11, "FeatureOfInterest": {"@iot.id": 4711}}]);

        let findings = findings_of(&mut server, &incremental(r#", "featuresOfInterest": true"#), &observations);

        assert_eq!(findings, SensorThingsFindings::default());
    }

    #[test]
    fn an_incremental_read_without_features_of_interest_reports_none_unserved() {
        let mut server = mockito::Server::new();
        let observations = json!([{"@iot.id": 11, "phenomenonTime": "2026-11-12T09:00:00Z", "result": 11}]);

        let findings = findings_of(&mut server, &incremental(""), &observations);

        assert_eq!(findings, SensorThingsFindings::default());
    }

    #[test]
    fn an_incremental_read_without_features_of_interest_expands_nothing() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[1]);
        serve_observations(&mut server, 1, &[(11, "09:00")], &answered);

        let (written, _, _) = read(&server, &incremental(""), Positions::default());

        written.unwrap();
        let requests = answered.requests();
        assert!(
            requests.iter().all(|request| request
                .ends_with("&$orderby=phenomenonTime%20asc,id%20asc&$select=id,phenomenonTime,result,resultTime,validTime,resultQuality,parameters&$top=1000")),
            "{requests:?}"
        );
    }

    #[test]
    fn a_known_stream_resumes_a_lookback_behind_its_high_water() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        let mocks = [discovery(&mut server, &[5]), serve_observations(&mut server, 5, &[], &answered)];

        let (written, _, _) = read(&server, &incremental(""), positions(&[(5, &[(8, "09:00")])]));

        written.unwrap();
        mocks.iter().for_each(Mock::assert);
        assert_eq!(requested_bounds(&answered), [(at("08:00"), at("10:00"))]);
    }

    #[test]
    fn seen_observations_are_dropped_and_late_ones_kept() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[5]);
        serve_observations(&mut server, 5, &[(7, "08:30"), (8, "09:00"), (9, "08:45"), (10, "09:30")], &answered);

        let (written, positions, _) = read(&server, &incremental(""), positions(&[(5, &[(7, "08:30"), (8, "09:00")])]));

        assert_eq!(written.unwrap(), [json!(9), json!(10)]);
        let position = positions.get(&stream(5)).unwrap();
        assert_eq!(position.high_water(), at("09:30"));
        assert_eq!(position.seen(), &seen(&[(7, "08:30"), (8, "09:00"), (9, "08:45"), (10, "09:30")]));
    }

    #[test]
    fn a_stream_without_new_readings_keeps_its_position() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[5]);
        serve_observations(&mut server, 5, &[], &answered);

        let (written, positions, _) = read(&server, &incremental(""), positions(&[(5, &[(7, "08:30"), (8, "09:00")])]));

        assert_eq!(written.unwrap(), Vec::<Value>::new());
        let position = positions.get(&stream(5)).unwrap();
        assert_eq!(position.high_water(), at("09:00"));
        assert_eq!(position.seen(), &seen(&[(7, "08:30"), (8, "09:00")]));
        assert_eq!(position.last_listed(), cycle_start().instant());
    }

    #[test]
    fn the_stalest_stream_is_read_first() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[1, 2, 3]);
        for datastream in [1, 2, 3] {
            serve_observations(&mut server, datastream, &[], &answered);
        }
        let held = positions(&[(1, &[(11, "09:30")]), (2, &[(21, "07:00")])]);

        let (written, _, _) = read(&server, &incremental(""), held);

        written.unwrap();
        let order: Vec<&str> = answered
            .requests()
            .iter()
            .map(|request| ["(1)", "(2)", "(3)"].into_iter().find(|key| request.contains(key)).unwrap())
            .collect();
        assert_eq!(order, ["(3)", "(2)", "(1)"]);
    }

    #[test]
    fn a_missing_stream_keeps_its_position_and_is_reported() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[1]);
        serve_observations(&mut server, 1, &[], &answered);
        let untouched = server.mock("GET", Matcher::Regex(r"^/v1\.1/Datastreams\(2\)/".to_owned())).expect(0).create();
        let held = positions(&[(1, &[(11, "09:00")]), (2, &[(4, "07:30"), (5, "08:00")])]);
        let slot = CursorUpdateSlot::default();

        let (result, payloads, _scratch) = collect(resuming_collector(&server, &incremental(""), CursorCycle::new(held.clone(), slot.clone())));

        untouched.assert();
        snapshot_lines(payloads);
        let findings = result.unwrap();
        let [missing] = findings.missing_datastreams() else {
            panic!("expected one warning, got {:?}", findings.missing_datastreams());
        };
        assert_eq!((missing.root(), missing.cursor().as_str()), (&root(&server), "rivm-air"));
        assert_eq!(
            (missing.named().as_slice(), missing.count().get(), missing.since()),
            ([StreamId::Datastream(id(2))].as_slice(), 1, cycle_start().instant())
        );
        let positions = slot.take().unwrap().apply(held);
        let kept = positions.get(&stream(2)).unwrap();
        assert_eq!(kept.missing_since(), Some(cycle_start().instant()));
        assert_eq!((kept.high_water(), kept.seen()), (at("08:00"), &seen(&[(4, "07:30"), (5, "08:00")])));
    }

    #[test]
    fn a_stream_listed_again_clears_its_missing_mark() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[2]);
        serve_observations(&mut server, 2, &[], &answered);

        let held = missed(positions(&[(2, &[(5, "08:00")])]), "09:30");
        assert_eq!(held.get(&stream(2)).unwrap().missing_since(), Some(at("09:30")));

        let (written, positions, _) = read(&server, &incremental(""), held);

        written.unwrap();
        assert_eq!(positions.get(&stream(2)).unwrap().missing_since(), None);
    }

    #[test]
    fn a_limit_mid_stream_defers_the_rest_to_the_next_cycle() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        let held: Vec<(i64, String)> = (0..10).map(|minute| (100 + minute, format!("09:{minute:02}"))).collect();
        let held: Vec<(i64, &str)> = held.iter().map(|(observation, time)| (*observation, time.as_str())).collect();
        server
            .mock("GET", METADATA)
            .with_body(json!({"value": [{"@iot.id": 5}]}).to_string())
            .expect(2)
            .create();
        serve_observations(&mut server, 5, &held, &answered);
        let limited = incremental(r#", "limits": {"observations": 6}"#);

        let (first, after_first, _) = read(&server, &limited, Positions::default());
        let (second, after_second, _) = read(&server, &limited, after_first.clone());

        assert_eq!(first.unwrap(), (100..106).map(|observation| json!(observation)).collect::<Vec<_>>());
        assert_eq!(after_first.get(&stream(5)).unwrap().high_water(), at("09:05"));
        assert_eq!(second.unwrap(), (106..110).map(|observation| json!(observation)).collect::<Vec<_>>());
        assert_eq!(after_second.get(&stream(5)).unwrap().high_water(), at("09:09"));
    }

    #[test]
    fn the_observation_limit_is_reported_and_keeps_what_was_written() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[5]);
        serve_observations(&mut server, 5, &[(1, "09:00"), (2, "09:10"), (3, "09:20")], &answered);
        let slot = CursorUpdateSlot::default();

        let (result, payloads, _scratch) = collect(resuming_collector(
            &server,
            &incremental(r#", "limits": {"observations": 2}"#),
            CursorCycle::new(Positions::default(), slot.clone()),
        ));

        snapshot_lines(payloads);
        let reached = result.unwrap();
        assert_eq!(reached.limits_reached().len(), 1);
        assert_eq!(
            reached.limits_reached()[0].limit(),
            CollectLimit::Observations(ObservationLimit::try_from(2).unwrap())
        );
        let positions = slot.take().unwrap().apply(Positions::default());
        assert_eq!(positions.get(&stream(5)).unwrap().seen(), &seen(&[(1, "09:00"), (2, "09:10")]));
    }

    #[test]
    fn readings_at_or_after_the_cycle_start_wait_for_the_next_cycle() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[5]);
        serve_observations(&mut server, 5, &[(1, "09:59:59"), (2, "10:00:05")], &answered);

        let (written, positions, _) = read(&server, &incremental(""), Positions::default());

        assert_eq!(written.unwrap(), [json!(1)]);
        assert!(
            answered
                .requests()
                .iter()
                .all(|request| request.contains("phenomenonTime%20lt%202026-11-12T10:00:00Z&")),
            "{:?}",
            answered.requests()
        );
        assert_eq!(positions.get(&stream(5)).unwrap().high_water(), at("09:59:59"));
    }

    #[test]
    fn a_cut_short_discovery_marks_no_stream_missing() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        let next = format!("{}/v1.1/Datastreams?$skip=1", server.url());
        server
            .mock("GET", METADATA)
            .with_body(json!({"value": [{"@iot.id": 1}], "@iot.nextLink": next}).to_string())
            .expect(1)
            .create();
        serve_observations(&mut server, 1, &[], &answered);
        let held = positions(&[(1, &[(11, "09:00")]), (2, &[(21, "08:00")])]);
        let slot = CursorUpdateSlot::default();

        let (result, payloads, _scratch) = collect(resuming_collector(
            &server,
            &incremental(r#", "limits": {"pages": 1}"#),
            CursorCycle::new(held.clone(), slot.clone()),
        ));

        snapshot_lines(payloads);
        let findings = result.unwrap();
        assert_eq!(findings.missing_datastreams(), []);
        assert_eq!(
            findings.limits_reached().iter().map(LimitReached::unread).collect::<Vec<_>>(),
            [&LeftUnread::NextLink(Url::parse(&next).unwrap())]
        );
        assert_eq!(slot.take().unwrap().apply(held).get(&stream(2)).unwrap().missing_since(), None);
    }

    #[test]
    fn an_observation_without_a_readable_time_is_written_but_not_recorded() {
        let mut server = mockito::Server::new();
        discovery(&mut server, &[5]);
        server
            .mock("GET", Matcher::Regex(r"^/v1\.1/Datastreams\(5\)/Observations\?".to_owned()))
            .with_body(json!({"value": [{"@iot.id": 1, "phenomenonTime": "soon"}, {"@iot.id": 2, "phenomenonTime": "2026-11-12T09:00:00Z"}]}).to_string())
            .create();

        let (written, positions, _) = read(&server, &incremental(""), Positions::default());

        assert_eq!(written.unwrap(), [json!(1), json!(2)]);
        assert_eq!(positions.get(&stream(5)).unwrap().seen(), &seen(&[(2, "09:00")]));
    }

    #[test]
    fn an_incremental_read_without_its_cursor_fails_before_any_request() {
        let mut server = mockito::Server::new();
        let untouched = server.mock("GET", Matcher::Any).expect(0).create();

        let (result, payloads, _scratch) = collect(collector(&server, &incremental(""), RequestHeaders::default(), &RUNNING));

        untouched.assert();
        assert!(payloads.is_empty());
        let error = result.unwrap_err();
        assert!(
            matches!(&error, CollectorError::CursorWithheld { url } if url.url() == root(&server).url()),
            "{error:?}"
        );
    }

    #[test]
    fn a_datastream_and_a_multi_datastream_of_one_id_keep_a_position_each_and_the_stalest_reads_first() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[4]);
        server
            .mock(
                "GET",
                "/v1.1/MultiDatastreams?$top=1000&$expand=Thing/Locations,ObservedProperties,Sensor&$orderby=id%20asc",
            )
            .with_body(json!({"value": [{"@iot.id": 4, "name": "ws-4"}]}).to_string())
            .expect(1)
            .create();
        serve_observations(&mut server, 4, &[(40, "09:40")], &answered);
        serve_collection_observations(&mut server, "MultiDatastreams", 4, &[(41, "08:10"), (42, "09:20")], &answered);
        let held = positions(&[(4, &[(39, "09:30")])]);

        let (written, positions, _) = read(&server, &incremental(r#", "multiDatastreams": true"#), held);

        assert_eq!(written.unwrap(), [json!(41), json!(42), json!(40)]);
        let order: Vec<bool> = answered
            .requests()
            .iter()
            .map(|request| request.starts_with("/v1.1/MultiDatastreams(4)/"))
            .collect();
        assert_eq!(order, [true, false]);
        assert_eq!(positions.len(), 2);
        assert_eq!(positions.get(&stream(4)).unwrap().high_water(), at("09:40"));
        let multi = positions.get(&ReadStream::Data(StreamId::MultiDatastream(id(4)))).unwrap();
        assert_eq!((multi.high_water(), multi.seen()), (at("09:20"), &seen(&[(42, "09:20")])));
    }

    #[test]
    fn a_missing_multi_datastream_is_named_with_its_kind() {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        discovery(&mut server, &[4]);
        server
            .mock(
                "GET",
                "/v1.1/MultiDatastreams?$top=1000&$expand=Thing/Locations,ObservedProperties,Sensor&$orderby=id%20asc",
            )
            .with_body(json!({"value": []}).to_string())
            .expect(1)
            .create();
        serve_observations(&mut server, 4, &[], &answered);
        let mut update = CursorUpdate::new(at("09:00"), Duration::from_hours(1));
        update.record(stream(4), seen(&[(39, "08:30")]));
        update.record(ReadStream::Data(StreamId::MultiDatastream(id(4))), seen(&[(41, "08:10")]));
        let held = update.apply(Positions::default());

        let (result, payloads, _scratch) = collect(resuming_collector(
            &server,
            &incremental(r#", "multiDatastreams": true"#),
            CursorCycle::new(held, CursorUpdateSlot::default()),
        ));

        snapshot_lines(payloads);
        let findings = result.unwrap();
        let [missing] = findings.missing_datastreams() else {
            panic!("expected one warning, got {:?}", findings.missing_datastreams());
        };
        assert_eq!(missing.named(), &[StreamId::MultiDatastream(id(4))]);
    }

    /// Serves the metadata discovery with Datastreams `streams`, each an id and the id of its Thing,
    /// once.
    fn discovery_of_things(server: &mut ServerGuard, streams: &[(i64, i64)]) -> Mock {
        let datastreams: Vec<Value> = streams
            .iter()
            .map(|(id, thing)| json!({"@iot.id": id, "name": format!("stream {id}"), "Thing": {"@iot.id": thing}}))
            .collect();
        server
            .mock("GET", METADATA)
            .with_body(json!({ "value": datastreams }).to_string())
            .expect(1)
            .create()
    }

    /// The `time` bounds the `HistoricalLocations` request `path_and_query` asks for.
    fn time_bounds(path_and_query: &str) -> (DateTime<Utc>, DateTime<Utc>) {
        let instant = |text: &str| DateTime::parse_from_rfc3339(text).unwrap().to_utc();
        let (_, filter) = path_and_query.split_once("$filter=time%20ge%20").unwrap();
        let (from, rest) = filter.split_once("%20and%20time%20lt%20").unwrap();
        let (to, _) = rest.split_once('&').unwrap();
        (instant(from), instant(to))
    }

    /// Serves the `HistoricalLocations` `held` of the Thing `thing`, each an id and a time, as a server
    /// does, answering each request with those in its `time` bounds, oldest first, and recording it in
    /// `answered`.
    fn serve_historical_locations(server: &mut ServerGuard, thing: i64, held: &[(i64, &str)], answered: &Answered) -> Mock {
        let held: Vec<(DateTime<Utc>, Value)> = held
            .iter()
            .map(|(id, time)| (at(time), json!({"@iot.id": id, "time": at(time).to_rfc3339(), "Locations": []})))
            .collect();
        let answered = Arc::clone(&answered.0);
        server
            .mock("GET", Matcher::Regex(format!(r"^/v1\.1/Things\({thing}\)/HistoricalLocations\?")))
            .with_body_from_request(move |request: &Request| {
                let path = request.path_and_query().to_owned();
                let (from, to) = time_bounds(&path);
                answered.lock().unwrap().push(path);
                let mut answer: Vec<&(DateTime<Utc>, Value)> = held.iter().filter(|(time, _)| from <= *time && *time < to).collect();
                answer.sort_by_key(|(time, _)| *time);
                json!({ "value": answer.iter().map(|(_, historical_location)| historical_location).collect::<Vec<_>>() })
                    .to_string()
                    .into_bytes()
            })
            .create()
    }

    /// Reads a mock server that holds the Datastream 5 of the Thing 12512, without Observations,
    /// and the `HistoricalLocations` `held` of that Thing, incrementally from `committed`, reading
    /// `HistoricalLocations`, and returns the ids of those it wrote in file order, the requests of them
    /// it sent, and the positions its update moves `committed` to.
    fn read_history(held: &[(i64, &str)], committed: Positions) -> (Vec<Value>, Vec<String>, Positions) {
        let mut server = mockito::Server::new();
        let answered = Answered::default();
        let history = Answered::default();
        let mocks = [
            discovery_of_things(&mut server, &[(5, 12512)]),
            serve_observations(&mut server, 5, &[], &answered),
            serve_historical_locations(&mut server, 12512, held, &history),
        ];
        let slot = CursorUpdateSlot::default();

        let (result, payloads, _scratch) = collect(resuming_collector(
            &server,
            &incremental(r#", "historicalLocations": true"#),
            CursorCycle::new(committed.clone(), slot.clone()),
        ));

        result.unwrap();
        mocks.iter().for_each(Mock::assert);
        let written = snapshot_lines(payloads)
            .iter()
            .filter_map(|line| line.get("historicalLocation"))
            .map(|historical_location| historical_location["@iot.id"].clone())
            .collect();
        (written, history.requests(), slot.take().unwrap().apply(committed))
    }

    #[test]
    fn a_second_cycle_reads_the_historical_locations_a_thing_gained_since_the_first_alone() {
        let thing = ReadStream::Thing(id(12512));
        let first_held = [(88, "08:04"), (89, "08:34")];

        let (first, first_requests, after_first) = read_history(&first_held, Positions::default());

        assert_eq!(first, [json!(88), json!(89)]);
        assert_eq!(
            first_requests,
            [
                "/v1.1/Things(12512)/HistoricalLocations?$filter=time%20ge%202026-11-11T10:00:00Z%20and%20time%20lt%202026-11-12T10:00:00Z&$expand=Locations&$orderby=time%20asc,id%20asc&$top=1000"
            ]
        );
        let position = after_first.get(&thing).unwrap();
        assert_eq!(position.high_water(), at("08:34"));
        assert_eq!(position.seen(), &seen(&first_held));

        let (second, second_requests, after_second) = read_history(&[(88, "08:04"), (89, "08:34"), (90, "09:10"), (91, "07:50")], after_first);

        assert_eq!(second, [json!(91), json!(90)]);
        assert_eq!(
            second_requests.iter().map(|request| time_bounds(request)).collect::<Vec<_>>(),
            [(at("07:34"), at("10:00"))]
        );
        let position = after_second.get(&thing).unwrap();
        assert_eq!(position.high_water(), at("09:10"));
        assert_eq!(position.seen(), &seen(&[(89, "08:34"), (90, "09:10")]));
    }

    #[test]
    fn a_listed_thing_without_historical_locations_gets_no_position_and_its_data_stream_keeps_its_own() {
        let (written, _, positions) = read_history(&[], Positions::default());

        assert_eq!(written, Vec::<Value>::new());
        assert_eq!(positions.get(&ReadStream::Thing(id(12512))), None);
        assert_eq!(positions.len(), 0);
    }
}
