use crate::{api_root::ApiRoot, request::broker_resource::BrokerResource};
use url::Url;

/// How many registrations the request asks for: one is enough to tell that a broker holds any.
const LIMIT: u8 = 1;

/// The request that asks the broker under `root` whether it holds a registration of a context
/// provider: `{root}/registrations?limit=1`.
///
/// A broker lists the registrations of the first service path its `Fiware-ServicePath` header names,
/// compared exactly, so `/Madrid/#` lists none, and every registration of the tenant without the
/// header (Orion 4.7.0, `src/lib/mongoBackend/mongoRegistrationGet.cpp`, as Orion 3.0.0, 2.4.0 and
/// 1.13.0 answer too). A query is forwarded to registrations in every path it names and below a `/#`
/// path, so the request is sent without that header, to ask for every registration a query of the
/// tenant can be forwarded to.
#[must_use]
pub fn registrations_request(root: &ApiRoot) -> Url {
    BrokerResource::Registrations.request(root, &format!("limit={LIMIT}"))
}

#[cfg(test)]
mod tests {
    use crate::{api_root::ApiRoot, request::registrations_request::registrations_request};
    use pretty_assertions::assert_eq;
    use url::Url;

    #[test]
    fn the_registrations_request_is_built_exactly() {
        let root = ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap();

        assert_eq!(registrations_request(&root).as_str(), "https://h.example/v2/registrations?limit=1");
    }
}
