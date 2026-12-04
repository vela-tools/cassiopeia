use crate::{
    entity::entity_key::EntityKey,
    paging::{entity_page::PageEntity, page_position::PagePosition},
    settings::page_size::PageSize,
};

/// What follows one page of a read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextPage {
    /// The page was shorter than asked for, so it was the read's last.
    ReadEnds,
    /// The next request seeks from a later time under the read's key and skips nothing. It returns
    /// again the entities of the page at that instant, which the read notes.
    SeekFrom {
        /// Where the next request starts.
        position: PagePosition,
        /// The entities of the page at the instant sought from, written or not.
        noted: Vec<EntityKey>,
    },
    /// The next request keeps the seek and skips a page further.
    SkipFurther(PagePosition),
}

/// What follows one page of a read, and the entities of the page whose time under the read's key is
/// not known.
///
/// A read remembers the entities it noted when it last moved its seek instant, and every entity
/// without a known time under its key it met, which can come back after any later seek since the read
/// cannot tell where it sits. An entity it remembers is not written again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEnd {
    /// What follows the page.
    next: NextPage,
    /// The entities of the page whose time under the read's key is not known.
    undated: Vec<EntityKey>,
}

impl PageEnd {
    /// What follows the page.
    #[must_use]
    pub const fn next(&self) -> &NextPage {
        &self.next
    }

    /// The entities of the page whose time under the read's key is not known.
    #[must_use]
    pub fn undated(&self) -> &[EntityKey] {
        &self.undated
    }

    /// Consumes the end and returns what follows the page and the page's entities without a known
    /// time under the read's key.
    #[must_use]
    pub fn into_parts(self) -> (NextPage, Vec<EntityKey>) {
        (self.next, self.undated)
    }
}

/// What follows the page of `entities`, in the order served, that a request at `position` for
/// `page_size` entities was answered with.
///
/// A read seeks rather than skips, by the time each entity has under the read's key: its creation
/// time for a current read, its modification time for an incremental one. A page shorter than
/// `page_size` ends it. After a full page, the next request seeks from the time of the last entity
/// of the page whose time is known, when that is later than the instant sought from, and skips
/// nothing; the broker serves times cut to milliseconds, so that request returns the entities of
/// that instant again, and the read notes them. Otherwise, when a whole page sits in one instant or
/// has no known time,
/// the next request keeps the seek and skips a page further. So every request either seeks from a
/// later instant or skips more than the one before, and a read never asks the same thing twice.
/// Instants are compared as instants, whatever their text.
#[must_use]
pub fn page_end(position: &PagePosition, page_size: PageSize, entities: &[PageEntity]) -> PageEnd {
    // The read keeps the keys it remembers, while the page's entities are written as served.
    let undated = entities
        .iter()
        .filter(|entity| entity.seek_time().is_none())
        .filter_map(PageEntity::key)
        .cloned()
        .collect();
    let next = if entities.len() < usize::from(page_size.get()) {
        NextPage::ReadEnds
    } else {
        after_full_page(position, page_size, entities)
    };
    PageEnd { next, undated }
}

