//! Where the host reaches the services of a stack: the ports the compose files publish them on.

use crate::service::Service;
use derive_more::Display;
use std::{
    env::var_os,
    net::{Ipv4Addr, SocketAddrV4},
    num::NonZeroU16,
    str::FromStr,
};
use thiserror::Error;

/// The ports a stack's services are published on, on `127.0.0.1`: each the one its environment
/// variable names, such as `BROKER_SUITE_ORION_PORT`, which the compose files read too, or the
/// service's default. Stacks published on ports of their own run side by side on one host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ServicePorts {
    /// Orion's.
    orion: u16,
    /// The recorder's.
    recorder: u16,
    /// The provider's.
    provider: u16,
    /// The Orion's without `-multiservice`.
    orion_single: u16,
    /// Andromeda's.
    ld: u16,
}

impl ServicePorts {
    /// The ports the environment names, each service's default where it names none.
    ///
    /// # Errors
    ///
    /// Returns [`PortError`] naming the first variable that holds no port.
    pub(crate) fn from_environment() -> Result<ServicePorts, PortError> {
        ServicePorts::reading(|variable| var_os(variable).map(|value| value.to_string_lossy().into_owned()))
    }

    /// The ports `lookup` gives for each service's variable, each service's default where it gives
    /// none.
    ///
    /// # Errors
    ///
    /// Returns [`PortError`] naming the first variable whose value is no port.
    pub(crate) fn reading(lookup: impl Fn(&'static str) -> Option<String>) -> Result<ServicePorts, PortError> {
        let port = |service: Service| match lookup(service.port_variable()) {
            None => Ok(service.default_port()),
            Some(text) => NonZeroU16::from_str(&text).map(NonZeroU16::get).map_err(|_| PortError {
                variable: service.port_variable(),
                text,
            }),
        };
        Ok(ServicePorts {
            orion: port(Service::Orion)?,
            recorder: port(Service::Recorder)?,
            provider: port(Service::Provider)?,
            orion_single: port(Service::OrionSingle)?,
            ld: port(Service::Ld)?,
        })
    }

    /// The port `service` is published on.
    pub(crate) const fn port(self, service: Service) -> u16 {
        match service {
            Service::Orion => self.orion,
            Service::Recorder => self.recorder,
            Service::Provider => self.provider,
            Service::OrionSingle => self.orion_single,
            Service::Ld => self.ld,
        }
    }

    /// Where the host reaches `service`.
    pub(crate) const fn origin(self, service: Service) -> Origin {
        Origin {
            address: SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port(service)),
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

/// A port variable whose value is no port.
#[derive(Debug, Error)]
#[error("the environment variable `{variable}` holds `{text}`, which is no port: a number from 1 to 65535")]
pub(crate) struct PortError {
    /// The variable.
    variable: &'static str,
    /// What it holds.
    text: String,
}

#[cfg(test)]
mod tests {
    use crate::{service::Service, service_ports::ServicePorts, stack::Stack, suite_folders::SuiteFolders};
    use pretty_assertions::assert_eq;
    use std::fs::read_to_string;
    use strum::IntoEnumIterator;

    #[test]
    fn without_a_variable_every_service_answers_on_its_default_port_of_the_loopback_interface() {
        let ports = ServicePorts::reading(|_| None).unwrap();
        let origins: Vec<String> = Service::iter().map(|service| ports.origin(service).to_string()).collect();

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
        assert_eq!(ports.origin(Service::Recorder).address().to_string(), "127.0.0.1:1027");
    }

    #[test]
    fn a_variable_publishes_its_service_on_the_port_it_names() {
        let ports = ServicePorts::reading(|variable| (variable == "BROKER_SUITE_ORION_PORT").then(|| "2026".to_owned())).unwrap();

        assert_eq!(ports.origin(Service::Orion).to_string(), "http://127.0.0.1:2026");
        assert_eq!(ports.origin(Service::Recorder).to_string(), "http://127.0.0.1:1027");
    }

    #[test]
    fn a_variable_that_holds_no_port_is_refused_naming_it() {
        for text in ["0", "70000", "port"] {
            let error = ServicePorts::reading(|variable| (variable == "BROKER_SUITE_LD_PORT").then(|| text.to_owned())).unwrap_err();

            assert_eq!(
                error.to_string(),
                format!("the environment variable `BROKER_SUITE_LD_PORT` holds `{text}`, which is no port: a number from 1 to 65535")
            );
        }
    }

    #[test]
    fn every_stack_publishes_each_service_on_the_port_its_variable_names() {
        for stack in Stack::every(&SuiteFolders::of_crate()).unwrap() {
            let [own, shared] = stack.compose_files();
            let compose = read_to_string(own).unwrap() + &read_to_string(shared).unwrap();
            for service in Service::iter() {
                let published = format!("\"127.0.0.1:${{{}:-{}}}:", service.port_variable(), service.default_port());

                assert!(compose.contains(&published), "{} does not publish the {service} as {published}", stack.name());
            }
        }
    }
}
