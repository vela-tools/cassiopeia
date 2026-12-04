use cassiopeia_ngsi_v2::{api_root::ApiRoot, tenancy::tenant::Tenant};
use derive_more::Display;

/// The broker and the tenant a cursor keeps the read position of: its API root, and the tenant read,
/// or none for the broker's default tenant.
///
/// A position is true only for the entities of one tenant of one broker, so a store records both
/// when it is created, and refuses to be opened for any other.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
#[display("{} of '{root}'", tenant_words(tenant.as_ref()))]
pub struct BrokerTenant {
    /// The broker's API root.
    root: ApiRoot,
    /// The tenant read; none for the broker's default tenant.
    tenant: Option<Tenant>,
}

impl BrokerTenant {
    /// The tenant `tenant`, or the default tenant when none is given, of the broker at `root`.
    #[must_use]
    pub const fn new(root: ApiRoot, tenant: Option<Tenant>) -> BrokerTenant {
        BrokerTenant { root, tenant }
    }

    /// The broker's API root.
    #[must_use]
    pub const fn root(&self) -> &ApiRoot {
        &self.root
    }

    /// The tenant read, or `None` for the broker's default tenant.
    #[must_use]
    pub const fn tenant(&self) -> Option<&Tenant> {
        self.tenant.as_ref()
    }
}

/// The words that name the tenant `tenant`, or the default tenant for none.
fn tenant_words(tenant: Option<&Tenant>) -> String {
    tenant.map_or_else(|| "the default tenant".to_owned(), |tenant| format!("the tenant '{tenant}'"))
}

#[cfg(test)]
mod tests {
    use crate::broker_tenant::BrokerTenant;
    use cassiopeia_ngsi_v2::{api_root::ApiRoot, tenancy::tenant::Tenant};
    use pretty_assertions::assert_eq;
    use url::Url;

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    #[test]
    fn a_broker_tenant_names_its_tenant_or_the_default_one_and_its_root() {
        let named = BrokerTenant::new(root(), Some(Tenant::try_from("smartcity".to_owned()).unwrap()));
        let default = BrokerTenant::new(root(), None);

        assert_eq!(named.to_string(), "the tenant 'smartcity' of 'https://h.example/v2'");
        assert_eq!(default.to_string(), "the default tenant of 'https://h.example/v2'");
    }
}
