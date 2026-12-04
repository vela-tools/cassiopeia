use crate::{cycle_budget::CycleBudget, limit_reached::LimitReached};
use cassiopeia_common::masked_url::MaskedUrl;
use cassiopeia_ngsi_v2::settings::{collect_limits::CollectLimits, entity_limit::EntityLimit};
use cassiopeia_paged_read::page_limit::PageLimit;
use std::ops::ControlFlow;
use url::Url;

/// How far one cycle's read of a broker may go and how far it went: the pages it read, up to
/// `limits.pages`, and the entities it wrote, up to `limits.entities`. A limit it meets stops the read
/// with the finding that names it.
///
/// A page whose every entity the read dropped as seen by the position it resumes does not count
/// toward the page limit, so a cursor whose seen entities fill more pages than the limit allows still
/// moves.
#[derive(Debug)]
pub(crate) struct ReadBounds {
    /// The broker the read is made from, which a finding names.
    source: MaskedUrl,
    /// The most pages the read reads.
    pages: PageLimit,
    /// The pages it read so far.
    read: u32,
    /// How many more entities the cycle may write.
    entities: CycleBudget<EntityLimit>,
}

/// What a page of a read came to, as the page limit counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PageTally {
    /// The read wrote an entity of the page, or dropped none of them as seen: the page counts.
    Counted,
    /// The read wrote none of the page's entities and dropped at least one as seen by the position
    /// it resumes: the page does not count.
    AllSeen,
}

impl ReadBounds {
    /// The bounds of a read of `source` that has read nothing yet, under `limits`.
    pub(crate) fn new(source: MaskedUrl, limits: CollectLimits) -> ReadBounds {
        ReadBounds {
            source,
            pages: limits.pages(),
            read: 0,
            entities: CycleBudget::new(limits.entities()),
        }
    }

    /// Counts one more entity as written, or breaks with the finding that the entity limit stopped
    /// the read, when the cycle has written as many as it allows and the entity in hand is past it.
    pub(crate) fn entity(&mut self) -> ControlFlow<LimitReached> {
        self.entities.spend().map_break(|limit| self.after_entity(limit))
    }

    /// Counts one more page read, unless `tally` says the read wrote none of its entities and dropped
    /// at least one as seen.
    pub(crate) const fn page(&mut self, tally: PageTally) {
        match tally {
            PageTally::Counted => self.read += 1,
            PageTally::AllSeen => {}
        }
    }

    /// Breaks with the finding of the limit that keeps the read from making its next request, the
    /// one `next` builds, if one does: the entity limit once the cycle has written as many entities
    /// as it allows, so the read asks for no page only to find one more, and else the page limit
    /// once the read has read as many pages. Only a page shorter than its request ends a read, so a
    /// read is asked this after every full page, and a limit met there is reported even when the
    /// broker holds nothing more.
    pub(crate) fn before_request(&self, next: impl FnOnce() -> Url) -> ControlFlow<LimitReached> {
        self.entities.check().map_break(|limit| self.after_entity(limit))?;
        if self.read == self.pages.get() {
            return ControlFlow::Break(LimitReached::before_request(self.source(), self.pages, next()));
        }
        ControlFlow::Continue(())
    }

    /// The finding that the entity limit `limit` stopped the read.
    fn after_entity(&self, limit: EntityLimit) -> LimitReached {
        LimitReached::after_entity(self.source(), limit)
    }

    /// The source a finding names.
    fn source(&self) -> MaskedUrl {
        // A finding owns the source it names, while the bounds keep their own.
        self.source.clone()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        limit_reached::LimitReached,
        ngsi_v2::read_bounds::{PageTally, ReadBounds},
    };
    use cassiopeia_common::masked_url::MaskedUrl;
    use cassiopeia_ngsi_v2::settings::{collect_limits::CollectLimits, entity_limit::EntityLimit};
    use cassiopeia_paged_read::page_limit::PageLimit;
    use pretty_assertions::assert_eq;
    use std::ops::ControlFlow;
    use url::Url;

    fn source() -> MaskedUrl {
        MaskedUrl::plain(Url::parse("https://h.example/v2").unwrap())
    }

    fn next() -> Url {
        Url::parse("https://h.example/v2/entities?limit=2").unwrap()
    }

    fn bounds(limits: &str) -> ReadBounds {
        ReadBounds::new(source(), serde_json::from_str::<CollectLimits>(limits).unwrap())
    }

    #[test]
    fn the_page_limit_stops_the_read_before_the_request_past_it() {
        let mut bounds = bounds(r#"{"pages": 2}"#);

        bounds.page(PageTally::Counted);
        assert_eq!(bounds.before_request(next), ControlFlow::Continue(()));
        bounds.page(PageTally::Counted);

        assert_eq!(
            bounds.before_request(next),
            ControlFlow::Break(LimitReached::before_request(source(), PageLimit::try_from(2).unwrap(), next()))
        );
    }

    #[test]
    fn the_entity_limit_stops_the_read_at_the_entity_past_it() {
        let mut bounds = bounds(r#"{"entities": 2}"#);

        let counted: Vec<ControlFlow<LimitReached>> = (0..3).map(|_| bounds.entity()).collect();

        assert_eq!(
            counted,
            [
                ControlFlow::Continue(()),
                ControlFlow::Continue(()),
                ControlFlow::Break(LimitReached::after_entity(source(), EntityLimit::try_from(2).unwrap())),
            ]
        );
    }

    #[test]
    fn the_entity_limit_reached_stops_the_read_before_its_next_request_and_wins_over_the_page_limit() {
        let mut bounds = bounds(r#"{"pages": 1, "entities": 1}"#);
        assert_eq!(bounds.entity(), ControlFlow::Continue(()));
        bounds.page(PageTally::Counted);

        assert_eq!(
            bounds.before_request(|| panic!("the entity limit names no request")),
            ControlFlow::Break(LimitReached::after_entity(source(), EntityLimit::try_from(1).unwrap()))
        );
    }

    #[test]
    fn a_read_within_its_limits_goes_on() {
        let mut bounds = bounds("{}");
        assert_eq!(bounds.entity(), ControlFlow::Continue(()));
        bounds.page(PageTally::Counted);

        assert_eq!(bounds.before_request(|| panic!("no limit is reached")), ControlFlow::Continue(()));
    }

    #[test]
    fn a_page_whose_every_entity_was_seen_is_not_counted() {
        let mut bounds = bounds(r#"{"pages": 1}"#);

        bounds.page(PageTally::AllSeen);
        assert_eq!(bounds.before_request(next), ControlFlow::Continue(()));
        bounds.page(PageTally::Counted);

        assert_eq!(
            bounds.before_request(next),
            ControlFlow::Break(LimitReached::before_request(source(), PageLimit::try_from(1).unwrap(), next()))
        );
    }
}
