//! A service of the stack restarted while a command runs, and the time it did not answer, which a
//! run's retry rule is checked against.

use crate::{
    harness_error::{HarnessError, IoAction},
    load::Loader,
    service::Service,
    stack_client::StackClient,
};
use humantime::{format_duration, format_rfc3339_millis};
use std::{
    fs::OpenOptions,
    io::Write,
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

/// How often a restarted service is asked whether it answers again.
const POLL: Duration = Duration::from_millis(100);

/// How long a restarted service may take to answer again, which an Orion emulated on another
/// architecture needs.
const LONGEST_RESTART: Duration = Duration::from_secs(300);

/// The file of the trial's folder that logs every restart.
const RESTART_LOG: &str = "restarts.txt";

/// A time a restarted service did not answer: from before the restart was asked for to the first
/// answer after it, so every request the service could not answer falls within it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outage {
    /// The service restarted.
    pub(crate) service: Service,
    /// When the restart was asked for.
    pub(crate) from: SystemTime,
    /// When the service answered again.
    pub(crate) to: SystemTime,
}

/// The outages the restarts of one trial made, recorded by the steps that run beside a command and
/// read once it has ended.
#[derive(Debug, Default)]
pub(crate) struct Outages(Mutex<Vec<Outage>>);

impl Outages {
    /// Every outage recorded so far, in the order the restarts ended.
    pub(crate) fn recorded(&self) -> Result<Vec<Outage>, HarnessError> {
        // A copy is handed out, since the lock is released before the outages are checked.
        self.0.lock().map(|outages| outages.clone()).map_err(|_| HarnessError::ConcurrentPanicked)
    }

    /// Records `outage`.
    fn record(&self, outage: Outage) -> Result<(), HarnessError> {
        self.0
            .lock()
            .map(|mut outages| outages.push(outage))
            .map_err(|_| HarnessError::ConcurrentPanicked)
    }
}

/// Restarts `service` with `docker compose restart -t 0`, which stops it at once, waits until it
/// answers its health request again, and records and logs the time it did not answer.
pub(super) fn restart(loader: &Loader<'_>, service: Service) -> Result<(), HarnessError> {
    let from = SystemTime::now();
    // Without a grace period, so the service stops at once: Orion from 3.0.0, told to stop, still
    // answers a request it can no longer read from its database, with `200` and no entities, and
    // the shorter its stop, the fewer such answers. Orion's `/tmp` is a tmpfs in every stack, since
    // an Orion that did not stop cleanly leaves its PID file there and refuses to start again.
    loader.stack.run_compose(
        &format!("restart -t 0 {}", service.compose_name()),
        ["restart", "-t", "0", service.compose_name()],
    )?;
    wait_until_answering(loader.client, service)?;
    let outage = Outage {
        service,
        from,
        to: SystemTime::now(),
    };
    log(loader, &outage)?;
    loader.outages.record(outage)
}

/// Waits until `service` answers its health request with a success.
fn wait_until_answering(client: &StackClient, service: Service) -> Result<(), HarnessError> {
    let started = Instant::now();
    loop {
        let answered = client.health(service).is_ok_and(|answer| (200..300).contains(&answer.status));
        if answered {
            return Ok(());
        }
        if started.elapsed() > LONGEST_RESTART {
            return Err(HarnessError::ServiceNeverBack {
                service,
                waited: LONGEST_RESTART,
            });
        }
        sleep(POLL);
    }
}

/// Appends a line naming `outage` to the trial's log of restarts.
fn log(loader: &Loader<'_>, outage: &Outage) -> Result<(), HarnessError> {
    let path = loader.trial_folder.path().join(RESTART_LOG);
    let lasted = outage.to.duration_since(outage.from).unwrap_or_default();
    let line = format!(
        "{} did not answer from {} to {} ({})\n",
        outage.service,
        format_rfc3339_millis(outage.from),
        format_rfc3339_millis(outage.to),
        format_duration(Duration::from_millis(u64::try_from(lasted.as_millis()).unwrap_or(u64::MAX))),
    );
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| file.write_all(line.as_bytes()))
        .map_err(|source| HarnessError::Io {
            action: IoAction::Write,
            path,
            source,
        })
}
