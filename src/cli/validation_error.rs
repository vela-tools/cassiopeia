use crate::cli::broker_option::BrokerOption;
use cassiopeia_ngsi_v2::tenancy::{service_paths::ServicePathsError, tenancy_header::TenancyHeader};
use thiserror::Error;

/// A failure raised while validating command-line arguments that clap cannot enforce on its own.
#[derive(Debug, Error)]
pub enum CliValidationError {
    /// `--context url` was given without `--context-url`.
    #[error("--context-url is required when --context is url")]
    MissingContextUrl,

    /// `--context local` was given without `--context-file`.
    #[error("--context-file is required when --context is local")]
    MissingContextFile,

    /// `--writer context-broker` was given without `--broker-url`.
    #[error("--broker-url is required when --writer is context-broker")]
    MissingBrokerUrl,

    /// `map` was given neither `--input` nor `--manifest`.
    #[error("--input is required unless --manifest is given")]
    MissingInput,

    /// `map` was given neither `--mapping` nor `--manifest`.
    #[error("--mapping is required unless --manifest is given")]
    MissingMapping,

    /// `mapping migrate` was given neither a mapping nor `--manifest`.
    #[error("a MAPPING or --manifest is required")]
    MissingMigrationSource,

    /// A command that reads a broker itself was given service paths one request cannot name: more
    /// than ten, or one path twice.
    #[error("the paths given with --service-path cannot be named by one request")]
    ServicePaths(#[source] ServicePathsError),

    /// A command that reads a broker itself was given a header with `--input-header` that the
    /// command sends from a flag of its own, which would reach the broker twice.
    #[error("--input-header names '{header}', which the command sends from {flag}: give it with {flag}", flag = BrokerOption::of_header(*header))]
    TenancyInInputHeaders {
        /// The header given.
        header: TenancyHeader,
    },

    /// `ngsi-v2 scaffold` was given a flag of a broker read beside a snapshot, which is read as it
    /// was collected, as a manifest refuses an `ngsiV2` block beside a local `source`.
    #[error("{option} reads a broker, but the source is a snapshot, which is read as it was collected")]
    BrokerOptionWithSnapshot {
        /// The flag given.
        option: BrokerOption,
    },
}

#[cfg(test)]
mod tests {
    use crate::cli::{broker_option::BrokerOption, validation_error::CliValidationError};
    use cassiopeia_ngsi_v2::tenancy::tenancy_header::TenancyHeader;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_tenancy_header_given_as_an_input_header_names_the_flag_that_sends_it() {
        assert_eq!(
            CliValidationError::TenancyInInputHeaders {
                header: TenancyHeader::FiwareServicePath
            }
            .to_string(),
            "--input-header names 'Fiware-ServicePath', which the command sends from --service-path: give it with --service-path"
        );
    }

    #[test]
    fn a_broker_flag_beside_a_snapshot_is_named() {
        assert_eq!(
            CliValidationError::BrokerOptionWithSnapshot { option: BrokerOption::Sample }.to_string(),
            "--sample reads a broker, but the source is a snapshot, which is read as it was collected"
        );
    }
}
