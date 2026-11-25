use cassiopeia_ngsi_ld::entity::invalid_uri::InvalidUri;
use std::result;
use thiserror::Error;

/// Failures that can arise while building or reading Cassiopeia's intermediate representation.
#[derive(Debug, Error)]
pub enum IrError {
    /// JSON (de)serialization of an intermediate value failed.
    #[error("An intermediate value could not be (de)serialized")]
    SerializationError(#[from] serde_json::Error),

    /// A URI failed to validate.
    #[error("A URI could not be validated")]
    Uri(#[from] InvalidUri),
}

/// Shorthand for a `Result` whose error is [`IrError`].
pub type Result<T> = result::Result<T, IrError>;

#[cfg(test)]
mod tests {
    use crate::error::IrError;
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;

    #[test]
    fn a_uri_validation_failure_converts_into_the_typed_variant() {
        let parse_error = "not-a-uri".parse::<NgsiLdUri>().expect_err("must reject");
        let error: IrError = parse_error.into();
        assert!(matches!(error, IrError::Uri(_)));
    }

    #[test]
    fn a_serde_failure_converts_into_the_serialization_variant() {
        let serde_error = serde_json::from_str::<i32>("not json").expect_err("must reject");
        let error: IrError = serde_error.into();
        assert!(matches!(error, IrError::SerializationError(_)));
    }
}
