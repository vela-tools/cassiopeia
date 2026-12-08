//! A registration of a context provider.

use crate::{
    broker_traits::TraitName,
    harness_error::HarnessError,
    load::Loader,
    request_expectation::HttpMethod,
    service::Service,
    stack_client::StackRequest,
    step::RegistrationStep,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// Creates the step's registration, with `legacyForwarding: true` in its `provider` on a broker that
/// forwards only `NGSIv1` and refuses a registration without it.
pub(super) fn register(loader: &Loader<'_>, step: &RegistrationStep) -> Result<(), HarnessError> {
    let mut body = loader.placeholders.expand_members(&step.body);
    if loader.stack.traits().holds(TraitName::LegacyForwarding)
        && let Some(Value::Object(provider)) = body.get_mut("provider")
    {
        provider.insert("legacyForwarding".to_owned(), Value::Bool(true));
    }
    let tenancy = loader.tenancy(&step.tenant, step.service_path.as_ref())?;
    let request = StackRequest {
        service: Service::Orion,
        method: HttpMethod::Post,
        path: "/v2/registrations",
        tenancy: &tenancy,
        headers: &BTreeMap::new(),
        body: Some(&body),
    };
    loader.client.send(&request)?.successful("creating a registration")?;
    Ok(())
}
