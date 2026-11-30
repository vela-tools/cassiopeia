use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample};
use cassiopeia_ir::{sited::Sited, sited_ref::SitedRef};
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use derive_more::{Deref, Into};

/// The `datasetId` texts one batch could not write, one record per attribute or sub-attribute of
/// each entity, named by its path.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5.1 admits only a URI, or `@none`, as a `datasetId`. An
/// instance whose `datasetId` is any other text cannot be written as the instance the mapping
/// declared: written without it, it would become the attribute's default instance. The instance, or
/// the single attribute, is dropped instead, and the run names the loss once per attribute, with the
/// first text it met and how many declarations it dropped.
#[derive(Default, Deref, Into)]
pub struct UnusableDatasetIds(BatchSink<Sited<AttributePath>, CountedExample>);

impl UnusableDatasetIds {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> UnusableDatasetIds {
        UnusableDatasetIds::default()
    }

    /// Records that a declaration of `attribute` was given `text` as its `datasetId`, which is no
    /// absolute URI, and was dropped.
    ///
    /// The first text an attribute fails on is kept as its example; every later one is counted
    /// against that same record.
    pub fn record(&self, attribute: SitedRef<'_, AttributePath>, text: &str) {
        // The sink owns the keys it files, so the path is copied once, when the attribute's first
        // loss opens its record; every later loss is looked up by reference.
        self.0.tally(&attribute, || (attribute.to_owned_sited(), CountedExample::first(text)));
    }
}

#[cfg(test)]
mod tests {
    use crate::unusable_dataset_ids::UnusableDatasetIds;
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_ir::{entity_site::EntitySite, sited_ref::SitedRef};
    use cassiopeia_mapping::{document::entity_label::EntityLabel, template::item_position::ItemPosition};
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    /// The path of the top-level attribute `value`.
    fn path(value: &str) -> AttributePath {
        AttributePath::top_level(NameBuf::new(value).expect("valid name"))
    }

    /// Every entry of `sink` as its attribute, example text, and count, in the order the entries
    /// were opened.
    fn entries(sink: UnusableDatasetIds) -> Vec<(String, String, u64)> {
        BatchSink::from(sink)
            .into_entries()
            .map(|(attribute, record)| (attribute.to_string(), record.example.into_string(), record.occurrences.get()))
            .collect()
    }

    fn entry(attribute: &str, example: &str, occurrences: u64) -> (String, String, u64) {
        (attribute.to_owned(), example.to_owned(), occurrences)
    }

    #[test]
    fn a_fresh_sink_holds_nothing() {
        assert!(UnusableDatasetIds::new().is_empty());
    }

    #[test]
    fn two_texts_for_one_attribute_are_one_entry_keeping_the_first_text() {
        let sink = UnusableDatasetIds::new();
        sink.record(SitedRef::new(None, &path("temperature")), "gfs model");
        sink.record(SitedRef::new(None, &path("temperature")), "datasets/gfs");

        assert_eq!(entries(sink), [entry("temperature", "gfs model", 2)]);
    }

    #[test]
    fn two_attributes_are_two_entries_in_the_order_they_failed() {
        let sink = UnusableDatasetIds::new();
        sink.record(SitedRef::new(None, &path("temperature")), "gfs model");
        sink.record(SitedRef::new(None, &path("humidity")), "x y");

        assert_eq!(entries(sink), [entry("temperature", "gfs model", 1), entry("humidity", "x y", 1)]);
    }

    #[test]
    fn one_attribute_of_two_items_of_one_entity_template_is_two_entries() {
        let label = EntityLabel::new("models").unwrap();
        let (second, third) = (
            EntitySite::new(label.clone(), Some(ItemPosition::of_index(1))),
            EntitySite::new(label, Some(ItemPosition::of_index(2))),
        );
        let code = path("code");
        let sink = UnusableDatasetIds::new();
        sink.record(SitedRef::new(Some(&second), &code), "gfs model");
        sink.record(SitedRef::new(Some(&third), &code), "x y");
        sink.record(SitedRef::new(Some(&second), &code), "datasets/gfs");

        assert_eq!(entries(sink), [entry("models[2].code", "gfs model", 2), entry("models[3].code", "x y", 1)]);
    }
}
