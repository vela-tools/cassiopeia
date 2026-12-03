use cassiopeia_ir::observed_records::KeptInstance;
use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;

/// Which of a top-level attribute's instances one resolution renders.
///
/// The instances of one attribute can be observed at distinct times and kept from distinct records
/// (ETSI GS CIM 009 v1.9.1 clause 4.5.5.3 resolves each instance on its own). Each record then
/// renders only the instances kept from it, so nothing an instance that was not kept from it holds
/// is read, or reported, off it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstanceSelection<'a> {
    /// Every instance.
    All,
    /// The instances kept from the record: the declaration at each position, with which of the
    /// instances it gives against the record were kept.
    Only(&'a [(usize, &'a KeptInstance)]),
}

impl InstanceSelection<'_> {
    /// Whether some instance of the declaration at `declaration` is rendered.
    pub(crate) fn selects(self, declaration: usize) -> bool {
        match self {
            InstanceSelection::All => true,
            InstanceSelection::Only(kept) => kept.iter().any(|(selected, _)| *selected == declaration),
        }
    }

    /// Whether the instance of the declaration at `declaration` that names `dataset`, `None` naming
    /// no instance that can be written, is rendered.
    pub(crate) fn admits(self, declaration: usize, dataset: Option<&DatasetReference>) -> bool {
        match self {
            InstanceSelection::All => true,
            InstanceSelection::Only(kept) => kept.iter().any(|(selected, instances)| *selected == declaration && instances.admits(dataset)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute::instance_selection::InstanceSelection;
    use cassiopeia_ir::observed_records::{KeptInstance, RecordChoice};
    use cassiopeia_mapping::instance_key::InstanceKey;
    use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;

    fn dataset(text: &str) -> DatasetReference {
        DatasetReference::read(text).unwrap()
    }

    #[test]
    fn every_instance_is_rendered_unless_some_are_named() {
        let every = KeptInstance::every(RecordChoice::Newest);
        let kept = [(0, &every), (2, &every)];

        assert!(InstanceSelection::All.selects(7));
        assert!(InstanceSelection::Only(&kept).selects(2));
        assert!(!InstanceSelection::Only(&kept).selects(1));
    }

    #[test]
    fn a_declaration_kept_for_one_dataset_renders_only_that_dataset_s_instance() {
        let bike = KeptInstance::keyed(InstanceKey::Instance(dataset("urn:ngsi-ld:Dataset:bike")), RecordChoice::Newest);
        let kept = [(1, &bike)];
        let selection = InstanceSelection::Only(&kept);

        assert!(selection.admits(1, Some(&dataset("urn:ngsi-ld:Dataset:bike"))));
        assert!(!selection.admits(1, Some(&dataset("urn:ngsi-ld:Dataset:ebike"))));
        assert!(!selection.admits(1, None));
        assert!(!selection.admits(0, Some(&dataset("urn:ngsi-ld:Dataset:bike"))));
        assert!(InstanceSelection::All.admits(1, None));
    }
}