/// What follows the full page of `entities` a request at `position` for `page_size` entities was
/// answered with.
fn after_full_page(position: &PagePosition, page_size: PageSize, entities: &[PageEntity]) -> NextPage {
    let later = entities
        .iter()
        .rev()
        .find_map(PageEntity::seek_time)
        .filter(|last| position.seek().is_none_or(|from| last.instant() > from.instant()));
    match later {
        Some(last) => NextPage::SeekFrom {
            // The next request seeks from the instant, while the page keeps the entity it came from.
            position: PagePosition::new(Some(last.clone()), 0),
            noted: entities
                .iter()
                .filter(|entity| entity.seek_time().is_some_and(|time| time.instant() == last.instant()))
                .filter_map(PageEntity::key)
                // The read keeps the keys it notes, while the page's entities are written as served.
                .cloned()
                .collect(),
        },
        None => NextPage::SkipFurther(PagePosition::new(
            // The next request seeks from the same instant, while this one keeps its own.
            position.seek().cloned(),
            position.offset().saturating_add(u64::from(page_size.get())),
        )),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::broker_instant::BrokerInstant,
        paging::{
            entity_page::PageEntity,
            page_end::{NextPage, PageEnd, page_end},
            page_position::PagePosition,
        },
        request::seek_key::SeekKey,
        settings::page_size::PageSize,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    const T1: &str = "2026-11-02T08:00:01.000Z";
    const T2: &str = "2026-11-02T08:00:02.000Z";
    const T3: &str = "2026-11-02T08:00:03.000Z";
    const T4: &str = "2026-11-02T08:00:04.000Z";

    /// The entity `id` of the page, created at `created` when it is given and with no known creation
    /// time otherwise.
    fn entity(id: &str, created: Option<&str>) -> PageEntity {
        let mut served = json!({"id": id, "type": "T"});
        if let Some(created) = created {
            served["dateCreated"] = json!({"type": "DateTime", "value": created, "metadata": {}});
        }
        let Value::Object(served) = served else {
            panic!("expected an object");
        };
        PageEntity::new(served, SeekKey::DateCreated)
    }

    /// A page of `k1`, `k2` and so on, each created at the instant given for it.
    fn page(created: &[Option<&str>]) -> Vec<PageEntity> {
        created
            .iter()
            .enumerate()
            .map(|(index, created)| entity(&format!("k{}", index + 1), *created))
            .collect()
    }

    fn sought(from: Option<&str>, offset: u64) -> PagePosition {
        PagePosition::new(from.map(|from| BrokerInstant::try_from(from).unwrap()), offset)
    }

    fn three() -> PageSize {
        PageSize::try_from(3).unwrap()
    }

    /// The ids of the entities `end` adds to what the read remembers, sorted.
    fn remembering(end: &PageEnd) -> Vec<String> {
        let noted = match end.next() {
            NextPage::SeekFrom { noted, .. } => noted.as_slice(),
            NextPage::ReadEnds | NextPage::SkipFurther(_) => &[],
        };
        let mut ids: Vec<String> = noted.iter().chain(end.undated()).map(|key| key.id().to_string()).collect();
        ids.sort();
        ids
    }

    fn seek_from(text: &str) -> NextPage {
        NextPage::SeekFrom {
            position: sought(Some(text), 0),
            noted: Vec::new(),
        }
    }

    /// `next` with what it notes left out, to compare with an expectation built without it.
    fn without_noted(next: &NextPage) -> NextPage {
        match next {
            NextPage::SeekFrom { position, .. } => NextPage::SeekFrom {
                position: position.clone(),
                noted: Vec::new(),
            },
            other @ (NextPage::ReadEnds | NextPage::SkipFurther(_)) => other.clone(),
        }
    }

    #[test]
    fn a_short_page_ends_the_read() {
        let end = page_end(&sought(None, 0), three(), &page(&[Some(T1), Some(T2)]));

        assert_eq!(end.next(), &NextPage::ReadEnds);
    }

    #[test]
    fn a_full_page_seeks_from_its_last_creation_time() {
        let end = page_end(&sought(None, 0), three(), &page(&[Some(T1), Some(T2), Some(T3)]));

        assert_eq!(without_noted(end.next()), seek_from(T3));
        assert_eq!(remembering(&end), ["k3"]);
    }

    #[test]
    fn every_entity_of_the_instant_sought_from_is_noted() {
        let end = page_end(&sought(None, 0), three(), &page(&[Some(T1), Some(T3), Some(T3)]));

        assert_eq!(without_noted(end.next()), seek_from(T3));
        assert_eq!(remembering(&end), ["k2", "k3"]);
    }

    #[test]
    fn a_page_in_the_instant_sought_from_skips_a_page_further() {
        let end = page_end(&sought(Some(T3), 0), three(), &page(&[Some(T3), Some(T3), Some(T3)]));

        assert_eq!(end.next(), &NextPage::SkipFurther(sought(Some(T3), 3)));
        assert_eq!(remembering(&end), Vec::<String>::new());
    }

    #[test]
    fn a_later_instant_after_an_offset_seeks_from_it_with_no_offset() {
        let end = page_end(&sought(Some(T3), 3), three(), &page(&[Some(T3), Some(T4), Some(T4)]));

        assert_eq!(without_noted(end.next()), seek_from(T4));
        assert_eq!(remembering(&end), ["k2", "k3"]);
    }

    #[test]
    fn an_unknown_creation_time_last_seeks_from_the_last_known_one_and_is_remembered() {
        let end = page_end(&sought(None, 0), three(), &page(&[Some(T1), Some(T2), None]));

        assert_eq!(without_noted(end.next()), seek_from(T2));
        assert_eq!(remembering(&end), ["k2", "k3"]);
    }

    #[test]
    fn an_unknown_creation_time_between_known_ones_is_remembered() {
        let end = page_end(&sought(None, 0), three(), &page(&[Some(T1), None, Some(T3)]));

        assert_eq!(without_noted(end.next()), seek_from(T3));
        assert_eq!(remembering(&end), ["k2", "k3"]);
    }

    #[test]
    fn a_page_without_a_known_creation_time_skips_a_page_further_remembering_every_entity() {
        let end = page_end(&sought(None, 0), three(), &page(&[None, None, None]));

        assert_eq!(end.next(), &NextPage::SkipFurther(sought(None, 3)));
        assert_eq!(remembering(&end), ["k1", "k2", "k3"]);
    }

    #[test]
    fn unknown_creation_times_after_the_instant_sought_from_skip_a_page_further() {
        let end = page_end(&sought(Some(T2), 0), three(), &page(&[Some(T2), None, None]));

        assert_eq!(end.next(), &NextPage::SkipFurther(sought(Some(T2), 3)));
        assert_eq!(remembering(&end), ["k2", "k3"]);
    }

    #[test]
    fn an_instant_written_otherwise_is_the_same_instant() {
        let end = page_end(
            &sought(Some("2026-11-02T08:00:01.000Z"), 0),
            three(),
            &page(&[
                Some("2026-11-02T08:00:01.000Z"),
                Some("2026-11-02T08:00:01.00Z"),
                Some("2026-11-02T08:00:01.00Z"),
            ]),
        );

        assert_eq!(end.next(), &NextPage::SkipFurther(sought(Some("2026-11-02T08:00:01.000Z"), 3)));
    }

    #[test]
    fn the_seek_echoes_the_text_the_broker_wrote() {
        let end = page_end(&sought(None, 0), three(), &page(&[Some(T1), Some(T2), Some("2026-11-02T08:00:03.00Z")]));

        let NextPage::SeekFrom { position, .. } = end.next() else {
            panic!("expected a seek");
        };
        assert_eq!(position.seek().map(BrokerInstant::text), Some("2026-11-02T08:00:03.00Z"));
    }
}
