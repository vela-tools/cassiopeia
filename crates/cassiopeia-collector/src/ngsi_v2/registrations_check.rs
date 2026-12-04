use crate::{error::CollectorError, ngsi_v2::tenancy_headers::tenancy_headers, paced_requests::PacedRequests};
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    request::{registrations_answer::RegistrationsAnswer, registrations_request::registrations_request},
};

/// Asks `broker` whether it holds a registration of a context provider, and passes when it holds
/// none.
///
/// A broker that does not know `options=skipForwarding` forwards every query to the providers
/// registered with it, so a read without the option keeps to the broker's own entities only while
/// the tenant holds no registration. The request carries the input's headers and the tenant of the
/// broker's settings, and never the service paths of the read: a broker lists the registrations of
/// the first path that header names, compared exactly, while a query is forwarded to registrations
/// in every path it names and below a `/#` path, so the check asks for every registration of the
/// tenant. Like every request of a read, it is sent only while the run is not being stopped, once
/// its turn has come.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] when the tenant header cannot be written,
/// [`CollectorError::Interrupted`] once the run is being stopped, [`CollectorError::BrokerForwards`]
/// when the broker holds a registration, [`CollectorError::RegistrationsUnreadable`] for a body that
/// is no list of registrations, and every error [`PacedRequests::send`] returns, unchanged.
pub(crate) fn ensure_no_registrations(broker: &NgsiV2Broker, requests: &mut PacedRequests) -> Result<(), CollectorError> {
    let headers = tenancy_headers(broker.settings().tenant(), None)?;
    let request = registrations_request(broker.root());
    requests.stop().ensure_running()?;
    let fetched = requests.send(&request, &headers)?;
    match RegistrationsAnswer::from_body(fetched.bytes()) {
        Ok(RegistrationsAnswer::NoneHeld) => Ok(()),
        Ok(RegistrationsAnswer::Held) => Err(CollectorError::BrokerForwards { url: Box::new(request) }),
        Err(defect) => Err(CollectorError::RegistrationsUnreadable {
            url: Box::new(request),
            defect,
        }),
    }
}
