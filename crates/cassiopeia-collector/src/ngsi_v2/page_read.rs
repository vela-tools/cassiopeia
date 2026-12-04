use crate::{error::CollectorError, paced_requests::PacedRequests};
use cassiopeia_common::request_header::RequestHeaders;
use cassiopeia_ngsi_v2::{paging::entity_page::EntityPage, request::seek_key::SeekKey};
use url::Url;

/// Requests the page at `request` with `headers` beside the input's own, while the run is not being
/// stopped and once its turn has come, and reads its body as the page of a read that seeks by `key`.
///
/// # Errors
///
/// Returns [`CollectorError::Interrupted`] once the run is being stopped, every error
/// [`PacedRequests::send`] returns, and [`CollectorError::NgsiV2Page`] for a body that is no page of
/// entities.
pub(crate) fn read_page(requests: &mut PacedRequests, request: Url, headers: &RequestHeaders, key: SeekKey) -> Result<EntityPage, CollectorError> {
    requests.stop().ensure_running()?;
    let fetched = requests.send(&request, headers)?;
    EntityPage::from_body(fetched.bytes(), key).map_err(|defect| CollectorError::NgsiV2Page {
        url: Box::new(request),
        defect,
    })
}
