use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample};
use cassiopeia_ir::sited::Sited;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use derive_more::{Deref, Into};

/// The `datasetId`s holding a comma that the items of an attribute declaration's `each` rendered in
/// one batch, one record per attribute or sub-attribute of each entity, named by its path.
///
/// A comma is legal in a URI, which is all ETSI GS CIM 009 v1.9.1 clause 4.5.5.1 asks of a
/// `datasetId`, but the `datasetId` query parameter of the NGSI-LD API is a comma-separated list of
/// URIs (clauses 6.4.3.2, 6.5.3.1 and 6.18.3.2), so no consumer could select such an instance. The
/// item's instance is dropped, and the run names the loss once per attribute, with the first
/// `datasetId` it met and how many instances it dropped.
#[derive(Default, Deref, Into)]
pub struct CommaDatasetIds(BatchSink<Sited<AttributePath>, CountedExample>);

impl CommaDatasetIds {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> CommaDatasetIds {
        CommaDatasetIds::default()
    }

    /// Records that an item of the declaration `attribute` rendered `dataset_id`, which holds a
    /// comma, and its instance was dropped.
    ///
    /// The first `datasetId` an attribute drops is kept as its example; every later one is counted
    /// against that same record.
    pub fn record(&self, attribute: Sited<AttributePath>, dataset_id: &str) {
        self.0.tally_owned(attribute, || CountedExample::first(dataset_id));
    }
}

#[cfg(test)]
mod tests {
    use crate::comma_dataset_ids::CommaDatasetIds;
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_ir::sited::Sited;
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    fn count() -> Sited<AttributePath> {
        Sited::new(None, AttributePath::top_level(NameBuf::new("count").unwrap()))
    }

    #[test]
    fn one_attribute_keeps_its_first_dataset_id_and_counts_every_drop() {
        let sink = CommaDatasetIds::new();
        sink.record(count(), "urn:ngsi-ld:Dataset:a,b");
        sink.record(count(), "urn:ngsi-ld:Dataset:c,d");

        let entries: Vec<_> = BatchSink::from(sink).into_entries().collect();

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, count());
        assert_eq!(&*entries[0].1.example, "urn:ngsi-ld:Dataset:a,b");
        assert_eq!(entries[0].1.occurrences.get(), 2);
    }
}
