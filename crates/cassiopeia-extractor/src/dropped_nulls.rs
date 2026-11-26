use crate::dropped_null::{DroppedNull, NullSite};
use cassiopeia_batch_sink::{batch_sink::BatchSink, occurrences::Occurrences};
use cassiopeia_ir::{entity_site::EntitySite, sited::Sited};
use cassiopeia_ngsi_ld::{entity::name::NameBuf, value::omitted_nulls::OmittedNulls};
use derive_more::{Deref, Into};

/// The attribute values one batch wrote without the nulls their source held, one count per
/// attribute of each entity and site.
///
/// Each count is of attribute values, not of nulls: a record whose value lost three null items
/// counts once, the way every other dropped-attribute sink counts one record's loss once.
#[derive(Default, Deref, Into)]
pub struct DroppedNulls(BatchSink<DroppedNull, Occurrences>);

impl DroppedNulls {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> DroppedNulls {
        DroppedNulls::default()
    }

    /// Records the nulls one value of `attribute`, declared in the entity `entity` of a mapping
    /// format v5 document, if any, was written without.
    pub fn record(&self, entity: Option<&EntitySite>, attribute: &NameBuf, omitted: OmittedNulls) {
        for (site, count) in [(NullSite::ArrayItem, omitted.array_items), (NullSite::ObjectMember, omitted.object_members)] {
            if count > 0 {
                // The key carries the site by value, so it is built owned; this runs only for a value
                // that lost a null.
                let dropped = DroppedNull {
                    attribute: Sited::new(entity.cloned(), attribute.clone()),
                    site,
                };
                self.0.tally_owned(dropped, Occurrences::first);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        dropped_null::{DroppedNull, NullSite},
        dropped_nulls::DroppedNulls,
    };
    use cassiopeia_batch_sink::{batch_sink::BatchSink, recurring::Recurring};
    use cassiopeia_ir::{entity_site::EntitySite, sited::Sited};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::{entity::name::NameBuf, value::omitted_nulls::OmittedNulls};
    use pretty_assertions::assert_eq;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    fn entries(sink: DroppedNulls) -> Vec<(DroppedNull, u64)> {
        BatchSink::from(sink)
            .into_entries()
            .map(|(dropped, record)| (dropped, record.occurrences().get()))
            .collect()
    }

    #[test]
    fn a_value_that_lost_nothing_records_nothing() {
        let sink = DroppedNulls::new();
        sink.record(None, &name("tags"), OmittedNulls::default());

        assert!(sink.is_empty());
    }

    #[test]
    fn a_value_counts_once_per_site_however_many_nulls_it_lost_there() {
        let sink = DroppedNulls::new();
        sink.record(
            None,
            &name("tags"),
            OmittedNulls {
                array_items: 3,
                object_members: 0,
            },
        );
        sink.record(
            None,
            &name("tags"),
            OmittedNulls {
                array_items: 1,
                object_members: 2,
            },
        );

        assert_eq!(
            entries(sink),
            [
                (
                    DroppedNull {
                        attribute: Sited::new(None, name("tags")),
                        site: NullSite::ArrayItem,
                    },
                    2
                ),
                (
                    DroppedNull {
                        attribute: Sited::new(None, name("tags")),
                        site: NullSite::ObjectMember,
                    },
                    1
                ),
            ]
        );
    }

    #[test]
    fn one_attribute_of_two_items_of_one_entity_template_counts_apart() {
        let label = EntityLabel::new("models").unwrap();
        let (second, third) = (
            EntitySite::new(label.clone(), Some(ItemPosition::of_index(1))),
            EntitySite::new(label, Some(ItemPosition::of_index(2))),
        );
        let omitted = OmittedNulls {
            array_items: 1,
            object_members: 0,
        };
        let sink = DroppedNulls::new();
        sink.record(Some(&second), &name("tags"), omitted);
        sink.record(Some(&third), &name("tags"), omitted);
        sink.record(Some(&second), &name("tags"), omitted);

        let entries = entries(sink)
            .into_iter()
            .map(|(dropped, count)| (dropped.attribute.to_string(), count))
            .collect::<Vec<_>>();
        assert_eq!(entries, [("models[2].tags".to_owned(), 2), ("models[3].tags".to_owned(), 1)]);
    }
}
