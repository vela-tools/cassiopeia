use crate::{downloader::Downloader, paced_requests::PacedRequests, stop_check::StopCheck};
use cassiopeia_common::masked_url::MaskedUrl;
use cassiopeia_ngsi_v2::broker::NgsiV2Broker;
use std::sync::atomic::AtomicBool;

/// The requests one command sends one broker itself, outside any run: one at a time, through one
/// downloader, which sends the command's headers and retries a failed request, at least the `delay`
/// of the broker's settings apart, and only while the command is not being stopped.
///
/// A command that asks a broker for several things, as a listing of its types and then a sample of
/// each, asks for them all through one, so its requests share one pacing and one stop check.
pub struct BrokerRequests<'b> {
    /// The broker asked.
    pub(crate) broker: &'b NgsiV2Broker,
    /// The requests, paced and stopped as a read's.
    pub(crate) requests: PacedRequests,
}

impl<'b> BrokerRequests<'b> {
    /// The requests a command sends `broker` through `downloader`, which end once `shutdown` is set.
    #[must_use]
    pub fn new(broker: &'b NgsiV2Broker, downloader: Downloader, shutdown: &'static AtomicBool) -> BrokerRequests<'b> {
        // The stop check names the root, while the broker keeps its own. An API root reads no secret
        // from the environment.
        let source = MaskedUrl::plain(broker.root().url().clone());
        BrokerRequests {
            broker,
            requests: PacedRequests::new(downloader, broker.settings().delay(), StopCheck::new(source, shutdown)),
        }
    }
}
