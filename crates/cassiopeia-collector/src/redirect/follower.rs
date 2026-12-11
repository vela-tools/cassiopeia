use crate::{
    error::CollectorError,
    redirect::{
        public_resolver::{NoPublicAddress, PublicResolver},
        refusal::RedirectRefusal,
        step::{Headers, Leg, MAX_REDIRECTS, Step, next_step},
    },
};
use cassiopeia_common::{masked_url::MaskedUrl, request_header::RequestHeaders, user_agent::UserAgent};
use http::StatusCode;
use reqwest::{
    blocking::{Client, ClientBuilder, Response},
    header::LOCATION,
    redirect::Policy,
};
use std::{borrow::Cow, error::Error, iter::successors, sync::Arc};
use tracing::debug;
use url::Url;

/// The statuses that redirect a `GET` to the URL their `Location` names (RFC 9110 section 15.4).
const REDIRECTING: [StatusCode; 5] = [
    StatusCode::MOVED_PERMANENTLY,
    StatusCode::FOUND,
    StatusCode::SEE_OTHER,
    StatusCode::TEMPORARY_REDIRECT,
    StatusCode::PERMANENT_REDIRECT,
];

/// Sends a `GET` and follows its redirects as far as Cassiopeia lets a request go.
///
/// Two HTTP clients send the requests, each built on first use, and neither follows a redirect by
/// itself, so every redirect is decided here. One sends a request to the origin it was meant for,
/// with the configured headers. The other sends one to a server a redirect led to: with no header
/// but the `User-Agent`, never through a proxy, and through a resolver that admits public addresses
/// alone, since a proxy would resolve the host itself.
pub(crate) struct RedirectFollower {
    /// The identifier every request announces itself with.
    user_agent: UserAgent,
    /// The headers every request to the origin it was meant for carries, typically an API key.
    headers: RequestHeaders,
    /// The client that sends a request to the origin it was meant for, built on first use.
    own_origin: Option<Client>,
    /// The client that sends a request to a server a redirect led to, built on first use.
    elsewhere: Option<Client>,
}

impl RedirectFollower {
    /// Creates a follower whose requests announce `user_agent` and carry `headers` within their own
    /// origin, and which has not yet built a client.
    #[must_use]
    pub(crate) const fn new(user_agent: UserAgent, headers: RequestHeaders) -> RedirectFollower {
        RedirectFollower {
            user_agent,
            headers,
            own_origin: None,
            elsewhere: None,
        }
    }

    /// Sends a `GET` for `url`, carrying this follower's headers and `headers` beside them, and
    /// follows its redirects, returning the first answer that redirects nowhere.
    ///
    /// A redirect within the origin, or from `http` to `https` on the same host, is sent with the
    /// headers. One to another server is followed only when the request carries no headers, and
    /// then without them, to a public address alone, and never from `https` to `http`. Once a
    /// redirect has led elsewhere, every later one is sent that way too.
    ///
    /// # Errors
    ///
    /// The outer error ends the request at once, since asking again cannot change it:
    /// [`CollectorError::ClientInit`] when a client cannot be built, and
    /// [`CollectorError::RedirectRefused`] for a redirect that is not followed, naming where it led.
    /// The inner error is a transport failure, stripped of the URL reqwest would quote, which asking
    /// again may cure.
    pub(crate) fn get(&mut self, url: &MaskedUrl, headers: &RequestHeaders) -> Result<Result<Response, reqwest::Error>, CollectorError> {
        let carried = if self.headers.is_empty() && headers.is_empty() {
            Headers::Absent
        } else {
            Headers::Carried
        };
        let mut leg = Leg::OwnOrigin;
        let mut target = Cow::Borrowed(url.url());
        let mut followed = 0;
        loop {
            let response = match self.send(leg, &target, headers)? {
                Ok(response) => response,
                Err(source) if leg == Leg::Elsewhere && resolves_to_no_public_address(&source) => {
                    return Err(refused(url, target.into_owned(), RedirectRefusal::NotPublic));
                }
                Err(source) => return Ok(Err(source.without_url())),
            };
            let Some(next) = redirect_target(&response) else {
                return Ok(Ok(response));
            };
            if followed == MAX_REDIRECTS {
                return Err(refused(url, next, RedirectRefusal::TooMany));
            }
            match next_step(response.url(), &next, carried, leg) {
                Step::Follow(next_leg) => {
                    debug!("{} redirected to {}", url.led_to(response.url().clone()), url.led_to(next.clone()));
                    leg = next_leg;
                    target = Cow::Owned(next);
                    followed += 1;
                }
                Step::Refuse(reason) => return Err(refused(url, next, reason)),
            }
        }
    }

