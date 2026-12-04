use strum::{Display, EnumIter, IntoEnumIterator, IntoStaticStr};

/// A request header that names where in a broker a request reads: the tenant, or the service
/// paths.
///
/// A read sends each from its settings, never from an input's `headers`: the snapshot's header and
/// every record name the tenant and the paths a read named, and a header set by hand would reach the
/// broker while neither knew of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumIter, IntoStaticStr)]
pub enum TenancyHeader {
    /// The tenant, `Fiware-Service`.
    #[strum(serialize = "Fiware-Service")]
    FiwareService,
    /// The service paths, `Fiware-ServicePath`.
    #[strum(serialize = "Fiware-ServicePath")]
    FiwareServicePath,
}

impl TenancyHeader {
    /// The header's name, as NGSI-v2 writes it. A header name is read in any case.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.into()
    }

    /// The member of the `ngsiV2` settings that names what this header would.
    #[must_use]
    pub const fn setting(self) -> &'static str {
        match self {
            TenancyHeader::FiwareService => "tenant",
            TenancyHeader::FiwareServicePath => "servicePaths",
        }
    }

    /// The tenancy header `name` is, in any case, or `None` for any other header.
    #[must_use]
    pub fn named(name: &str) -> Option<TenancyHeader> {
        TenancyHeader::iter().find(|header| header.name().eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use crate::tenancy::tenancy_header::TenancyHeader;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_tenancy_header_names_the_setting_that_replaces_it() {
        assert_eq!(TenancyHeader::FiwareService.name(), "Fiware-Service");
        assert_eq!(TenancyHeader::FiwareService.setting(), "tenant");
        assert_eq!(TenancyHeader::FiwareServicePath.name(), "Fiware-ServicePath");
        assert_eq!(TenancyHeader::FiwareServicePath.setting(), "servicePaths");
    }

    #[test]
    fn a_tenancy_header_is_named_in_any_case() {
        assert_eq!(TenancyHeader::named("Fiware-Service"), Some(TenancyHeader::FiwareService));
        assert_eq!(TenancyHeader::named("fiware-servicepath"), Some(TenancyHeader::FiwareServicePath));
        assert_eq!(TenancyHeader::named("FIWARE-SERVICE"), Some(TenancyHeader::FiwareService));
    }

    #[test]
    fn any_other_header_is_no_tenancy_header() {
        for name in ["X-Auth-Token", "Fiware-Services", "Fiware-Correlator", ""] {
            assert_eq!(TenancyHeader::named(name), None, "{name}");
        }
    }
}
