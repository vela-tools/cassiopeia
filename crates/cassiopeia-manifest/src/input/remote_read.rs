use cassiopeia_ngsi_v2::broker::NgsiV2Broker;
use cassiopeia_sensorthings::service::SensorThingsService;

/// The server a remote input of a known API reads, and how it reads it. An input reads at most one,
/// chosen by its format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteRead {
    /// A SensorThings API server, read by a remote `format: "sensorthings"` input.
    SensorThings(SensorThingsService),
    /// An NGSI-v2 broker, read by a remote `format: "ngsi-v2"` input.
    NgsiV2(NgsiV2Broker),
}
