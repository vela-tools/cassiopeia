use crate::{
    api_root::ApiRoot,
    request::{broker_resource::BrokerResource, offset_parameter::offset_parameter},
    settings::page_size::PageSize,
};
use url::Url;

/// The request for one page of the entity types the broker under `root` holds, of at most
/// `page_size` types, after the first `offset`: `{root}/types?limit={page_size}`, followed by
/// `&offset={offset}` when the offset is not zero.
///
/// A broker lists the types of the tenant and the service paths the request's headers name, ordered
/// by name, each with the number of its entities and the types found for each of its attributes, and
/// serves no other order to seek by (Orion's API specification, Orion 4.7.0, "List Entity Types"), so
/// the listing pages by offset.
#[must_use]
pub fn types_request(root: &ApiRoot, page_size: PageSize, offset: u64) -> Url {
    BrokerResource::Types.request(root, &format!("limit={page_size}{}", offset_parameter(offset)))
}

#[cfg(test)]
mod tests {
    use crate::{api_root::ApiRoot, request::types_request::types_request, settings::page_size::PageSize};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_types_request_is_built_exactly() {
        let root: ApiRoot = "https://h.example/v2".parse().unwrap();

        assert_eq!(types_request(&root, PageSize::default(), 0).as_str(), "https://h.example/v2/types?limit=1000");
        assert_eq!(
            types_request(&root, PageSize::default(), 1000).as_str(),
            "https://h.example/v2/types?limit=1000&offset=1000"
        );
    }

    #[test]
    fn the_types_request_asks_for_the_page_size_given() {
        let root: ApiRoot = "https://city.example.org/orion/v2".parse().unwrap();

        assert_eq!(
            types_request(&root, PageSize::try_from(2).unwrap(), 2).as_str(),
            "https://city.example.org/orion/v2/types?limit=2&offset=2"
        );
    }
}
