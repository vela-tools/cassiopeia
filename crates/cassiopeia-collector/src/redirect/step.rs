use crate::redirect::{public_address::is_public, refusal::RedirectRefusal};
use std::net::IpAddr;
use url::{Host, Url};

/// The most redirects one request follows, as many as reqwest follows by default.
pub(crate) const MAX_REDIRECTS: usize = 10;

/// Whether a request carries headers: its input's own, or those given with the one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Headers {
    /// The request carries at least one header beyond the `User-Agent`.
    Carried,
    /// The request carries no header beyond the `User-Agent`.
    Absent,
}

/// How the last request of a redirect chain was sent, and so where the chain has been.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leg {
    /// To the origin the request was first sent to, or to its `https` form, with its headers.
    OwnOrigin,
    /// To another server, which a redirect led to: without headers, and to a public address alone.
    Elsewhere,
}

/// What becomes of one redirect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The redirect is followed, sent the way the leg names.
    Follow(Leg),
    /// The redirect is not followed, for the reason given.
    Refuse(RedirectRefusal),
}

/// What becomes of a redirect from `from` to `to`, for a request that carries `headers` and whose
/// last request went the way `leg` names.
///
/// Within the origin, or from `http` to `https` on the same host, the request keeps its headers, as
/// long as no redirect has led it elsewhere yet. Any other redirect goes to another server, which a
/// request carrying headers does not reach at all. One that carries none reaches it without them,
/// unless the redirect leads from `https` down to `http` or to an address that is not public. A host
/// name is checked as it resolves, so here only a host given as an IP address is.
pub(crate) fn next_step(from: &Url, to: &Url, headers: Headers, leg: Leg) -> Step {
    if !matches!(to.scheme(), "http" | "https") {
        return Step::Refuse(RedirectRefusal::UnsupportedScheme);
    }
    if leg == Leg::OwnOrigin && stays_in_origin(from, to) {
        return Step::Follow(Leg::OwnOrigin);
    }
    if headers == Headers::Carried {
        return Step::Refuse(RedirectRefusal::LeavesOrigin);
    }
    if from.scheme() == "https" && to.scheme() == "http" {
        return Step::Refuse(RedirectRefusal::Downgrade);
    }
    if literal_address(to).is_some_and(|address| !is_public(address)) {
        return Step::Refuse(RedirectRefusal::NotPublic);
    }
    Step::Follow(Leg::Elsewhere)
}

/// Whether `to` is on the origin of `from`, or is the `https` form of an `http` URL `from` names: the
/// same host, each scheme on its default port.
fn stays_in_origin(from: &Url, to: &Url) -> bool {
    let upgrade = from.scheme() == "http" && to.scheme() == "https" && from.host() == to.host() && from.port().is_none() && to.port().is_none();
    upgrade || from.origin() == to.origin()
}

