use crate::{
    attribute_loss::{AttributeLoss, AttributeLossRef},
    timestamp_loss::TimestampLoss,
};
use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample};
use cassiopeia_ir::sited_ref::SitedRef;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use derive_more::{Deref, Into};
use std::num::NonZeroU64;

/// The attribute timestamps one batch could not read, one record per [`AttributeLoss`].
#[derive(Default, Deref, Into)]
pub struct UnreadableTimestamps(BatchSink<AttributeLoss, CountedExample>);

impl UnreadableTimestamps {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> UnreadableTimestamps {
        UnreadableTimestamps::default()
    }

    /// Records that `attribute`'s `loss` timestamp carried `text`, which is not a timestamp.
    /// `attribute` is named by its path, with the entity of a mapping format v5 document it is
    /// declared in, if any.
    ///
    /// The first text an attribute fails on is kept as its example; every later one is counted
    /// against that same record.
    pub fn record(&self, loss: TimestampLoss, attribute: SitedRef<'_, AttributePath>, text: &str) {
        self.record_occurrences(loss, attribute, text, NonZeroU64::MIN);
    }

    /// Records that `occurrences` records carried `text`, or some other text that is not a
    /// timestamp either, as `attribute`'s `loss` timestamp.
    ///
    /// For losses counted before they reach the sink, such as the records a current-state store
    /// discarded, which keep only their first text. `text` is kept as the example only when the
    /// attribute has not failed on another one first.
    pub fn record_occurrences(&self, loss: TimestampLoss, attribute: SitedRef<'_, AttributePath>, text: &str, occurrences: NonZeroU64) {
        let key = AttributeLossRef { loss, attribute };
        self.0.tally_occurrences(&key, occurrences, || {
            (
                key.to_owned_key(),
                CountedExample {
                    example: Box::from(text),
                    occurrences,
                },
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{attribute_loss::AttributeLoss, timestamp_loss::TimestampLoss, unreadable_timestamps::UnreadableTimestamps};
    use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample, recurring::Recurring};
    use cassiopeia_ir::{entity_site::EntitySite, sited::Sited, sited_ref::SitedRef};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;
    use std::num::NonZeroU64;

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    /// The path of the top-level attribute `value`.
    fn path(value: &str) -> AttributePath {
        AttributePath::top_level(name(value))
    }

    fn loss(loss: TimestampLoss, attribute: &str) -> AttributeLoss {
        AttributeLoss {
            loss,
            attribute: Sited::new(None, path(attribute)),
        }
    }

    fn entries(sink: UnreadableTimestamps) -> Vec<(AttributeLoss, CountedExample)> {
        BatchSink::from(sink).into_entries().collect()
    }

    #[test]
    fn a_fresh_sink_holds_nothing() {
        assert!(UnreadableTimestamps::new().is_empty());
    }

    #[test]
    fn every_text_one_attribute_fails_on_is_counted_against_one_record() {
        let sink = UnreadableTimestamps::new();
        sink.record(
            TimestampLoss::AttributeValue,
            SitedRef::new(None, &path("dateObserved")),
            "2026-03-01 11:04:35+00:00",
        );
        sink.record(
            TimestampLoss::AttributeValue,
            SitedRef::new(None, &path("dateObserved")),
            "2026-03-01 11:04:36+00:00",
        );

        let entries = entries(sink);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, loss(TimestampLoss::AttributeValue, "dateObserved"));
        assert_eq!(entries[0].1.occurrences().get(), 2);
        assert_eq!(entries[0].1.example.as_ref(), "2026-03-01 11:04:35+00:00");
    }

    #[test]
    fn two_attributes_that_lose_a_timestamp_are_two_records_in_the_order_they_failed() {
        let sink = UnreadableTimestamps::new();
        sink.record(TimestampLoss::ObservedAt, SitedRef::new(None, &path("dateObservedTo")), "later");
        sink.record(TimestampLoss::ObservedAt, SitedRef::new(None, &path("dateObserved")), "earlier");

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0.attribute, Sited::new(None, path("dateObservedTo")));
        assert_eq!(entries[1].0.attribute, Sited::new(None, path("dateObserved")));
    }

    #[test]
    fn one_attribute_losing_two_different_timestamps_is_two_records() {
        let sink = UnreadableTimestamps::new();
        sink.record(TimestampLoss::ObservedAt, SitedRef::new(None, &path("temperature")), "not a timestamp");
        sink.record(TimestampLoss::ExpiresAt, SitedRef::new(None, &path("temperature")), "tomorrow");

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, loss(TimestampLoss::ObservedAt, "temperature"));
        assert_eq!(entries[0].1.example.as_ref(), "not a timestamp");
        assert_eq!(entries[1].0, loss(TimestampLoss::ExpiresAt, "temperature"));
        assert_eq!(entries[1].1.example.as_ref(), "tomorrow");
    }

