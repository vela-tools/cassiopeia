//! Stub mappings set on the recorder or the provider, and removed again.

use crate::{
    harness_error::HarnessError,
    load::Loader,
    step::{StubStep, StubTarget},
    wiremock::{add_stub, remove_stubs},
};
use serde_json::{Map, Value, json};

/// Sets the step's stub mapping. On the recorder the mapping answers only requests that carry the
/// trial's tenant, so the other trials' requests are still proxied to the broker.
pub(super) fn set(loader: &Loader<'_>, step: &StubStep) -> Result<(), HarnessError> {
    let mut mapping = loader.placeholders.expand_members(&step.mapping);
    match step.on {
        StubTarget::Recorder => {
            let request = mapping.entry("request").or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(request) = request {
                let headers = request.entry("headers").or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(headers) = headers {
                    headers.insert("Fiware-Service".to_owned(), json!({ "equalTo": loader.tenant.as_ref() }));
                }
            }
        }
        StubTarget::Provider => {}
    }
    add_stub(loader.client, step.on.service(), loader.tenant, mapping)
}

/// Removes every stub mapping the trial set on `on`.
pub(super) fn remove(loader: &Loader<'_>, on: StubTarget) -> Result<(), HarnessError> {
    remove_stubs(loader.client, on.service(), loader.tenant)
}
