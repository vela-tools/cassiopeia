use crate::redirect::public_address::is_public;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::SocketAddr;
use tokio::net::lookup_host;

/// Resolves a host name to its public addresses alone, so a request sent through it reaches no host
/// in the network Cassiopeia runs in, whatever the name resolves to.
///
/// The addresses are checked as the connection is made rather than before the request, so a name
/// that resolves to one address when checked and another when connected to gains nothing. A host
/// given as an IP address is never resolved, so it is checked before the request is sent.
pub(crate) struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            // reqwest's resolver contract fixes the boxed error type, so a lookup failure and a
            // refusal both travel in that box, the refusal to be recognised again by its type.
            let resolved = lookup_host((name.as_str(), 0)).await?;
            let public: Addrs = Box::new(public_only(resolved)?.into_iter());
            Ok(public)
        })
    }
}

/// The public addresses among `resolved`.
///
/// # Errors
///
/// Returns [`NoPublicAddress`] when none of them is public, so the request fails rather than reach
/// an address that is not.
fn public_only(resolved: impl Iterator<Item = SocketAddr>) -> Result<Vec<SocketAddr>, NoPublicAddress> {
    let public: Vec<SocketAddr> = resolved.filter(|address| is_public(address.ip())).collect();
    if public.is_empty() { Err(NoPublicAddress) } else { Ok(public) }
}

/// A host name resolved to no public address, so no request is made to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the host resolves to no public address")]
pub(crate) struct NoPublicAddress;

#[cfg(test)]
mod tests {
    use crate::redirect::public_resolver::{NoPublicAddress, public_only};
    use pretty_assertions::assert_eq;
    use std::net::SocketAddr;

    fn addresses(texts: &[&str]) -> Vec<SocketAddr> {
        texts.iter().map(|text| text.parse().expect("a socket address")).collect()
    }

    #[test]
    fn a_name_that_resolves_to_public_and_other_addresses_keeps_the_public_ones() {
        let resolved = addresses(&["10.0.0.5:0", "1.1.1.1:0", "[::1]:0", "[2606:4700:4700::1111]:0"]);

        let kept = public_only(resolved.into_iter()).expect("public addresses");

        assert_eq!(kept, addresses(&["1.1.1.1:0", "[2606:4700:4700::1111]:0"]));
    }

    #[test]
    fn a_name_that_resolves_to_no_public_address_is_refused() {
        let resolved = addresses(&["127.0.0.1:0", "169.254.169.254:0", "[::1]:0"]);

        assert_eq!(public_only(resolved.into_iter()), Err(NoPublicAddress));
    }

    #[test]
    fn a_name_that_resolves_to_nothing_is_refused() {
        assert_eq!(public_only(Vec::new().into_iter()), Err(NoPublicAddress));
    }
}
