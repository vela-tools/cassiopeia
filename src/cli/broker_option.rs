use cassiopeia_ngsi_v2::tenancy::tenancy_header::TenancyHeader;
use strum::Display;

/// A flag only a read of a broker takes, which a command that reads a broker itself names in its
/// refusals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub enum BrokerOption {
    /// The tenant read.
    #[strum(serialize = "--tenant")]
    Tenant,
    /// A service path read.
    #[strum(serialize = "--service-path")]
    ServicePath,
    /// A header sent with every request.
    #[strum(serialize = "--input-header")]
    InputHeader,
    /// The most entities `ngsi-v2 scaffold` asks for of each type.
    #[strum(serialize = "--sample")]
    Sample,
}

impl BrokerOption {
    /// The flag that names what the tenancy header `header` names.
    #[must_use]
    pub const fn of_header(header: TenancyHeader) -> BrokerOption {
        match header {
            TenancyHeader::FiwareService => BrokerOption::Tenant,
            TenancyHeader::FiwareServicePath => BrokerOption::ServicePath,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::broker_option::BrokerOption;
    use cassiopeia_ngsi_v2::tenancy::tenancy_header::TenancyHeader;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_flag_is_written_as_the_command_line_writes_it() {
        assert_eq!(
            [BrokerOption::Tenant, BrokerOption::ServicePath, BrokerOption::InputHeader, BrokerOption::Sample].map(|option| option.to_string()),
            ["--tenant", "--service-path", "--input-header", "--sample"]
        );
    }

    #[test]
    fn a_tenancy_header_is_named_by_the_flag_that_sends_it() {
        assert_eq!(BrokerOption::of_header(TenancyHeader::FiwareService), BrokerOption::Tenant);
        assert_eq!(BrokerOption::of_header(TenancyHeader::FiwareServicePath), BrokerOption::ServicePath);
    }
}
