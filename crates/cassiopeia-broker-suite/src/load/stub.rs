//! Stub mappings set on the recorder or the provider.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    service::Service,
    step::{StubStep, StubTarget},
    wiremock::add_stub,
};
use serde_json::{Map, Value, json};

/// Sets the step's stub mapping. On the recorder the mapping answers only requests that carry the
/// trial's tenant, so the other trials' requests are still proxied to the broker.
pub(super) fn set(loader: &Loader<'_>, step: &StubStep) -> Result<(), HarnessError> {
    let mut mapping = loader.placeholders.expand_members(&step.mapping);
    let service = match step.on {
        StubTarget::Recorder => {
            let request = mapping.entry("request").or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(request) = request {
                let headers = request.entry("headers").or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(headers) = headers {
                    headers.insert("Fiware-Service".to_owned(), json!({ "equalTo": loader.tenant.as_ref() }));
                }
            }
            Service::Recorder
        }
        StubTarget::Provider => Service::Provider,
    };
    add_stub(loader.client, service, loader.tenant, mapping)
}
