use crate::{
    error::PipelineError,
    lane_failure::LaneFailure,
    pipeline_stage::PipelineStage,
    stages::{
        batch_sink_report::report_sink,
        lost_object_report::lost_object_diagnostic,
        skipped_records::SkippedRecords,
        stage_env::StageEnv,
        unreadable_expiry_report::unreadable_expiry_diagnostic,
        unresolved_link_report::unresolved_link_diagnostic,
    },
};
use cassiopeia_common::{
    batch::Batch,
    channel::{ChannelReceiver, ChannelSender},
    signal::Signal,
    stage::Stage,
    telemetry::run::RunTelemetry,
};
use cassiopeia_diagnostic::severity::Severity;
use cassiopeia_expander::{error::ExpanderError, expander::Expander, expansion_losses::ExpansionLosses};
use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, record::Record, source_position::SourcePosition};
use cassiopeia_reporter::guard::StageGuard;
use execution_time::ExecutionTime;
use std::{mem, ops::ControlFlow, thread::spawn};

/// The fragment channel produced by the expander stage.
type FragmentSender = ChannelSender<Signal<Batch<Mapped<Fragment>>, PipelineError>>;

/// Accumulates expanded fragments and hands them onto the shared resolver intake a batch at a time.
///
/// One record can expand into several fragments, so the batch the expander emits is not the batch it
/// received; this buffers across records until the configured size is reached.
struct FragmentEmitter<'a> {
    tx: &'a FragmentSender,
    batch_size: usize,
    pending: Batch<Mapped<Fragment>>,
}

