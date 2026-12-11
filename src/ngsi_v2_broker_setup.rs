use crate::{
    build_info::default_user_agent,
    cli::{ngsi_v2::BrokerReadArgs, validation_error::CliValidationError},
    error::Result,
};
use cassiopeia_collector::downloader::Downloader;
use cassiopeia_common::max_body_size::MaxBodySize;
use cassiopeia_ngsi_v2::{
    api_root::ApiRoot,
    broker::NgsiV2Broker,
    settings::ngsi_v2_settings::NgsiV2Settings,
    tenancy::{service_paths::ServicePaths, tenancy_header::TenancyHeader},
};
use std::sync::atomic::AtomicBool;

/// A broker a command reads itself, and the downloader its requests are sent through.
pub struct CommandBroker {
    /// The broker, with the tenant and the service paths read.
    pub broker: NgsiV2Broker,
    /// The downloader, which sends the run's `User-Agent` and the `--input-header` values.
    pub downloader: Downloader,
}

/// The broker at `root` as a command reads it: in the tenant and the service paths `args` names,
/// every other setting at a run's default, through a downloader that sends the run's `User-Agent`
/// and the `--input-header` values with every request, reads no response body past the default
/// maximum, and stops waiting to retry once `shutdown` is set.
///
/// # Errors
///
/// Returns [`CliValidationError::TenancyInInputHeaders`] when an `--input-header` names
/// `Fiware-Service` or `Fiware-ServicePath`, which the command sends from `--tenant` and
/// `--service-path`, and [`CliValidationError::ServicePaths`] for service paths one request cannot
/// name.
pub fn command_broker(root: ApiRoot, args: &BrokerReadArgs, shutdown: &'static AtomicBool) -> Result<CommandBroker> {
    let headers = args.headers.request_headers();
    if let Some(header) = headers.iter().find_map(|header| TenancyHeader::named(header.name().as_str())) {
        return Err(CliValidationError::TenancyInInputHeaders { header }.into());
    }
    let service_paths = match args.service_paths.as_slice() {
        [] => None,
        // The set owns its paths, while the parsed command line keeps its own.
        paths => Some(ServicePaths::try_from(paths.to_vec()).map_err(CliValidationError::ServicePaths)?),
    };
    // The settings own the tenant, while the parsed command line keeps its own.
    let settings = NgsiV2Settings::builder().tenant(args.tenant.clone()).service_paths(service_paths).build();
    Ok(CommandBroker {
        broker: NgsiV2Broker::new(root, settings),
        downloader: Downloader::new(default_user_agent(), headers, MaxBodySize::default(), shutdown),
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::ngsi_v2::test_types_command::types_args,
        error::Error,
        ngsi_v2_broker_setup::{CommandBroker, command_broker},
        test_shutdown::RUNNING,
    };
    use cassiopeia_ngsi_v2::{
        settings::page_size::PageSize,
        tenancy::{service_path::ServicePath, tenant::Tenant},
    };
    use pretty_assertions::assert_eq;

    /// The broker `ngsi-v2 types` reads with `options` after an API root.
    fn broker(options: &[&str]) -> Result<CommandBroker, Error> {
        let args = types_args(&[&["https://orion.example.org/v2"], options].concat());
        command_broker(args.root.clone(), &args.broker, &RUNNING)
    }

    #[test]
    fn the_broker_reads_the_tenancy_given_at_the_default_page_size() {
        let CommandBroker { broker, .. } = broker(&["--tenant", "smartcity", "--service-path", "/Madrid/#"]).unwrap();

        let settings = broker.settings();
        assert_eq!(broker.root().to_string(), "https://orion.example.org/v2");
        assert_eq!(settings.tenant().map(Tenant::as_str), Some("smartcity"));
        assert_eq!(
            settings
                .service_paths()
                .map(|paths| paths.as_slice().iter().map(ServicePath::as_str).collect::<Vec<_>>()),
            Some(vec!["/Madrid/#"])
        );
        assert_eq!(settings.page_size(), PageSize::default());
    }
}
