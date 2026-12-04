use cassiopeia_common::masked_url::MaskedUrl;
use cassiopeia_ngsi_v2::settings::entity_limit::EntityLimit;
use cassiopeia_paged_read::page_limit::PageLimit;
use cassiopeia_sensorthings::settings::collect_limits::ObservationLimit;
use derive_more::Display;
use getset::{CopyGetters, Getters};
use url::Url;

/// A collection limit, named by what it counts, with the value it is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display)]
pub enum CollectLimit {
    /// `limits.pages`, the most pages one request of a SensorThings read follows, or one read of a
    /// broker reads.
    #[display("`limits.pages: {_0}`")]
    Pages(PageLimit),
    /// `limits.observations`, the most Observations one cycle of a SensorThings read writes.
    #[display("`limits.observations: {_0}`")]
    Observations(ObservationLimit),
    /// `limits.entities`, the most entities one cycle of a read of an NGSI-v2 broker writes.
    #[display("`limits.entities: {_0}`")]
    Entities(EntityLimit),
}

/// A collection limit that stopped a read made page by page before it collected all it was asked
/// for. The cycle carries on with what the read collected.
///
/// Each constructor pairs a limit with what it leaves unread, so a finding never names a kind of
/// place its limit cannot stop a read at.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Getters, CopyGetters)]
pub struct LimitReached {
    /// The source the read was made from, masked as every source is.
    #[getset(get = "pub")]
    source: MaskedUrl,
    /// The limit that stopped it.
    #[getset(get_copy = "pub")]
    limit: CollectLimit,
    /// What the limit left unread.
    #[getset(get = "pub")]
    unread: LeftUnread,
}

/// What a collection limit left unread, written as the clause a report of the limit ends with.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display)]
pub enum LeftUnread {
    /// The next link a page limit kept a SensorThings read from following.
    #[display("the next link `{_0}` was not followed")]
    NextLink(Url),
    /// The page an Observation limit stopped a SensorThings read in.
    #[display("`{_0}` holds the first Observation the read did not write")]
    RestOfPage(Url),
    /// The request a page limit kept a read of a broker from making. A broker links no next page: the
    /// read builds each request from the page before it.
    #[display("the request `{_0}` was not made")]
    NextRequest(Url),
    /// The entities a broker served after the one that reached an entity limit, which no request
    /// names on its own: the rest of the page that entity came in, and every later page. A limit
    /// reached at the end of a full page is reported even when the broker holds nothing more, since
    /// only another request would tell.
    #[display("no entity served after the one that reached it was written")]
    LaterEntities,
}

impl LimitReached {
    /// The page limit `pages` that stopped the read of `source` before it followed the next link
    /// `next`.
    #[must_use]
    pub const fn at_next_link(source: MaskedUrl, pages: PageLimit, next: Url) -> LimitReached {
        LimitReached {
            source,
            limit: CollectLimit::Pages(pages),
            unread: LeftUnread::NextLink(next),
        }
    }

    /// The Observation limit `observations` that stopped the read of `source` in the page `page`,
    /// which holds the first Observation the read did not write.
    #[must_use]
    pub const fn in_page(source: MaskedUrl, observations: ObservationLimit, page: Url) -> LimitReached {
        LimitReached {
            source,
            limit: CollectLimit::Observations(observations),
            unread: LeftUnread::RestOfPage(page),
        }
    }

    /// The page limit `pages` that stopped the read of the broker `source` before it made the request
    /// `request`.
    #[must_use]
    pub const fn before_request(source: MaskedUrl, pages: PageLimit, request: Url) -> LimitReached {
        LimitReached {
            source,
            limit: CollectLimit::Pages(pages),
            unread: LeftUnread::NextRequest(request),
        }
    }

    /// The entity limit `entities` that stopped the read of the broker `source` once it wrote the
    /// entity that reached it.
    #[must_use]
    pub const fn after_entity(source: MaskedUrl, entities: EntityLimit) -> LimitReached {
        LimitReached {
            source,
            limit: CollectLimit::Entities(entities),
            unread: LeftUnread::LaterEntities,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::limit_reached::{CollectLimit, LimitReached};
    use cassiopeia_common::masked_url::MaskedUrl;
    use cassiopeia_ngsi_v2::settings::entity_limit::EntityLimit;
    use cassiopeia_paged_read::page_limit::PageLimit;
    use cassiopeia_sensorthings::settings::collect_limits::ObservationLimit;
    use pretty_assertions::assert_eq;
    use url::Url;

    fn source() -> MaskedUrl {
        MaskedUrl::plain(Url::parse("https://h.example/v1.1").unwrap())
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn a_limit_names_its_setting_and_value() {
        assert_eq!(CollectLimit::Pages(PageLimit::try_from(2).unwrap()).to_string(), "`limits.pages: 2`");
        assert_eq!(
            CollectLimit::Observations(ObservationLimit::try_from(5).unwrap()).to_string(),
            "`limits.observations: 5`"
        );
        assert_eq!(CollectLimit::Entities(EntityLimit::try_from(3).unwrap()).to_string(), "`limits.entities: 3`");
    }

    #[test]
    fn a_page_limit_leaves_its_next_link_unfollowed() {
        let reached = LimitReached::at_next_link(
            source(),
            PageLimit::try_from(2).unwrap(),
            url("https://h.example/v1.1/Datastreams(5)/Observations?$skip=100"),
        );

        assert_eq!(reached.limit(), CollectLimit::Pages(PageLimit::try_from(2).unwrap()));
        assert_eq!(
            reached.unread().to_string(),
            "the next link `https://h.example/v1.1/Datastreams(5)/Observations?$skip=100` was not followed"
        );
    }

    #[test]
    fn an_observation_limit_leaves_the_rest_of_its_page_unwritten() {
        let reached = LimitReached::in_page(
            source(),
            ObservationLimit::try_from(5).unwrap(),
            url("https://h.example/v1.1/Datastreams(5)/Observations?$skip=100"),
        );

        assert_eq!(reached.limit(), CollectLimit::Observations(ObservationLimit::try_from(5).unwrap()));
        assert_eq!(
            reached.unread().to_string(),
            "`https://h.example/v1.1/Datastreams(5)/Observations?$skip=100` holds the first Observation the read did not write"
        );
    }

    #[test]
    fn a_page_limit_of_a_broker_leaves_its_next_request_unmade() {
        let reached = LimitReached::before_request(
            MaskedUrl::plain(url("https://h.example/v2")),
            PageLimit::try_from(2).unwrap(),
            url("https://h.example/v2/entities?limit=2&options=skipForwarding"),
        );

        assert_eq!(reached.limit(), CollectLimit::Pages(PageLimit::try_from(2).unwrap()));
        assert_eq!(
            reached.unread().to_string(),
            "the request `https://h.example/v2/entities?limit=2&options=skipForwarding` was not made"
        );
    }

    #[test]
    fn an_entity_limit_leaves_every_later_entity_unwritten() {
        let reached = LimitReached::after_entity(MaskedUrl::plain(url("https://h.example/v2")), EntityLimit::try_from(3).unwrap());

        assert_eq!(reached.limit(), CollectLimit::Entities(EntityLimit::try_from(3).unwrap()));
        assert_eq!(reached.unread().to_string(), "no entity served after the one that reached it was written");
    }
}
