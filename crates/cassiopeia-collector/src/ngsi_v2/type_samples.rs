//! A few entities of each of some entity types a broker holds, for a command that writes first
//! mappings from them: no run makes these requests.
//!
//! The sample of a type is the first page of a current read of that type alone, of the size the
//! command asks for: the type's oldest entities, as the broker orders them by creation time, for a
//! broker offers no other order. It keeps a read's rules, so a broker a run reads is one a
//! sample reads: a broker that refuses `options=skipForwarding` is asked for its registrations before
//! the sample's request without the option, and after it. A sample is one page, seeks nothing and
//! writes no snapshot.

use crate::{
    error::CollectorError,
    ngsi_v2::{
        broker_requests::BrokerRequests,
        forwarding_negotiation::{ensure_kept_to_own_entities, first_page},
        tenancy_headers::tenancy_headers,
    },
};
use cassiopeia_ngsi_v2::{
    paging::entity_page::PageEntity,
    request::{entities_request::entities_request, read_span::ReadSpan},
    selection::{entity_type_name::EntityTypeName, read_selection::Selection},
    settings::page_size::PageSize,
};
use serde_json::{Map, Value};

/// The sample of each type of `types` the broker of `requests` holds, in the order of `types`: up to
/// `size` of its entities in the tenant and the service paths of the broker's settings, each as the
/// broker served it. `size` is the sample's own, apart from the page size of the settings, which a
/// listing of the types made through the same `requests` pages by.
///
/// Each type is asked for as a read of it alone asks for its first page, through `requests`, with
/// the tenancy headers of the broker's settings. A type is an [`EntityTypeName`], so no request asks
/// for two types, or for every type, in its place.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] when a tenancy header cannot be written, and every
/// error a read's first page and its registrations checks return, each naming its request: a request
/// that keeps failing, a body that is no page of entities, and a broker that refuses the option and
/// holds a registration.
pub fn sample_types(requests: &mut BrokerRequests<'_>, types: &[EntityTypeName], size: PageSize) -> Result<Vec<Vec<Map<String, Value>>>, CollectorError> {
    types.iter().map(|entity_type| sample_type(requests, entity_type, size)).collect()
}

