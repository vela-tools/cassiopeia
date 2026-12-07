//! The entity types a broker holds, listed page by page for a command that shows them: no run makes
//! this request.
//!
//! A broker orders the types by name and serves no other order to seek by, so the listing pages by
//! offset, and a type created or removed while it is listed can be repeated or missed. The listing
//! is a view of the broker, not a read of it: it has no page limit and writes no snapshot.

use crate::{downloader::Downloader, error::CollectorError, ngsi_v2::tenancy_headers::tenancy_headers, paced_requests::PacedRequests, stop_check::StopCheck};
use cassiopeia_common::masked_url::MaskedUrl;
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    request::types_request::types_request,
    types_listing::{listed_type::ListedType, types_page::read_types_page},
};
use std::sync::atomic::AtomicBool;

/// Lists the entity types `broker` holds in the tenant and the service paths of its settings, in the
/// broker's order, each with the number of its entities and the types of its attributes.
///
/// Every request is sent as a read's requests are: through `downloader`, which sends the input's
/// headers and retries a failed request, with the tenancy headers of the broker's settings, at least
/// the settings' `delay` apart, and only while `shutdown` is not set. The listing asks for pages of
/// the settings' page size, from the first, and ends at the first page that holds fewer types.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] when a tenancy header cannot be written,
/// [`CollectorError::Interrupted`] once the listing is being stopped,
/// [`CollectorError::NgsiV2TypesUnreadable`] for a body that is no list of entity types, and every
/// error the downloader returns for a request, which names its URL, unchanged.
pub fn list_types(broker: &NgsiV2Broker, downloader: Downloader, shutdown: &'static AtomicBool) -> Result<Vec<ListedType>, CollectorError> {
    let settings = broker.settings();
    let headers = tenancy_headers(settings.tenant(), settings.service_paths())?;
    // The stop check names the root, while the broker keeps its own. An API root reads no secret from
    // the environment.
    let source = MaskedUrl::plain(broker.root().url().clone());
    let mut requests = PacedRequests::new(downloader, settings.delay(), StopCheck::new(source, shutdown));
    let page_size = settings.page_size();
    let mut listed = Vec::new();
    let mut offset = 0;
    loop {
        let request = types_request(broker.root(), page_size, offset);
        requests.stop().ensure_running()?;
        let fetched = requests.send(&request, &headers)?;
        let page = read_types_page(fetched.bytes()).map_err(|defect| CollectorError::NgsiV2TypesUnreadable {
            url: Box::new(request),
            defect,
        })?;
        let last = page.len() < usize::from(page_size.get());
        listed.extend(page);
        if last {
            return Ok(listed);
        }
        offset += u64::from(page_size.get());
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CollectorError,
        ngsi_v2::{
            test_collection::{MockBroker, test_downloader},
            types_listing::list_types,
        },
        test_collection::RUNNING,
    };
    use cassiopeia_common::request_header::RequestHeaders;
    use cassiopeia_ngsi_v2::{broker::NgsiV2Broker, types_listing::listed_type::ListedType};
    use http::StatusCode;
    use mockito::{Matcher, Mock};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::ops::Range;

    /// A list of the entity types `names`, each with one entity and the attribute `name` of the type
    /// `Text`, as a broker answers with it.
    fn types_page(names: &[String]) -> String {
        Value::Array(
            names
                .iter()
                .map(|name| json!({"type": name, "attrs": {"name": {"types": ["Text"]}}, "count": 1}))
                .collect(),
        )
        .to_string()
    }

    /// The entity types numbered by `range`, such as `T0007`, named so they sort as they are
    /// numbered.
    fn names(range: Range<usize>) -> Vec<String> {
        range.map(|index| format!("T{index:04}")).collect()
    }

    /// Lists the types `broker` holds, with the settings `settings` and no input headers.
    fn listed(broker: &MockBroker, settings: &str) -> Result<Vec<ListedType>, CollectorError> {
        let broker = NgsiV2Broker::new(broker.root(), serde_json::from_str(settings).unwrap());
        list_types(&broker, test_downloader(RequestHeaders::default(), &RUNNING), &RUNNING)
    }

    /// The name of every type of `listed`, in order.
    fn listed_names(listed: &[ListedType]) -> Vec<String> {
        listed.iter().map(|listed| listed.entity_type().to_string()).collect()
    }

    #[test]
    fn a_full_page_of_types_is_followed_by_the_next_offset() {
        let mut broker = MockBroker::new();
        let pages = [
            broker.serves_text("/v2/types?limit=1000", &types_page(&names(0..1000))),
            broker.serves_text("/v2/types?limit=1000&offset=1000", &types_page(&names(1000..1001))),
        ];

        let listed = listed(&broker, "{}").unwrap();

        pages.iter().for_each(Mock::assert);
        assert_eq!(broker.requests(), ["/v2/types?limit=1000", "/v2/types?limit=1000&offset=1000"]);
        assert_eq!(listed_names(&listed), names(0..1001));
    }

    #[test]
    fn types_pages_by_offset() {
        let mut broker = MockBroker::new();
        broker.serves_text("/v2/types?limit=2", &types_page(&names(0..2)));
        broker.serves_text("/v2/types?limit=2&offset=2", &types_page(&names(2..3)));

        let listed = listed(&broker, r#"{"pageSize": 2}"#).unwrap();

        assert_eq!(broker.requests(), ["/v2/types?limit=2", "/v2/types?limit=2&offset=2"]);
        assert_eq!(listed_names(&listed), names(0..3));
    }

    #[test]
    fn a_broker_without_types_is_asked_once() {
        let mut broker = MockBroker::new();
        broker.serves_text("/v2/types?limit=1000", "[]");

        let listed = listed(&broker, "{}").unwrap();

        assert_eq!(broker.requests(), ["/v2/types?limit=1000"]);
        assert_eq!(listed, []);
    }

    #[test]
    fn a_types_request_that_keeps_failing_names_its_url_and_status() {
        let mut broker = MockBroker::new();
        let failing = broker.answers_in_turn("/v2/types?limit=1000", &[(500, ""), (500, ""), (500, "")]);

        let error = listed(&broker, "{}").unwrap_err();

        failing.assert();
        assert!(
            matches!(&error, CollectorError::HttpStatus { url, status, .. } if url.to_string() == format!("{}/types?limit=1000", broker.root()) && *status == StatusCode::INTERNAL_SERVER_ERROR),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!("'{}/types?limit=1000' answered 500 Internal Server Error", broker.root())
        );
    }

    #[test]
    fn a_types_answer_that_is_no_list_fails_naming_the_request() {
        let mut broker = MockBroker::new();
        broker.serves_text("/v2/types?limit=1000", "<html>");

        let error = listed(&broker, "{}").unwrap_err();

        assert!(
            matches!(&error, CollectorError::NgsiV2TypesUnreadable { url, .. } if url.as_str() == format!("{}/types?limit=1000", broker.root())),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!("'{}/types?limit=1000' answered with no list of entity types", broker.root())
        );
    }

    #[test]
    fn the_tenant_and_the_service_paths_of_the_settings_are_sent_with_each_request() {
        let mut broker = MockBroker::requiring(vec![
            ("fiware-service", Matcher::Exact("smartcity".to_owned())),
            ("fiware-servicepath", Matcher::Exact("/Madrid/#".to_owned())),
        ]);
        broker.serves_text("/v2/types?limit=1000", &types_page(&names(0..1)));

        let listed = listed(&broker, r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#"]}"#).unwrap();

        assert_eq!(listed_names(&listed), names(0..1));
    }
}
