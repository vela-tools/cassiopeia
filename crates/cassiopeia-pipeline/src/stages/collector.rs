use crate::{
    cursor_stores::CycleCursors,
    input_config::{InputConfig, LaneSource},
    stages::collection_findings_report::report_collection_findings,
};
use cassiopeia_collector::{
    collection_end::CollectionEnd,
    collector::Collector,
    downloader::Downloader,
    error::CollectorError,
    generic::GenericCollector,
    ngsi_v2::collector::NgsiV2Collector,
    scratch_files::ScratchFiles,
    sensorthings::{collector::SensorThingsCollector, unread_check::UnreadCheck},
};
use cassiopeia_common::{
    channel::{ChannelPolicy, ChannelReceiver, channel},
    cycle_start::CycleStart,
    signal::Signal,
    stage::Stage,
    telemetry::run::RunTelemetry,
    user_agent::UserAgent,
};
use cassiopeia_ir::payload::CollectedPayload;
use cassiopeia_reporter::reporter::DiagnosticSink;
use std::{
    sync::{Arc, atomic::AtomicBool},
    thread::spawn,
};

/// The collector that reads the source of `input`'s lane this cycle, fetching as `user_agent` with
/// the input's headers and reading no response body past the input's maximum.
///
/// Files are read as they are, tagged with the input's declared format. A SensorThings server is read
/// into a snapshot built from `cycle_start`, so every attempt at one scheduled run asks the server for
/// the same thing, an incremental read resumes from the cursor it claims among `cursors`, and a
/// server is checked for `MultiDatastreams` its input reads none of when `unread_check` is due. An
/// NGSI-v2 broker is read into a snapshot built from `cycle_start` too, and an incremental read of
/// one resumes from the cursor it claims among `cursors` as well. Every read of a server stops once
/// `shutdown` is set.
pub(crate) fn lane_collector(
    input: &InputConfig,
    cursors: &mut CycleCursors,
    unread_check: UnreadCheck,
    cycle_start: CycleStart,
    user_agent: &UserAgent,
    shutdown: &'static AtomicBool,
) -> Box<dyn Collector> {
    let downloader = Downloader::new(
        // The run announces itself the same way in every lane and cycle, so each downloader owns a copy.
        user_agent.clone(),
        // The lane configuration is borrowed and reused every cycle, so the downloader owns a copy.
        input.headers.clone(),
        input.max_body_size,
        shutdown,
    );
    match &input.source {
        // The lane configuration is borrowed and reused every cycle, so each collector owns a copy.
        LaneSource::Files(files) => Box::new(GenericCollector::new(files.clone(), input.format_override, downloader)),
        LaneSource::SensorThings(service) => Box::new(SensorThingsCollector::new(
            service.clone(),
            cursors.sensorthings.claim_for(service),
            unread_check,
            cycle_start,
            downloader,
            shutdown,
        )),
        // The lane configuration is borrowed and reused every cycle, so each collector owns a copy.
        LaneSource::NgsiV2 { broker, selection } => Box::new(NgsiV2Collector::new(
            broker.clone(),
            selection.clone(),
            cursors.ngsi_v2.claim_for(broker),
            cycle_start,
            downloader,
            shutdown,
        )),
    }
}

/// Spawns the collector for one lane, writing what it downloads to `scratch`, returning the
/// configured channel its payloads flow through.
///
/// The `Collector` trait is handed the stage channel directly, so the collector produces without an
/// intermediate pump thread and inherits the run's throughput or back-pressure policy. Its own
/// [`CollectorError`] travels on the channel; the consumer (the profiler splitter) counts each
/// payload against the collector stage and bridges the error to the pipeline error type. What the
/// collector found that the run carries on past is reported to `sink` once it has collected, and
/// counted among the run's warnings. A collection the run's stop ended counts neither: the cycle
/// reports itself stopped.
pub(crate) fn spawn_collector_thread(
    collector: Box<dyn Collector>,
    scratch: ScratchFiles,
    channel_policy: ChannelPolicy,
    sink: &'static dyn DiagnosticSink,
    telemetry: Arc<RunTelemetry>,
) -> ChannelReceiver<Signal<CollectedPayload, CollectorError>> {
    // The hop to the splitter stays inside the collector stage: the splitter's own channel is the
    // boundary to the profiler, and it alone is reported as one.
    let (tx, rx) = channel(channel_policy);

    spawn(move || {
        let stage = telemetry.start_stage(Stage::Collector);
        if tx.send(Signal::Start).is_err() {
            return;
        }

        let service = stage.service_span();
        // The collector sends its payloads through a handle of its own, while the thread keeps this
        // one to send its error and the end of the stream.
        match collector.collect(scratch, tx.clone()) {
            Ok(CollectionEnd::Collected(findings)) => telemetry.add_warnings(report_collection_findings(sink, &findings)),
            Ok(CollectionEnd::Stopped) => {}
            Err(error) => {
                stage.failed(1);
                telemetry.add_errors(1);
                // A send fails only once the splitter has dropped its receiver, which leaves nobody to
                // tell.
                let _ = tx.send(Signal::Error(error));
            }
        }
        drop(service);

        // A send fails only once the splitter has dropped its receiver, which leaves nobody to tell
        // that the stream ended.
        let _ = tx.send(Signal::Stop);
    });

    rx
}

#[cfg(test)]
mod tests {
    use crate::stages::collector::spawn_collector_thread;
    use cassiopeia_collector::{
        collection_end::CollectionEnd,
        collection_findings::CollectionFindings,
        collector::Collector,
        error::CollectorError,
        scratch_files::ScratchFiles,
    };
    use cassiopeia_common::{
        channel::{ChannelPolicy, ChannelSender},
        signal::Signal,
        telemetry::{channel_metrics::ChannelSnapshot, run::RunTelemetry},
    };
    use cassiopeia_ir::payload::CollectedPayload;
    use cassiopeia_reporter::backend::noop::NoopReporter;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    /// A collector with no input, which ends at once having collected nothing.
    struct EmptyCollector;

    impl Collector for EmptyCollector {
        fn collect(
            self: Box<Self>,
            _scratch: ScratchFiles,
            _sender: ChannelSender<Signal<CollectedPayload, CollectorError>>,
        ) -> Result<CollectionEnd, CollectorError> {
            Ok(CollectionEnd::Collected(CollectionFindings::Files))
        }
    }

    static SINK: NoopReporter = NoopReporter::new();

    #[test]
    fn the_hop_from_the_collector_to_its_splitter_is_not_reported_as_a_channel() {
        let telemetry = Arc::new(RunTelemetry::new());

        let receiver = spawn_collector_thread(
            Box::new(EmptyCollector),
            ScratchFiles::new(Arc::from(Path::new("scratch")), 0),
            ChannelPolicy::Unbounded,
            &SINK,
            Arc::clone(&telemetry),
        );
        drop(receiver);

        assert_eq!(telemetry.snapshot().channels, Vec::<ChannelSnapshot>::new());
    }
}