/// The sample of up to `size` entities of the type `entity_type`, each as the broker served it.
///
/// # Errors
///
/// Returns every error [`sample_types`] returns.
fn sample_type(requests: &mut BrokerRequests<'_>, entity_type: &EntityTypeName, size: PageSize) -> Result<Vec<Map<String, Value>>, CollectorError> {
    let broker = requests.broker;
    let settings = broker.settings();
    // The selection owns its type, while the caller keeps the types it samples.
    let selection = Selection::of_type(settings, entity_type.clone());
    let headers = tenancy_headers(settings.tenant(), selection.service_paths())?;
    let span = ReadSpan::Created;
    let position = span.first_position();
    let (guard, page) = first_page(broker, &mut requests.requests, &headers, span.key(), |guard| {
        entities_request(broker.root(), &selection, &span, &position, size, guard)
    })?;
    ensure_kept_to_own_entities(guard, broker, &mut requests.requests)?;
    Ok(page.into_entities().into_iter().map(PageEntity::into_served).collect())
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CollectorError,
        ngsi_v2::{
            broker_requests::BrokerRequests,
            test_collection::{MockBroker, NO_REGISTRATION, ONE_REGISTRATION, checked_read, madrid_air, selected_request, test_downloader, without_the_option},
            type_samples::sample_types,
            types_listing::list_types,
        },
        test_collection::RUNNING,
    };
    use cassiopeia_common::request_header::{RequestHeader, RequestHeaders};
    use cassiopeia_ngsi_v2::{broker::NgsiV2Broker, selection::entity_type_name::EntityTypeName, settings::page_size::PageSize};
    use http::StatusCode;
    use mockito::{Matcher, Mock};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value};
    use std::str::FromStr;

    /// The types of `madrid-air`, in the order a broker lists them.
    const TYPES: [&str; 3] = ["AirQualityObserved", "Alert", "Device"];

    /// What a broker that holds `madrid-air` answers the first request of a listing of its types with.
    const MADRID_AIR_TYPES: &str = include_str!("../../../cassiopeia-pipeline/tests/fixtures/ngsi-v2/madrid-air-types.json");

    /// The path and query of the request that samples up to `limit` entities of `entity_type`.
    fn sample_request(entity_type: &str, limit: u16) -> String {
        selected_request(&format!("type={entity_type}&"), None, None, 0, limit)
    }

    /// The entities of `madrid-air` of the type `entity_type`, in the order created.
    fn of_type(entity_type: &str) -> Vec<Value> {
        madrid_air().into_iter().filter(|entity| entity["type"] == entity_type).collect()
    }

    /// The samples of up to two entities of the types `types` that `broker` serves, with the
    /// settings `settings` and the request headers `headers`, in a command nobody stops.
    fn sampled(broker: &MockBroker, settings: &str, headers: RequestHeaders, types: &[&str]) -> Result<Vec<Vec<Map<String, Value>>>, CollectorError> {
        let broker = NgsiV2Broker::new(broker.root(), serde_json::from_str(settings).unwrap());
        let types: Vec<EntityTypeName> = types.iter().map(|name| EntityTypeName::try_from((*name).to_owned()).unwrap()).collect();
        sample_types(
            &mut BrokerRequests::new(&broker, test_downloader(headers, &RUNNING), &RUNNING),
            &types,
            PageSize::of::<2>(),
        )
    }

    /// `samples`, each entity as its JSON value.
    fn values(samples: Vec<Vec<Map<String, Value>>>) -> Vec<Vec<Value>> {
        samples.into_iter().map(|sample| sample.into_iter().map(Value::Object).collect()).collect()
    }

    #[test]
    fn each_type_is_sampled_by_the_first_request_of_a_read_of_it_alone() {
        let mut broker = MockBroker::new();
        for entity_type in TYPES {
            broker.serves(&sample_request(entity_type, 2), &of_type(entity_type));
        }

        let samples = sampled(&broker, "{}", RequestHeaders::default(), &TYPES).unwrap();

        assert_eq!(broker.requests(), TYPES.map(|entity_type| sample_request(entity_type, 2)));
        assert_eq!(values(samples), TYPES.map(of_type));
    }

    #[test]
    fn a_listing_and_then_one_sample_per_type_go_through_one_set_of_requests_in_order() {
        let mut broker = MockBroker::new();
        broker.serves_text("/v2/types?limit=1000", MADRID_AIR_TYPES);
        for entity_type in TYPES {
            broker.serves(&sample_request(entity_type, 2), &of_type(entity_type));
        }
        let ngsi_v2 = NgsiV2Broker::new(broker.root(), serde_json::from_str("{}").unwrap());
        let mut requests = BrokerRequests::new(&ngsi_v2, test_downloader(RequestHeaders::default(), &RUNNING), &RUNNING);

        let listed = list_types(&mut requests).unwrap();
        let types: Vec<EntityTypeName> = listed
            .iter()
            .map(|listed| EntityTypeName::try_from(listed.entity_type().as_str().to_owned()).unwrap())
            .collect();
        sample_types(&mut requests, &types, PageSize::of::<2>()).unwrap();

        assert_eq!(
            broker.requests(),
            [
                vec!["/v2/types?limit=1000".to_owned()],
                TYPES.map(|entity_type| sample_request(entity_type, 2)).to_vec()
            ]
            .concat()
        );
    }

    #[test]
    fn a_broker_that_refuses_the_option_and_holds_a_registration_is_not_sampled() {
        let mut broker = MockBroker::new();
        let request = sample_request("Device", 2);
        broker.refuses_the_option(&request);
        broker.lists_registrations(&[ONE_REGISTRATION]);
        let unasked = broker.server().mock("GET", without_the_option(&request).as_str()).expect(0).create();

        let error = sampled(&broker, "{}", RequestHeaders::default(), &["Device"]).unwrap_err();

        unasked.assert();
        assert!(matches!(&error, CollectorError::BrokerForwards { .. }), "{error:?}");
    }

    #[test]
    fn a_sample_asks_for_its_own_size_whatever_the_page_size_of_the_settings() {
        let mut broker = MockBroker::new();
        broker.serves(&sample_request("Device", 2), &of_type("Device"));

        sampled(&broker, r#"{"pageSize": 7}"#, RequestHeaders::default(), &["Device"]).unwrap();

        assert_eq!(broker.requests(), [sample_request("Device", 2)]);
    }

    #[test]
    fn a_broker_that_refuses_the_option_costs_four_requests_per_type() {
        let mut broker = MockBroker::new();
        let mut expected = Vec::new();
        for entity_type in TYPES {
            let request = sample_request(entity_type, 2);
            broker.refuses_the_option(&request);
            broker.serves(&without_the_option(&request), &of_type(entity_type));
            expected.extend(checked_read(&request, &[without_the_option(&request)]));
        }
        broker.lists_registrations(&[NO_REGISTRATION; 6]);

        let samples = sampled(&broker, "{}", RequestHeaders::default(), &TYPES).unwrap();

        assert_eq!(broker.requests(), expected);
        assert_eq!(values(samples), TYPES.map(of_type));
    }

    #[test]
    fn every_sample_carries_the_tenancy_and_the_command_s_headers() {
        let required = vec![
            ("fiware-service", Matcher::Exact("smartcity".to_owned())),
            ("fiware-servicepath", Matcher::Exact("/Madrid/#".to_owned())),
            ("x-auth-token", Matcher::Exact("t".to_owned())),
        ];
        let mut broker = MockBroker::requiring(required);
        let pages: Vec<_> = TYPES
            .iter()
            .map(|entity_type| broker.serves(&sample_request(entity_type, 2), &of_type(entity_type)))
            .collect();
        let headers = RequestHeaders::new(vec![RequestHeader::from_str("X-Auth-Token: t").unwrap()]);

        sampled(&broker, r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#"]}"#, headers, &TYPES).unwrap();

        pages.iter().for_each(Mock::assert);
    }

    #[test]
    fn a_sample_request_that_keeps_failing_names_its_url_and_status() {
        let mut broker = MockBroker::new();
        let request = sample_request("Device", 2);
        let failing = broker.answers_in_turn(&request, &[(500, ""), (500, ""), (500, "")]);

        let error = sampled(&broker, "{}", RequestHeaders::default(), &["Device"]).unwrap_err();

        failing.assert();
        assert!(
            matches!(&error, CollectorError::HttpStatus { url, status, .. } if url.to_string() == format!("{}{}", broker.root(), request.trim_start_matches("/v2")) && *status == StatusCode::INTERNAL_SERVER_ERROR),
            "{error:?}"
        );
    }
}
