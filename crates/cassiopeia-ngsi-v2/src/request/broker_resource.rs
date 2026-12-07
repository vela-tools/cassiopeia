use crate::api_root::ApiRoot;
use strum::IntoStaticStr;
use url::Url;

/// A resource of a broker a read requests, named as the path segment it is addressed by under the
/// API root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub(crate) enum BrokerResource {
    /// The broker's entities, `{root}/entities`.
    Entities,
    /// The broker's registrations of context providers, `{root}/registrations`.
    Registrations,
    /// The entity types the broker holds, `{root}/types`.
    Types,
}

impl BrokerResource {
    /// The request for this resource under `root`, with the query `query`, written as it is sent.
    ///
    /// The request is built on the root's own URL, so a root with a path before `v2`, such as
    /// `https://city.example.org/orion/v2`, keeps it.
    pub(crate) fn request(self, root: &ApiRoot, query: &str) -> Url {
        let resource: &'static str = self.into();
        // The request is a URL of its own, built on the root the broker keeps.
        let mut request = root.url().clone();
        request.set_path(&format!("{}/{resource}", root.url().path()));
        request.set_query(Some(query));
        request
    }
}

#[cfg(test)]
mod tests {
    use crate::{api_root::ApiRoot, request::broker_resource::BrokerResource};
    use pretty_assertions::assert_eq;
    use url::Url;

    fn root(text: &str) -> ApiRoot {
        ApiRoot::try_from(Url::parse(text).unwrap()).unwrap()
    }

    #[test]
    fn each_resource_is_addressed_under_the_root_with_its_query() {
        let root = root("https://h.example/v2");

        assert_eq!(
            BrokerResource::Entities.request(&root, "limit=2").as_str(),
            "https://h.example/v2/entities?limit=2"
        );
        assert_eq!(
            BrokerResource::Registrations.request(&root, "limit=1").as_str(),
            "https://h.example/v2/registrations?limit=1"
        );
        assert_eq!(BrokerResource::Types.request(&root, "limit=3").as_str(), "https://h.example/v2/types?limit=3");
    }

    #[test]
    fn a_root_with_a_path_before_its_version_keeps_it() {
        let root = root("https://city.example.org/orion/v2/");

        assert_eq!(
            BrokerResource::Registrations.request(&root, "limit=1").as_str(),
            "https://city.example.org/orion/v2/registrations?limit=1"
        );
    }
}
