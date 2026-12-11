use http_acl::HttpAcl;
use std::{net::IpAddr, sync::LazyLock};

/// The access list that admits every public address and no other.
///
/// http-acl takes an address as public when the IANA special-purpose address registries list it as
/// globally reachable, and turns away every IPv6 address that embeds an IPv4 one, since that one
/// could name loopback or a private network.
static PUBLIC_ONLY: LazyLock<HttpAcl> = LazyLock::new(|| HttpAcl::builder().ip_acl_default(true).build());

/// Whether `address` is public: reachable from anywhere on the internet, rather than an unspecified,
/// loopback, private, shared, link-local, documentation or otherwise reserved address that names a
/// host in the network Cassiopeia runs in, the host itself among them.
#[must_use]
pub(crate) fn is_public(address: IpAddr) -> bool {
    PUBLIC_ONLY.is_ip_allowed(&address).is_allowed()
}

#[cfg(test)]
mod tests {
    use crate::redirect::public_address::is_public;
    use std::net::IpAddr;

    fn address(text: &str) -> IpAddr {
        text.parse().expect("an IP address")
    }

    #[test]
    fn an_address_reachable_from_anywhere_is_public() {
        for text in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            assert!(is_public(address(text)), "{text}");
        }
    }

    #[test]
    fn an_address_of_the_host_or_its_network_is_not_public() {
        for text in [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "169.254.169.254",
            "::",
            "::1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(!is_public(address(text)), "{text}");
        }
    }

    #[test]
    fn an_ipv6_address_that_embeds_an_address_of_the_network_is_not_public() {
        for text in ["::ffff:127.0.0.1", "::ffff:169.254.169.254", "64:ff9b::a9fe:a9fe", "2002:c0a8:101::1"] {
            assert!(!is_public(address(text)), "{text}");
        }
    }
}
