use crate::{
    completion::drain_completion,
    controller::RunController,
    error::{PipelineError, Result},
    input_config::InputConfig,
    lane_failure::LaneEndings,
    pipeline::Pipeline,
    pipeline_stage::PipelineStage,
    scheduled_run::ScheduledRun,
    stages::{
        collector::{lane_collector, spawn_collector_thread},
        expander::spawn_expander_thread,
        ingestor::spawn_ingestor_bank,
        profiler::{create_profiler, spawn_profiler_thread},
        resolver::spawn_resolver_thread,
        stage_env::StageEnv,
    },
};
use cassiopeia_collector::{
    downloader::Downloader,
    scratch_files::ScratchFiles,
    sensorthings::{cursor_cycle::CursorCycle, unread_check::UnreadCheck},
};
use cassiopeia_common::{
    signal::Signal,
    stage::Stage,
    telemetry::{channel_boundary::ChannelBoundary, run::RunTelemetry},
};
use cassiopeia_expander::{expander::Expander, generic::GenericExpander, router::MappingRouter};
use cassiopeia_ir::source_position::SourcePosition;
use cassiopeia_mapping::template::resolver::TemplateResolver;
use cassiopeia_resolver::{entity_source::EntitySource, fragment_resolver::FragmentResolver};
use std::{sync::Arc, thread::spawn};

/// One input lane as a cycle runs it: its configuration, the router its records are expanded
/// through, and, for an incremental read, the cursor it resumes from and leaves its update in.
pub(crate) struct CycleLane<'a> {
    /// The lane's configuration.
    pub(crate) input: &'a InputConfig,
    /// The router the lane's records are expanded through.
    pub(crate) router: MappingRouter,
    /// The cursor of an incremental read; `None` for any other lane.
    pub(crate) cursor: Option<CursorCycle>,
    /// Whether a SensorThings lane checks its server for `MultiDatastreams` it reads none of.
    pub(crate) unread_check: UnreadCheck,
    /// The files in the attempt's scratch folder the lane's collector writes what it downloads to.
    pub(crate) scratch: ScratchFiles,
}

impl Pipeline {
    /// Runs every input lane and merges its fragments into the store, returning the number of unique
    /// entities the store holds afterwards.
    ///
    /// The lane of an incremental input resumes from the positions of its cursor and leaves its
    /// update in the cursor's slot.
    ///
    /// The lanes run concurrently, so when several fail, which fails first in time depends on how
    /// their threads are scheduled. The phase reports the failure of the first lane in manifest
    /// order that fails, as soon as every lane before it has ended, so the same inputs fail a cycle
    /// with the same error on every run.
    ///
    /// # Errors
    ///
    /// Returns the failure of the first lane in manifest order that fails, and otherwise the
    /// resolver's typed [`PipelineError`] when the sink reports a fragment could not be resolved.
    pub(crate) fn run_phase1(
        &self,
        lanes: Vec<CycleLane<'_>>,
        template_resolver: &TemplateResolver,
        fragment_resolver: &FragmentResolver,
        run: &ScheduledRun,
        controller: &Arc<dyn RunController>,
        telemetry: Arc<RunTelemetry>,
    ) -> Result<u64> {
        let batch_size = self.config.handoff_size();
        let channel_policy = self.config.channel_policy;
        let num_inputs = lanes.len();
        let env = StageEnv {
            channel_policy,
            reporter: self.context.reporter,
            controller: controller.clone(),
            telemetry,
        };

        // Every lane merges into one channel governed by the selected memory policy; it is the
        // resolver's intake, fed by every lane's expander bridge.
        let (shared_tx, shared_rx) = env.channel(Some(ChannelBoundary::between(Stage::Expander, Stage::Resolver)));
        let _ = shared_tx.send(Signal::Meta(run.meta.clone()));
        let mut endings = LaneEndings::default();

        // Every lane's mappings, each followed by the synthetic entities it declares, are registered in
        // the order of the manifest before any lane starts, so they take their ids, and the mappings
        // joined onto one entity their order, in that order whichever lane's records reach the
        // resolver first.
        for lane in &lanes {
            for mapping in lane.router.mappings() {
                let own = mapping.own_entities();
                let synthetic = mapping.entities().iter().filter(|template| template.declarer().is_some());
                for template in own.chain(synthetic) {
                    fragment_resolver.register(template, &lane.input.variables);
                }
            }
        }

        // A lane's place in the manifest heads the position of every record it reads, so the records
        // of an earlier input come first wherever their order decides an outcome.
        for (
            lane_index,
            CycleLane {
                input,
                router,
                cursor,
                unread_check,
                scratch,
            },
        ) in (0_u32..).zip(lanes)
        {
            // The lane's collector splitter, profiler and expander each hold a handle on its failure
            // path, so the lane counts as ended only once all three have.
            let failure = endings.open();
            let ingestor_bank = spawn_ingestor_bank(
                &input.mapping_binding,
                self.output.temporal,
                batch_size,
                channel_policy,
                self.context.reporter,
                &env.telemetry,
            );

            let downloader = Downloader::new(
                self.config.default_user_agent.clone(),
                // The lane configuration is borrowed and reused every cycle, so the downloader owns a copy.
                input.headers.clone(),
                self.context.shutdown,
            );
            let collector = lane_collector(
                &input.source,
                cursor,
                unread_check,
                input.format_override,
                run.start,
                downloader,
                self.context.shutdown,
            );
            let collector_rx = spawn_collector_thread(collector, scratch, channel_policy, self.context.reporter, Arc::clone(&env.telemetry));

            let profiler = create_profiler(
                input.format_override,
                // The lane configuration is borrowed and reused every cycle, so the profiler owns a copy.
                input.dialect.clone(),
                collector_rx,
                channel_policy,
                failure.clone(),
                self.context.reporter,
                Arc::clone(&env.telemetry),
            );
            spawn_profiler_thread(profiler, ingestor_bank.routes, failure.clone(), Arc::clone(&env.telemetry));

            // The lane keeps its variables for the next cycle, so the expander takes its own handle on
            // the shared map.
            let expander: Box<dyn Expander> = Box::new(GenericExpander::new(router, template_resolver.clone(), input.variables.clone()));
            // Each lane's expander writes its fragments straight onto the shared resolver intake, so
            // no per-lane channel or bridge thread sits between the expander and the resolver.
            spawn_expander_thread(
                expander,
                ingestor_bank.output_rx,
                shared_tx.clone(),
                failure,
                batch_size,
                SourcePosition::first_of(lane_index),
                &env,
            );
        }

        // Drop the original sender so the shared channel closes once every lane bridge finishes.
        drop(shared_tx);

        let resolver_rx = spawn_resolver_thread(fragment_resolver.clone(), shared_rx, num_inputs, env);

        // The resolver's completion is drained on a thread of its own while the lanes are waited for
        // in manifest order, so a bounded completion channel never holds the resolver, and through it
        // the lanes, back.
        let resolved = spawn(move || drain_completion(resolver_rx));
        endings.first_failure()?;
        resolved.join().map_err(|_| PipelineError::StagePanic {
            stage: PipelineStage::ResolverSink,
        })??;

        Ok(fragment_resolver.get_unique_entity_count().unwrap_or(0))
    }
}
