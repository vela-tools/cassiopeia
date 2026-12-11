//! What the collectors' tests share: a shutdown flag nobody sets, a URL that read a secret from the
//! environment, a collector run to its end in a scratch folder of its own, the snapshot it wrote, and
//! a failure as a diagnostic shows it.

use crate::{collection_end::CollectionEnd, collector::Collector, error::CollectorError, scratch_files::ScratchFiles};
use cassiopeia_common::{
    channel::{ChannelPolicy, channel},
    environment::{
        secret::{Secret, Secrets},
        variable_name::VariableName,
    },
    masked_url::MaskedUrl,
    signal::Signal,
};
use cassiopeia_ir::payload::{CollectedPayload, FilePayload};
use secrecy::SecretString;
use serde_json::Value;
use std::{error::Error, fs, str::FromStr, sync::atomic::AtomicBool};
use tempfile::TempDir;
use url::Url;

/// A shutdown flag never set, as in a run nobody stops.
pub(crate) static RUNNING: AtomicBool = AtomicBool::new(false);

/// Wraps `url`, which carries `value`, as a URL that read `value` from the variable `name`.
pub(crate) fn reading(url: &str, name: &str, value: &str) -> MaskedUrl {
    let mut secrets = Secrets::new();
    secrets.insert(Secret::new(VariableName::from_str(name).unwrap(), &SecretString::from(value)));
    MaskedUrl::with_secrets(Url::parse(url).unwrap(), secrets)
}

/// Runs `collector` in a scratch folder of its own, returning how its collection ended, every
/// payload it sent, and the scratch folder, which holds what it wrote until it is dropped.
pub(crate) fn collect_to_end<C: Collector>(collector: Box<C>) -> (Result<CollectionEnd, CollectorError>, Vec<FilePayload>, TempDir) {
    let scratch = TempDir::new().unwrap();
    let (sender, receiver) = channel(ChannelPolicy::Unbounded);
    let result = collector.collect(ScratchFiles::new(scratch.path().into(), 0), sender);
    let payloads = receiver
        .iter()
        .filter_map(|signal| match signal {
            Signal::Data(CollectedPayload::File(payload)) => Some(payload),
            Signal::Data(CollectedPayload::Bytes(_)) | Signal::Start | Signal::Stop | Signal::Error(_) | Signal::Meta(_) => None,
        })
        .collect();
    (result, payloads, scratch)
}

/// The lines of the one snapshot `payloads` holds, each read as JSON.
pub(crate) fn snapshot_lines(payloads: Vec<FilePayload>) -> Vec<Value> {
    let [payload] = <[FilePayload; 1]>::try_from(payloads).unwrap();
    let text = fs::read_to_string(payload.path()).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// Renders `error` and its whole cause chain, the way a diagnostic shows it.
pub(crate) fn rendered(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(link) = cause {
        text.push_str(" / ");
        text.push_str(&link.to_string());
        cause = link.source();
    }
    text
}
