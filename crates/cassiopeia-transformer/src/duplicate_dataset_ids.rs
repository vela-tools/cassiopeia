use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample};
use cassiopeia_ir::{sited::Sited, sited_ref::SitedRef};
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use derive_more::{Deref, Into};

/// What the example of a duplicate names for instances that both resolved to the default instance.
pub const DEFAULT_INSTANCE: &str = "@none";

/// The instances one batch dropped because an earlier instance of the same attribute resolved to
/// the same `datasetId`, or both to the default instance, one record per attribute or
/// sub-attribute, named by its path.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5 tells the instances of a multi-attribute apart by their
/// `datasetId`, so two of one dataset cannot both be written: the first is kept, every later one is
/// dropped, and the run names the loss once per attribute, with the first dataset it met and how
/// many instances it dropped.
#[derive(Default, Deref, Into)]
pub struct DuplicateDatasetIds(BatchSink<Sited<AttributePath>, CountedExample>);

impl DuplicateDatasetIds {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> DuplicateDatasetIds {
        DuplicateDatasetIds::default()
    }

    /// Records that an instance of `attribute` was dropped because an earlier one resolved to the
    /// `datasetId` `dataset`, which is [`DEFAULT_INSTANCE`] for the default instance.
    pub fn record(&self, attribute: SitedRef<'_, AttributePath>, dataset: &str) {
        // The sink owns the keys it files, so the path is copied once, when the attribute's first
        // loss opens its record.
        self.0.tally(&attribute, || (attribute.to_owned_sited(), CountedExample::first(dataset)));
    }
}

#[cfg(test)]
mod tests {
    use crate::duplicate_dataset_ids::DuplicateDatasetIds;
    use cassiopeia_batch_sink::{batch_sink::BatchSink, recurring::Recurring};
    use cassiopeia_ir::sited_ref::SitedRef;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    #[test]
    fn every_duplicate_of_one_attribute_is_counted_against_one_record_keeping_the_first_dataset() {
        let sink = DuplicateDatasetIds::new();
        let reading = AttributePath::top_level(NameBuf::new("reading").unwrap());
        sink.record(SitedRef::new(None, &reading), "urn:ngsi-ld:D:a");
        sink.record(SitedRef::new(None, &reading), "@none");

        let entries = BatchSink::from(sink).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1.example.as_ref(), "urn:ngsi-ld:D:a");
        assert_eq!(entries[0].1.occurrences().get(), 2);
    }
}