/// The address the host of `url` gives, when it is an IP address rather than a name.
fn literal_address(url: &Url) -> Option<IpAddr> {
    match url.host()? {
        Host::Ipv4(address) => Some(IpAddr::V4(address)),
        Host::Ipv6(address) => Some(IpAddr::V6(address)),
        Host::Domain(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::redirect::{
        refusal::RedirectRefusal,
        step::{Headers, Leg, Step, next_step},
    };
    use pretty_assertions::assert_eq;
    use url::Url;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("a valid URL")
    }

    fn step(from: &str, to: &str, headers: Headers, leg: Leg) -> Step {
        next_step(&url(from), &url(to), headers, leg)
    }

    #[test]
    fn a_redirect_within_the_origin_keeps_the_headers() {
        let followed = step(
            "https://data.example/feed.csv",
            "https://data.example/v2/feed.csv?page=1",
            Headers::Carried,
            Leg::OwnOrigin,
        );

        assert_eq!(followed, Step::Follow(Leg::OwnOrigin));
    }

    #[test]
    fn a_redirect_from_http_to_https_on_the_same_host_keeps_the_headers() {
        let followed = step(
            "http://data.example/feed.csv",
            "https://data.example/feed.csv",
            Headers::Carried,
            Leg::OwnOrigin,
        );

        assert_eq!(followed, Step::Follow(Leg::OwnOrigin));
    }

    #[test]
    fn a_redirect_from_http_to_https_off_the_default_ports_leaves_the_origin() {
        for (from, to) in [
            ("http://data.example:8080/feed.csv", "https://data.example/feed.csv"),
            ("http://data.example/feed.csv", "https://data.example:8443/feed.csv"),
        ] {
            assert_eq!(
                step(from, to, Headers::Carried, Leg::OwnOrigin),
                Step::Refuse(RedirectRefusal::LeavesOrigin),
                "{from} to {to}"
            );
        }
    }

    #[test]
    fn a_redirect_to_another_host_port_or_scheme_is_refused_to_a_request_with_headers() {
        for to in [
            "https://cdn.example/feed.csv",
            "https://data.example:8443/feed.csv",
            "http://data.example/feed.csv",
            "https://1.1.1.1/feed.csv",
        ] {
            assert_eq!(
                step("https://data.example/feed.csv", to, Headers::Carried, Leg::OwnOrigin),
                Step::Refuse(RedirectRefusal::LeavesOrigin),
                "{to}"
            );
        }
    }

    #[test]
    fn a_redirect_to_another_server_is_followed_without_headers_by_a_request_that_carries_none() {
        for to in ["https://cdn.example/feed.csv", "http://cdn.example/feed.csv", "https://1.1.1.1/feed.csv"] {
            assert_eq!(
                step("http://data.example/feed.csv", to, Headers::Absent, Leg::OwnOrigin),
                Step::Follow(Leg::Elsewhere),
                "{to}"
            );
        }
    }

    #[test]
    fn a_redirect_from_https_to_http_on_another_server_is_refused() {
        let refused = step("https://data.example/feed.csv", "http://cdn.example/feed.csv", Headers::Absent, Leg::OwnOrigin);

        assert_eq!(refused, Step::Refuse(RedirectRefusal::Downgrade));
    }

    #[test]
    fn a_redirect_from_https_to_http_on_the_same_host_is_refused_whatever_the_headers() {
        let (from, to) = ("https://data.example/feed.csv", "http://data.example/feed.csv");

        assert_eq!(step(from, to, Headers::Carried, Leg::OwnOrigin), Step::Refuse(RedirectRefusal::LeavesOrigin));
        assert_eq!(step(from, to, Headers::Absent, Leg::OwnOrigin), Step::Refuse(RedirectRefusal::Downgrade));
    }

    #[test]
    fn a_redirect_to_an_address_that_is_not_public_is_refused() {
        for to in [
            "http://127.0.0.1:8080/",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.5/feed.csv",
            "http://[::1]/feed.csv",
            "http://[::ffff:127.0.0.1]/feed.csv",
            "http://0x7f000001/feed.csv",
            "http://2130706433/feed.csv",
        ] {
            assert_eq!(
                step("http://data.example/feed.csv", to, Headers::Absent, Leg::OwnOrigin),
                Step::Refuse(RedirectRefusal::NotPublic),
                "{to}"
            );
        }
    }

    #[test]
    fn a_redirect_within_the_origin_of_a_host_that_is_not_public_is_followed() {
        let followed = step("http://10.0.0.5/feed.csv", "http://10.0.0.5/v2/feed.csv", Headers::Absent, Leg::OwnOrigin);

        assert_eq!(followed, Step::Follow(Leg::OwnOrigin));
    }

    #[test]
    fn once_elsewhere_a_redirect_is_followed_without_headers_even_within_that_origin() {
        let followed = step("https://cdn.example/a", "https://cdn.example/b", Headers::Absent, Leg::Elsewhere);

        assert_eq!(followed, Step::Follow(Leg::Elsewhere));
    }

    #[test]
    fn once_elsewhere_a_redirect_to_an_address_that_is_not_public_is_refused() {
        let refused = step("https://cdn.example/a", "https://192.168.1.1/b", Headers::Absent, Leg::Elsewhere);

        assert_eq!(refused, Step::Refuse(RedirectRefusal::NotPublic));
    }

    #[test]
    fn a_redirect_to_a_scheme_other_than_http_or_https_is_refused() {
        for to in ["ftp://data.example/feed.csv", "file:///etc/passwd"] {
            assert_eq!(
                step("https://data.example/feed.csv", to, Headers::Absent, Leg::OwnOrigin),
                Step::Refuse(RedirectRefusal::UnsupportedScheme),
                "{to}"
            );
        }
    }
}
