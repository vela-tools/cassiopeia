//! A request a scenario sends to the stack, and what its answer must be.

use crate::{load::Loader, mismatch::Mismatch, request_step::RequestStep, stack_client::StackRequest, trial_failure::TrialCause};
use serde_json::Value;
use std::collections::BTreeSet;

/// Sends the step's request and checks its answer: its status, and the entities it must hold.
pub(crate) fn send_checked(loader: &Loader<'_>, step: &RequestStep) -> Result<(), TrialCause> {
    let tenancy = loader.tenancy(&step.tenant, step.service_path.as_ref())?;
    let path = loader.placeholders.expand(&step.path);
    let headers = step
        .headers
        .iter()
        // The request owns its headers, whose values are expanded anew.
        .map(|(name, value)| (name.clone(), loader.placeholders.expand(value)))
        .collect();
    let body = step.body.as_ref().map(|body| loader.placeholders.expand_value(body));
    let request = StackRequest {
        service: step.target,
        method: step.method,
        path: &path,
        tenancy: &tenancy,
        headers: &headers,
        body: body.as_ref(),
    };
    let answer = loader.client.send(&request)?;
    if answer.status != step.status {
        return Err(Mismatch::AnswerStatus {
            url: answer.url,
            expected: step.status,
            found: answer.status,
            body: answer.body,
        }
        .into());
    }
    let Some(holds) = &step.holds else {
        return Ok(());
    };
    let entities = answer.json()?;
    let ids: BTreeSet<&str> = entities
        .as_array()
        .map(|entities| entities.iter().filter_map(|entity| entity.get("id").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    if holds.admits(&ids) {
        return Ok(());
    }
    Err(Mismatch::AnswerIds {
        url: answer.url,
        // The failure outlives the step it reports.
        expected: holds.clone(),
        found: ids.into_iter().collect::<Vec<_>>().join(", "),
    }
    .into())
}
