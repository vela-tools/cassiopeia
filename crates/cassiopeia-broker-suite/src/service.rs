//! The services of a stack and where each answers.

use serde::Deserialize;
use strum::EnumIter;

/// A service of a stack, as the compose files name it and the scenarios refer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, strum::Display, EnumIter)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub(crate) enum Service {
    /// The Orion of the stack's release, run with `-multiservice`.
    Orion,
    /// `WireMock` proxying every request to `orion` and keeping a journal of them.
    Recorder,
    /// `WireMock` answering the queries a broker forwards to a registered context provider.
    Provider,
    /// A second Orion on the same MongoDB, without `-multiservice`.
    OrionSingle,
    /// Andromeda, the NGSI-LD broker, under the compose profile `ld`.
    Ld,
}

impl Service {
    /// The port the service is published on, on `127.0.0.1`, unless its variable names another.
    pub(crate) const fn default_port(self) -> u16 {
        match self {
            Service::Orion => 1026,
            Service::Recorder => 1027,
            Service::Provider => 1028,
            Service::OrionSingle => 1029,
            Service::Ld => 1056,
        }
    }

    /// The environment variable that names the port the service is published on, which the compose
    /// files and the harness both read.
    pub(crate) const fn port_variable(self) -> &'static str {
        match self {
            Service::Orion => "BROKER_SUITE_ORION_PORT",
            Service::Recorder => "BROKER_SUITE_RECORDER_PORT",
            Service::Provider => "BROKER_SUITE_PROVIDER_PORT",
            Service::OrionSingle => "BROKER_SUITE_ORION_SINGLE_PORT",
            Service::Ld => "BROKER_SUITE_LD_PORT",
        }
    }

    /// The path of a request that answers once the service is up.
    pub(crate) const fn health_path(self) -> &'static str {
        match self {
            Service::Orion | Service::OrionSingle => "/version",
            Service::Recorder | Service::Provider => "/__admin/health",
            Service::Ld => "/ngsi-ld/v1/types",
        }
    }

    /// The placeholder that stands for the service's origin once output is normalised.
    pub(crate) const fn normalised(self) -> &'static str {
        match self {
            Service::Orion => "<orion>",
            Service::Recorder => "<recorder>",
            Service::Provider => "<provider>",
            Service::OrionSingle => "<orion-single>",
            Service::Ld => "<ld>",
        }
    }

    /// The service's name in the compose files.
    pub(crate) const fn compose_name(self) -> &'static str {
        match self {
            Service::Orion => "orion",
            Service::Recorder => "recorder",
            Service::Provider => "provider",
            Service::OrionSingle => "orion-single",
            Service::Ld => "andromeda",
        }
    }
}

/// Where Orion reaches the provider inside the stack's network: `WireMock`'s own port.
pub(crate) const PROVIDER_IN_NETWORK: &str = "http://provider:8080";