impl<'a> FragmentEmitter<'a> {
    /// Creates an emitter that flushes every `batch_size` fragments.
    fn new(tx: &'a FragmentSender, batch_size: usize) -> FragmentEmitter<'a> {
        FragmentEmitter {
            tx,
            batch_size,
            pending: Batch::with_capacity(batch_size),
        }
    }

    /// Accepts one entity's fragment, flushing whenever the batch fills.
    fn accept(&mut self, fragment: Mapped<Fragment>, stage: &StageGuard, run: &RunTelemetry) -> ControlFlow<()> {
        self.pending.push(fragment);
        if self.pending.len() >= self.batch_size {
            self.flush(stage, run)?;
        }
        ControlFlow::Continue(())
    }

    /// Hands whatever has accumulated downstream, counting it once.
    fn flush(&mut self, stage: &StageGuard, run: &RunTelemetry) -> ControlFlow<()> {
        if self.pending.is_empty() {
            return ControlFlow::Continue(());
        }
        let batch = mem::replace(&mut self.pending, Batch::with_capacity(self.batch_size));
        let count = batch.count();
        if stage.measure_output_wait(|| self.tx.send(Signal::Data(batch)).is_ok()) {
            stage.inc_by(count);
            run.add_fragments_created(count);
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    }
}

/// Spawns the expander for one lane. It owns the boxed expander outright (a single thread drives it,
/// so no lock is needed) and counts both ingested records and emitted fragments as it runs.
///
/// The lane's records arrive here in the order the input read them, so this one thread is where each
/// record is given its place in the source: the lane's first record stands at `first` and every
/// later one at the next position. Every fragment carries its record's position on to the stages
/// that run in parallel.
///
/// Fragments are written straight onto the shared resolver intake channel (`tx`, one clone per lane),
/// so every lane merges into the resolver with no intermediate per-lane channel or bridge thread.
///
/// An entity that fails to expand, or a record that no mapping is bound to, is registered as a stage
/// warning and not written, so one bad entity costs neither the other entities of its record nor the
/// lane. The refusals are grouped by reason and reported once each with a count,
/// rather than surfacing as an anonymous tally. An entity `expiresAt` that resolves to text no
/// instant reads is dropped from the fragments and named beside the refusals, counted the same way,
/// and so is a relationship whose source, or whose synthetic entity's identity, failed to render:
/// the entity still publishes, so nothing downstream can tell the member was ever meant to be there.
/// Cancellation, upstream termination, or a lost downstream channel stops processing.
///
/// A failure of the lane's ingestor arrives here, as the lane's last stage, and is reported through
/// the lane's `failure` path rather than onto the shared intake, so the cycle can report the failures
/// of its lanes in manifest order. The thread holds its handle on the path until it ends, after
/// every ingestor of the lane, so the lane counts as ended only then.
pub(crate) fn spawn_expander_thread(
    expander: Box<dyn Expander>,
    receiver: ChannelReceiver<Signal<Batch<Record>, PipelineError>>,
    tx: FragmentSender,
    failure: LaneFailure,
    batch_size: usize,
    first: SourcePosition,
    env: &StageEnv,
) {
    let reporter = env.reporter;
    let controller = env.controller.clone();
    let telemetry = env.telemetry.clone();

    spawn(move || {
        let ingestor_time = ExecutionTime::start();
        let expander_time = ExecutionTime::start();
        let ingestor_stage = reporter
            .enter_stage(Box::new(PipelineStage::Ingestor), ingestor_time)
            .with_telemetry(telemetry.start_stage(Stage::Ingestor));
        let expander_stage = reporter
            .enter_stage(Box::new(PipelineStage::Expander), expander_time)
            .with_telemetry(telemetry.start_stage(Stage::Expander));

        if tx.send(Signal::Start).is_err() {
            return;
        }

        let mut emitter = FragmentEmitter::new(&tx, batch_size);
        let mut next = first;

        // The wait belongs to the expander: it is the consumer of the ingestor's records. The
        // ingestor stage's own input wait is measured where it waits for a payload to ingest.
        while let Ok(signal) = expander_stage.measure_input_wait(|| receiver.recv()) {
            if controller.should_cancel() {
                break;
            }
            match signal {
                Signal::Data(records) => {
                    let count = records.count();
                    ingestor_stage.received(count);
                    ingestor_stage.inc_by(count);
                    expander_stage.received(count);

                    // The service span covers expansion only; the handoff onto the resolver intake
                    // is output wait, measured inside the emitter.
                    let service = expander_stage.service_span();
                    let losses = ExpansionLosses::new();
                    let records = Vec::from(records);
                    let batch_first = next;
                    next = batch_first.advanced(records.len());
                    let results = expander.expand_batch(records, batch_first, &losses);
                    drop(service);

                    let mut skipped = SkippedRecords::<_, ExpanderError>::new();
                    let mut broken = false;
                    for result in results {
                        match result {
                            Ok(fragment) => {
                                if emitter.accept(fragment, &expander_stage, &telemetry).is_break() {
                                    broken = true;
                                    break;
                                }
                            }
                            Err(error) => skipped.record(error),
                        }
                    }
                    let mut warnings = skipped.total();
                    if !skipped.is_empty() {
                        skipped.report(reporter, Severity::Warning);
                    }
                    warnings += report_sink(reporter, losses.expiries, unreadable_expiry_diagnostic);
                    warnings += report_sink(reporter, losses.links, unresolved_link_diagnostic);
                    warnings += report_sink(reporter, losses.objects, lost_object_diagnostic);
                    if warnings > 0 {
                        expander_stage.warn_inc_by(warnings);
                        telemetry.add_warnings(warnings);
                    }
                    if broken {
                        return;
                    }
                }
                Signal::Stop => break,
                Signal::Error(error) => failure.report(error),
                Signal::Meta(meta) => {
                    if tx.send(Signal::Meta(meta)).is_err() {
                        return;
                    }
                }
                Signal::Start => {}
            }
        }

        // The lane ends mid-batch whenever its fragment count is not a multiple of the batch size.
        let _ = emitter.flush(&expander_stage, &telemetry);

        let _ = tx.send(Signal::Stop);
    });
}
