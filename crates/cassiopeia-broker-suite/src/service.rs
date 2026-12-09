//! The services of a stack and where each answers.

use derive_more::Display;
use serde::Deserialize;
use std::net::{Ipv4Addr, SocketAddrV4};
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
    /// The port the service is published on, on `127.0.0.1`.
    pub(crate) const fn port(self) -> u16 {
        match self {
            Service::Orion => 1026,
            Service::Recorder => 1027,
            Service::Provider => 1028,
            Service::OrionSingle => 1029,
            Service::Ld => 1056,
        }
    }

    /// Where the host reaches the service.
    pub(crate) const fn origin(self) -> Origin {
        Origin {
            address: SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port()),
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

/// The origin of a service published on the host's loopback interface, such as
/// `http://127.0.0.1:1026`.
#[derive(Debug, Display, Clone, Copy, PartialEq, Eq)]
#[display("http://{address}")]
pub(crate) struct Origin {
    address: SocketAddrV4,
}

impl Origin {
    /// The host and port of the origin, such as `127.0.0.1:1026`, for a URL a scenario writes
    /// around them.
    pub(crate) const fn address(self) -> SocketAddrV4 {
        self.address
    }
}

/// Where Orion reaches the provider inside the stack's network: `WireMock`'s own port.
pub(crate) const PROVIDER_IN_NETWORK: &str = "http://provider:8080";

#[cfg(test)]
mod tests {
    use crate::service::Service;
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    #[test]
    fn every_service_answers_on_its_own_port_of_the_loopback_interface() {
        let origins: Vec<String> = Service::iter().map(|service| service.origin().to_string()).collect();

        assert_eq!(
            origins,
            [
                "http://127.0.0.1:1026",
                "http://127.0.0.1:1027",
                "http://127.0.0.1:1028",
                "http://127.0.0.1:1029",
                "http://127.0.0.1:1056",
            ]
        );
        assert_eq!(Service::Recorder.origin().address().to_string(), "127.0.0.1:1027");
    }
}
