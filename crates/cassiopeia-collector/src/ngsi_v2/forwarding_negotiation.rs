use crate::{
    error::CollectorError,
    ngsi_v2::{page_read::read_page, registrations_check::ensure_no_registrations},
    paced_requests::PacedRequests,
};
use cassiopeia_common::request_header::RequestHeaders;
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    paging::entity_page::EntityPage,
    request::{error_answer::ErrorAnswer, forwarding_guard::ForwardingGuard, registrations_request::registrations_request, seek_key::SeekKey},
};
use http::StatusCode;
use url::Url;

/// The first page of a read of `broker` that seeks by `key`, and how every later request of the read
/// keeps to the broker's own entities. `first` is the read's first request, kept to the broker's own
/// entities as the guard it is given says.
///
/// The first request sends `options=skipForwarding`. A broker that answers it knows the option on
/// every later request too. A broker that refuses it as an option it does not know is older than
/// Orion 3.1.0: it is asked for its registrations, and when it holds none, the first request is sent
/// again without the option, and so is every later one. Only the first request is read for that
/// refusal.
///
/// # Errors
///
/// Returns every error [`read_page`] returns, a refusal of the option excepted, and every error
/// [`ensure_no_registrations`] returns, except that a registrations request that failed, or was
/// answered with no list of registrations, fails as [`CollectorError::RegistrationsUnlisted`].
pub(crate) fn first_page(
    broker: &NgsiV2Broker,
    requests: &mut PacedRequests,
    headers: &RequestHeaders,
    key: SeekKey,
    first: impl Fn(ForwardingGuard) -> Url,
) -> Result<(ForwardingGuard, EntityPage), CollectorError> {
    match read_page(requests, first(ForwardingGuard::SkipForwarding), headers, key) {
        Ok(page) => Ok((ForwardingGuard::SkipForwarding, page)),
        Err(error) if refuses_skip_forwarding(&error) => {
            ensure_no_registrations(broker, requests).map_err(|failure| unlisted(broker, failure))?;
            let page = read_page(requests, first(ForwardingGuard::NoRegistrations), headers, key)?;
            Ok((ForwardingGuard::NoRegistrations, page))
        }
        Err(error) => Err(error),
    }
}

/// Passes when a read of `broker` made under `guard` keeps to the broker's own entities once its
/// last page has been read: a read that sent `options=skipForwarding` always, and one that did not
/// while the broker still holds no registration, so a registration made during the read fails it.
///
/// # Errors
///
/// Returns every error [`ensure_no_registrations`] returns, unchanged: a registrations request that
/// fails now fails as any request of the read does.
pub(crate) fn ensure_kept_to_own_entities(guard: ForwardingGuard, broker: &NgsiV2Broker, requests: &mut PacedRequests) -> Result<(), CollectorError> {
    match guard {
        ForwardingGuard::SkipForwarding => Ok(()),
        ForwardingGuard::NoRegistrations => ensure_no_registrations(broker, requests),
    }
}

/// `failure` of the registrations check made before a read's first page, as the read reports it: a
/// request that failed, once its attempts were spent or its answer asked for too long a wait to be
/// asked again, a redirect that was not followed, or a body that is no list of registrations means
/// the broker's registrations cannot be listed. Any other failure is reported unchanged, a body
/// larger than an input may read among them, since its own failure says what to change.
fn unlisted(broker: &NgsiV2Broker, failure: CollectorError) -> CollectorError {
    match failure {
        reason @ (CollectorError::Http { .. }
        | CollectorError::HttpStatus { .. }
        | CollectorError::RetryAfterTooLong { .. }
        | CollectorError::RedirectRefused { .. }
        | CollectorError::RegistrationsUnreadable { .. }) => CollectorError::RegistrationsUnlisted {
            url: Box::new(registrations_request(broker.root())),
            reason: Box::new(reason),
        },
        other @ (CollectorError::ClientInit { .. }
        | CollectorError::BodyTooLarge { .. }
        | CollectorError::BodyUnstored { .. }
        | CollectorError::Io { .. }
        | CollectorError::SnapshotHeaderTooLong { .. }
        | CollectorError::ChannelClosed
        | CollectorError::Interrupted { .. }
        | CollectorError::CursorWithheld { .. }
        | CollectorError::LinkLoop { .. }
        | CollectorError::NextLink { .. }
        | CollectorError::PageUnreadable { .. }
        | CollectorError::NgsiV2Page { .. }
        | CollectorError::BrokerForwards { .. }
        | CollectorError::RegistrationsUnlisted { .. }
        | CollectorError::NgsiV2TypesUnreadable { .. }
        | CollectorError::NgsiV2TypesUnpaged { .. }
        | CollectorError::TenancyHeader { .. }
        | CollectorError::InvalidFileExtension { .. }) => other,
    }
}

/// Whether `error` is a broker's `400` that refuses an `options` value it does not know: a broker
/// older than Orion 3.1.0 answers `options=skipForwarding` so.
fn refuses_skip_forwarding(error: &CollectorError) -> bool {
    matches!(
        error,
        CollectorError::HttpStatus { status, body, .. }
            if *status == StatusCode::BAD_REQUEST && ErrorAnswer::read(body.bytes()).is_some_and(|answer| answer.refuses_an_option())
    )
}