    /// Sends one `GET` for `target` the way `leg` names, carrying `headers` within the origin.
    fn send(&mut self, leg: Leg, target: &Url, headers: &RequestHeaders) -> Result<Result<Response, reqwest::Error>, CollectorError> {
        Ok(match leg {
            Leg::OwnOrigin => self.own_origin()?.get(target.as_str()).headers(headers.sensitive().collect()).send(),
            Leg::Elsewhere => self.elsewhere()?.get(target.as_str()).send(),
        })
    }

    /// The client for the origin a request was meant for, built with the configured headers on first
    /// use and reused after.
    fn own_origin(&mut self) -> Result<&Client, CollectorError> {
        let client = match self.own_origin.take() {
            Some(client) => client,
            None => client_builder(&self.user_agent)
                .default_headers(self.headers.sensitive().collect())
                .build()
                .map_err(|source| CollectorError::ClientInit { source })?,
        };
        Ok(self.own_origin.insert(client))
    }

    /// The client for a server a redirect led to, built on first use and reused after.
    fn elsewhere(&mut self) -> Result<&Client, CollectorError> {
        let client = match self.elsewhere.take() {
            Some(client) => client,
            None => client_builder(&self.user_agent)
                .no_proxy()
                .dns_resolver(Arc::new(PublicResolver))
                .build()
                .map_err(|source| CollectorError::ClientInit { source })?,
        };
        Ok(self.elsewhere.insert(client))
    }
}

/// What both clients share: the `User-Agent`, a body as the server sent it, and no redirect followed
/// by the client itself.
fn client_builder(user_agent: &UserAgent) -> ClientBuilder {
    // Another workspace crate enables reqwest's `gzip` feature, which feature unification turns
    // on for this client as well. Some servers (the City of Vienna WFS among them) interleave a
    // gzip-encoded HTTP/2 body with empty DATA frames. h2 accepts at most 100 empty non-final
    // DATA frames over a connection's lifetime, a fixed limit nothing above h2 can raise, and
    // closes the connection with `too_many_data_frames` past it (hyperium/h2#961). The same
    // servers send an uncompressed body in full frames, so the download asks for that instead.
    // No other compressed encoding is asked for either, whatever feature unification turns
    // on, so a body is counted against the maximum, and stored, as the server sent it, and no
    // small body inflates into a large one.
    Client::builder()
        .user_agent(user_agent.as_str())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .redirect(Policy::none())
}

/// Where `response` redirects to: the `Location` of a redirecting status, resolved against the URL
/// that answered (RFC 9110 section 10.2.2). Any other answer, or a `Location` that is no URL,
/// redirects nowhere and stands as the answer.
fn redirect_target(response: &Response) -> Option<Url> {
    if !REDIRECTING.contains(&response.status()) {
        return None;
    }
    let location = response.headers().get(LOCATION)?.to_str().ok()?;
    response.url().join(location).ok()
}

/// Whether `failure` is the public resolver's refusal of a host that resolves to no public address.
fn resolves_to_no_public_address(failure: &reqwest::Error) -> bool {
    successors(failure.source(), |&cause| cause.source()).any(<dyn Error>::is::<NoPublicAddress>)
}

/// The failure of the request for `url`, whose redirect to `to` is not followed for `reason`.
fn refused(url: &MaskedUrl, to: Url, reason: RedirectRefusal) -> CollectorError {
    CollectorError::RedirectRefused {
        // The error owns the URL, while the caller keeps the one it asked for.
        url: Box::new(url.clone()),
        to: Box::new(url.led_to(to)),
        reason,
    }
}