    #[test]
    fn losses_counted_before_they_arrive_join_the_record_of_their_attribute_keeping_its_first_text() {
        let sink = UnreadableTimestamps::new();
        sink.record_occurrences(
            TimestampLoss::ObservedAt,
            SitedRef::new(None, &path("temperature")),
            "soon",
            NonZeroU64::new(3).unwrap(),
        );
        sink.record(TimestampLoss::ObservedAt, SitedRef::new(None, &path("temperature")), "later");
        sink.record_occurrences(
            TimestampLoss::AttributeValue,
            SitedRef::new(None, &path("dateObserved")),
            "never",
            NonZeroU64::new(2).unwrap(),
        );

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, loss(TimestampLoss::ObservedAt, "temperature"));
        assert_eq!((entries[0].1.example.as_ref(), entries[0].1.occurrences().get()), ("soon", 4));
        assert_eq!(entries[1].0, loss(TimestampLoss::AttributeValue, "dateObserved"));
        assert_eq!((entries[1].1.example.as_ref(), entries[1].1.occurrences().get()), ("never", 2));
    }

    #[test]
    fn a_sub_attribute_is_a_record_of_its_own_named_by_its_path() {
        let accuracy = AttributePath::new(name("temperature"), vec![name("accuracy")], Vec::new());
        let sink = UnreadableTimestamps::new();
        sink.record(TimestampLoss::ObservedAt, SitedRef::new(None, &path("temperature")), "soon");
        sink.record(TimestampLoss::ObservedAt, SitedRef::new(None, &accuracy), "later");

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].0.attribute.to_string(), "temperature.accuracy");
    }

    #[test]
    fn the_same_attribute_and_loss_meet_again_in_one_record_not_two() {
        let sink = UnreadableTimestamps::new();
        sink.record(TimestampLoss::ExpiresAt, SitedRef::new(None, &path("until")), "one");
        sink.record(TimestampLoss::ExpiresAt, SitedRef::new(None, &path("until")), "two");

        let entries = entries(sink);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1.occurrences().get(), 2);
    }

    #[test]
    fn one_attribute_of_two_items_of_one_entity_template_is_two_records() {
        let label = EntityLabel::new("models").unwrap();
        let (second, third) = (
            EntitySite::new(label.clone(), Some(ItemPosition::of_index(1))),
            EntitySite::new(label, Some(ItemPosition::of_index(2))),
        );
        let code = path("code");
        let sink = UnreadableTimestamps::new();
        sink.record(TimestampLoss::AttributeValue, SitedRef::new(Some(&second), &code), "one");
        sink.record(TimestampLoss::AttributeValue, SitedRef::new(Some(&third), &code), "two");
        sink.record(TimestampLoss::AttributeValue, SitedRef::new(Some(&second), &code), "three");

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0.attribute.to_string(), "models[2].code");
        assert_eq!(entries[0].1.occurrences().get(), 2);
        assert_eq!(entries[1].0.attribute.to_string(), "models[3].code");
    }
}
