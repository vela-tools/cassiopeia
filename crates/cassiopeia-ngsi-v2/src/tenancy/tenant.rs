use derive_more::Display;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The most characters a tenant holds.
const MAX_LENGTH: usize = 50;

/// A tenant of an NGSI-v2 broker, the `Fiware-Service` a request names: 1 to 50 lowercase ASCII
/// letters, digits and underscores.
///
/// A broker keeps the entities of each tenant apart from every other tenant's. It reads a tenant in
/// lower case, so a tenant written with an upper-case letter would name another tenant than the one
/// its writer meant, and is refused.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Tenant(Box<str>);

/// Why a text is no tenant.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum TenantError {
    /// The text is empty or longer than 50 characters.
    #[error("a tenant is 1 to 50 characters, but '{tenant}' has {length}")]
    Length {
        /// The text.
        tenant: Box<str>,
        /// How many characters it has.
        length: usize,
    },

    /// The text holds an upper-case letter.
    #[error("the tenant '{tenant}' holds an upper-case letter, but a broker reads a tenant in lower case: write it '{lower}'")]
    UpperCase {
        /// The text.
        tenant: Box<str>,
        /// The text in lower case.
        lower: Box<str>,
    },

    /// The text holds a character other than an ASCII letter, a digit or `_`.
    #[error("the tenant '{tenant}' holds '{character}', but a tenant holds only lowercase ASCII letters, digits and `_`")]
    Character {
        /// The text.
        tenant: Box<str>,
        /// The first character a tenant cannot hold.
        character: char,
    },
}

impl Tenant {
    /// The tenant's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Tenant {
    type Error = TenantError;

    fn try_from(tenant: String) -> Result<Tenant, TenantError> {
        let length = tenant.chars().count();
        if length == 0 || length > MAX_LENGTH {
            return Err(TenantError::Length {
                tenant: tenant.into_boxed_str(),
                length,
            });
        }
        // The characters come before the case, so the lower-case text an upper-case tenant is told to
        // write is a tenant.
        if let Some(character) = tenant.chars().find(|character| !(character.is_ascii_alphanumeric() || *character == '_')) {
            return Err(TenantError::Character {
                tenant: tenant.into_boxed_str(),
                character,
            });
        }
        if tenant.chars().any(|character| character.is_ascii_uppercase()) {
            return Err(TenantError::UpperCase {
                lower: tenant.to_ascii_lowercase().into_boxed_str(),
                tenant: tenant.into_boxed_str(),
            });
        }
        Ok(Tenant(tenant.into_boxed_str()))
    }
}

#[cfg(test)]
mod tests {
    use crate::tenancy::tenant::{Tenant, TenantError};
    use pretty_assertions::assert_eq;

    fn tenant(text: &str) -> Result<Tenant, TenantError> {
        Tenant::try_from(text.to_owned())
    }

    #[test]
    fn a_tenant_is_lowercase_letters_digits_and_underscores() {
        for text in ["smartcity", "smart_city_1", &"a".repeat(50)] {
            assert_eq!(tenant(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn other_tenants_are_refused() {
        for text in ["", "smart-city", "smart city", "SmartCity", &"a".repeat(51)] {
            assert!(tenant(text).is_err(), "{text}");
        }
    }

    #[test]
    fn an_upper_case_tenant_is_refused_naming_the_lower_case_one() {
        let error = tenant("SmartCity").unwrap_err();

        assert_eq!(
            error.to_string(),
            "the tenant 'SmartCity' holds an upper-case letter, but a broker reads a tenant in lower case: write it 'smartcity'"
        );
    }

    #[test]
    fn an_upper_case_tenant_with_another_character_is_refused_for_the_character() {
        let error = tenant("Smart-City").unwrap_err();

        assert_eq!(
            error,
            TenantError::Character {
                tenant: "Smart-City".into(),
                character: '-',
            }
        );
    }

    #[test]
    fn a_tenant_serializes_as_its_text_and_is_checked_when_read() {
        assert_eq!(serde_json::to_string(&tenant("smartcity").unwrap()).unwrap(), r#""smartcity""#);
        assert_eq!(serde_json::from_str::<Tenant>(r#""smartcity""#).unwrap(), tenant("smartcity").unwrap());
        assert!(serde_json::from_str::<Tenant>(r#""Smart""#).is_err());
    }
}
