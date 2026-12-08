//! The tenants a trial writes to and reads from.

use crate::{placeholders::Placeholders, scenario_id::ScenarioId};
use derive_more::{AsRef, Display};
use serde::Deserialize;
use thiserror::Error;

/// The most characters a tenant holds, for Orion and for Cassiopeia's `tenant` alike.
const MAX_TENANT_LENGTH: usize = 50;

/// A tenant of a broker, sent as `Fiware-Service`: 1 to 50 lowercase letters, digits and `_`.
#[derive(Debug, Display, AsRef, Clone, PartialEq, Eq, Hash)]
#[as_ref(str)]
pub(crate) struct Tenant(String);

impl Tenant {
    /// The tenant a scenario's trial owns: `bs` and the scenario's id in lowercase, such as `bsa02`.
    pub(crate) fn of_scenario(id: ScenarioId) -> Tenant {
        Tenant(format!("bs{}", id.to_string().to_lowercase()))
    }

    /// The name of the broker's database of the tenant: `orion-<tenant>`.
    pub(crate) fn database(&self) -> String {
        format!("orion-{}", self.0)
    }
}

impl TryFrom<String> for Tenant {
    type Error = TenantError;

    fn try_from(text: String) -> Result<Tenant, TenantError> {
        let legal =
            !text.is_empty() && text.len() <= MAX_TENANT_LENGTH && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if legal { Ok(Tenant(text)) } else { Err(TenantError { text }) }
    }
}

/// A text that is no tenant.
#[derive(Debug, Error)]
#[error("`{text}` is no tenant, which is 1 to 50 lowercase letters, digits and `_`")]
pub(crate) struct TenantError {
    /// The text read.
    text: String,
}

/// The tenant a step writes to, as a scenario names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub(crate) enum TenantChoice {
    /// The trial's own tenant, when the scenario names none.
    #[default]
    Trial,
    /// The broker's default tenant, written `-` as the cursor commands show it: no `Fiware-Service`.
    BrokerDefault,
    /// A tenant named by a text that may hold placeholders, such as `{tenant}x`.
    Named(String),
}

impl From<String> for TenantChoice {
    fn from(text: String) -> TenantChoice {
        if text == "-" {
            TenantChoice::BrokerDefault
        } else {
            TenantChoice::Named(text)
        }
    }
}

impl TenantChoice {
    /// The tenant chosen, or `None` for the broker's default tenant.
    pub(crate) fn resolve(&self, trial: &Tenant, placeholders: &Placeholders) -> Result<Option<Tenant>, TenantError> {
        match self {
            // A trial's tenant is built by the harness, never read from a scenario, so it is copied
            // rather than borrowed into a value every request owns.
            TenantChoice::Trial => Ok(Some(trial.clone())),
            TenantChoice::BrokerDefault => Ok(None),
            TenantChoice::Named(text) => Tenant::try_from(placeholders.expand(text)).map(Some),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        scenario_id::ScenarioId,
        tenant::{Tenant, TenantChoice},
    };
    use pretty_assertions::assert_eq;
    use std::str::FromStr;

    #[test]
    fn a_trial_s_tenant_is_its_scenario_id_in_lowercase_after_bs() {
        let tenant = Tenant::of_scenario(ScenarioId::from_str("A02").unwrap());

        assert_eq!((tenant.to_string(), tenant.database()), ("bsa02".to_owned(), "orion-bsa02".to_owned()));
    }

    #[test]
    fn a_tenant_with_an_upper_case_letter_or_a_dash_is_refused() {
        assert!(Tenant::try_from("Bsa02".to_owned()).is_err());
        assert!(Tenant::try_from("bs-a02".to_owned()).is_err());
        assert!(Tenant::try_from(String::new()).is_err());
        assert!(Tenant::try_from("a".repeat(51)).is_err());
    }

    #[test]
    fn a_dash_names_the_broker_s_default_tenant() {
        assert_eq!(TenantChoice::from("-".to_owned()), TenantChoice::BrokerDefault);
        assert_eq!(TenantChoice::from("{tenant}x".to_owned()), TenantChoice::Named("{tenant}x".to_owned()));
    }
}
