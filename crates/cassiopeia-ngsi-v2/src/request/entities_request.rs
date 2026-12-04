use crate::{
    api_root::ApiRoot,
    entity::builtin_attribute::BuiltinAttribute,
    paging::page_position::PagePosition,
    request::{query_value::NGSI_V2_QUERY_VALUE, seek::seek_statement},
    settings::page_size::PageSize,
};
use cassiopeia_query_value::query_value::query_value;
use strum::IntoEnumIterator;
use url::Url;

/// The resource that lists a broker's entities, under its API root.
const ENTITIES: &str = "entities";

/// The builtin metadata asked for beside every other metadata of an attribute: when the attribute
/// was created and last modified.
const METADATA: &str = "dateCreated,dateModified,*";

/// The order of every page: by creation time, then by id, then by type. A broker does not order the
/// entities that tie under `orderBy`, and the same query can return them in another order when it is
/// repeated (Orion's API specification, Orion 4.7.0, "Ordering Results" and "Ties"), so
/// the id and the type make the order the same on every request.
const ORDER: &str = "dateCreated,id,type";

/// The option that keeps a read to the broker's own entities. A query without it is forwarded to the
/// context providers registered with the broker, whose answers are neither filtered nor ordered
/// (Orion's API specification, Orion 4.7.0, "List Entities").
const OPTIONS: &str = "skipForwarding";

/// The request for one page of a read of every entity under `root`, at `position`, of at most
/// `page_size` entities.
///
/// The parameters are always written in one order: `q`, the seek statement, left out without one;
/// `attrs`, every builtin attribute beside every other attribute; `metadata`; `orderBy`; `limit`;
/// `offset`, left out when it is zero; and `options`. The query is written as it is sent: the seek
/// statement is percent-encoded as an NGSI-v2 query value, and the commas and `*` of the lists are
/// kept, as the broker reads them.
#[must_use]
pub fn entities_request(root: &ApiRoot, position: &PagePosition, page_size: PageSize) -> Url {
    let seek = position
        .seek()
        .map(|from| format!("q={}&", query_value(&seek_statement(from), NGSI_V2_QUERY_VALUE)))
        .unwrap_or_default();
    let attributes = BuiltinAttribute::iter().map(BuiltinAttribute::name).collect::<Vec<_>>().join(",");
    let offset = match position.offset() {
        0 => String::new(),
        offset => format!("&offset={offset}"),
    };
    // The request is a URL of its own, built on the root the broker keeps.
    let mut request = root.url().clone();
    request.set_path(&format!("{}/{ENTITIES}", root.url().path()));
    request.set_query(Some(&format!(
        "{seek}attrs={attributes},*&metadata={METADATA}&orderBy={ORDER}&limit={page_size}{offset}&options={OPTIONS}"
    )));
    request
}

#[cfg(test)]
mod tests {
    use crate::{
        api_root::ApiRoot,
        entity::broker_instant::BrokerInstant,
        paging::page_position::PagePosition,
        request::entities_request::entities_request,
        settings::page_size::PageSize,
    };
    use pretty_assertions::assert_eq;
    use url::Url;

    /// The parameters every request of a read carries after its seek statement.
    const TAIL: &str = "attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*";

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    fn seek(text: &str, offset: u64) -> PagePosition {
        PagePosition::new(Some(BrokerInstant::try_from(text).unwrap()), offset)
    }

    #[test]
    fn the_first_request_of_a_current_read_is_built_exactly() {
        let request = entities_request(&root(), &PagePosition::default(), PageSize::default());

        assert_eq!(
            request.as_str(),
            format!("https://h.example/v2/entities?{TAIL}&orderBy=dateCreated,id,type&limit=1000&options=skipForwarding")
        );
    }

    #[test]
    fn a_seeking_request_begins_with_its_encoded_statement() {
        let request = entities_request(&root(), &seek("2026-11-02T08:00:01.000Z", 0), PageSize::default());

        assert!(
            request
                .as_str()
                .starts_with(&format!("https://h.example/v2/entities?q=dateCreated%3E%3D2026-11-02T08:00:01.000Z&{TAIL}")),
            "{request}"
        );
    }

    #[test]
    fn an_offset_sits_between_limit_and_options() {
        let request = entities_request(&root(), &seek("2026-11-02T08:00:01.000Z", 4), PageSize::try_from(2).unwrap());

        assert!(request.as_str().ends_with("&limit=2&offset=4&options=skipForwarding"), "{request}");
    }

    #[test]
    fn a_zero_offset_is_left_out() {
        let request = entities_request(&root(), &seek("2026-11-02T08:00:01.000Z", 0), PageSize::try_from(2).unwrap());

        assert!(request.as_str().ends_with("&limit=2&options=skipForwarding"), "{request}");
        assert!(!request.as_str().contains("offset"), "{request}");
    }

    #[test]
    fn an_offset_without_a_seek_has_no_statement() {
        let request = entities_request(&root(), &PagePosition::new(None, 2), PageSize::try_from(2).unwrap());

        assert_eq!(
            request.as_str(),
            format!("https://h.example/v2/entities?{TAIL}&orderBy=dateCreated,id,type&limit=2&offset=2&options=skipForwarding")
        );
    }

    #[test]
    fn the_seek_instant_is_echoed_as_the_broker_wrote_it() {
        let request = entities_request(&root(), &seek("2026-11-02T08:00:01.00Z", 0), PageSize::default());

        assert!(request.as_str().contains("q=dateCreated%3E%3D2026-11-02T08:00:01.00Z&"), "{request}");
    }

    #[test]
    fn a_request_is_built_under_a_root_with_a_path_before_its_version() {
        let root = ApiRoot::try_from(Url::parse("https://city.example.org/orion/v2/").unwrap()).unwrap();

        let request = entities_request(&root, &PagePosition::default(), PageSize::default());

        assert!(request.as_str().starts_with("https://city.example.org/orion/v2/entities?attrs="), "{request}");
    }

    #[test]
    fn a_request_reads_back_as_the_text_it_was_written_as() {
        let request = entities_request(&root(), &seek("2026-11-02T08:00:01.000Z", 4), PageSize::try_from(2).unwrap());

        assert_eq!(Url::parse(request.as_str()).unwrap().as_str(), request.as_str());
    }
}
