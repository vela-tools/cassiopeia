use crate::kept_record::KeptRecord;
use cassiopeia_mapping::{
    dataset_keyed_declaration::DatasetKeyedIndex,
    instance_key::InstanceKey,
    observation_slot::SlotIndex,
    template::record_bindings::RecordBindings,
};
use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
use getset::{CopyGetters, Getters};
use serde_json::Value as JsonValue;

/// Which of a fragment's records one slot of its mapping kept: the newest record the fragment
/// carries, or one of the others it was observed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordChoice {
    /// The fragment's own record, the one observed last over every template of the mapping.
    Newest,
    /// The record at this position among [`ObservedRecords`]'s.
    Observed(usize),
}

/// One instance a declaration keyed by `datasetId` gives the entity, and the record it was kept from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceChoice {
    /// The declaration giving the instance.
    keyed: DatasetKeyedIndex,
    /// The instance, by the `datasetId` its record names for it.
    key: InstanceKey,
    /// The record the instance was kept from.
    choice: RecordChoice,
}

impl InstanceChoice {
    /// The instance `key` the declaration `keyed` gives, kept from the record `choice` names.
    #[must_use]
    pub const fn new(keyed: DatasetKeyedIndex, key: InstanceKey, choice: RecordChoice) -> InstanceChoice {
        InstanceChoice { keyed, key, choice }
    }
}

/// The instances a declaration gives the entity against one record, and the record they were kept
/// from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, CopyGetters, Getters)]
pub struct KeptInstance {
    /// The instance, by the `datasetId` its record names for it, or `None` for every instance the
    /// declaration gives against the record: one not keyed by `datasetId` gives one, and a fragment
    /// that kept every attribute from one record keeps every instance of it.
    #[getset(get = "pub")]
    key: Option<InstanceKey>,
    /// The record the instances were kept from.
    #[getset(get_copy = "pub")]
    choice: RecordChoice,
}

impl KeptInstance {
    /// Every instance the declaration gives against the record `choice` names.
    #[must_use]
    pub const fn every(choice: RecordChoice) -> KeptInstance {
        KeptInstance { key: None, choice }
    }

    /// The instance `key`, kept from the record `choice` names.
    #[must_use]
    pub const fn keyed(key: InstanceKey, choice: RecordChoice) -> KeptInstance {
        KeptInstance { key: Some(key), choice }
    }

    /// Whether the instance a record names by the dataset `dataset` is one of these, `None` naming
    /// no instance that can be written.
    #[must_use]
    pub fn admits(&self, dataset: Option<&DatasetReference>) -> bool {
        self.key.as_ref().is_none_or(|kept| kept.dataset() == dataset)
    }
}

/// The records a current-state fragment carries besides its newest one, for the slots and the
/// instances that kept another.
///
/// A mapping whose attributes carry distinct `observedAt` templates ranks each template in a slot of
/// its own, so one attribute can come from a different record than another (ETSI GS CIM 009 v1.9.1
/// clause 4.5.5.3), and a declaration keyed by the `datasetId` each record renders gives one instance
/// per `datasetId` its records named, each from the record it was observed last in (clause 4.5.5).
/// Each record is held once, however many slots and instances kept it.
#[derive(Debug, Clone, PartialEq)]
pub struct ObservedRecords {
    /// The records some slot or instance kept that are not the newest one, each once, with what each
    /// binds.
    records: Vec<KeptRecord>,
    /// The record each slot kept, slot by slot.
    by_slot: Vec<RecordChoice>,
    /// The instances of every declaration keyed by `datasetId`, in the order their `datasetId`s first
    /// appear in the source, each once for every declaration through which the record kept for it
    /// names it.
    by_instance: Vec<InstanceChoice>,
}

impl ObservedRecords {
    /// The records `records`, chosen by each slot as `by_slot` says and by each instance as
    /// `by_instance` says.
    #[must_use]
    pub const fn new(records: Vec<KeptRecord>, by_slot: Vec<RecordChoice>, by_instance: Vec<InstanceChoice>) -> ObservedRecords {
        ObservedRecords { records, by_slot, by_instance }
    }

    /// The record `slot` kept; the newest for a slot the records do not know.
    #[must_use]
    pub fn choice(&self, slot: SlotIndex) -> RecordChoice {
        self.by_slot.get(slot.get()).copied().unwrap_or(RecordChoice::Newest)
    }

    /// Each instance the declaration `keyed` gives, with the record it was kept from, in the order
    /// the instances are written.
    pub fn instance_choices(&self, keyed: DatasetKeyedIndex) -> impl Iterator<Item = KeptInstance> + '_ {
        self.by_instance
            .iter()
            .filter(move |instance| instance.keyed == keyed)
            // Each kept instance owns its key, apart from the records' choices.
            .map(|instance| KeptInstance::keyed(instance.key.clone(), instance.choice))
    }

    /// The record `choice` names, `None` for the newest one, which the fragment holds itself, or for
    /// a position past the records held.
    #[must_use]
    pub fn record(&self, choice: RecordChoice) -> Option<&JsonValue> {
        self.kept(choice).map(|kept| &**kept.record())
    }

    /// What the record `choice` names binds, `None` for the newest one, which the fragment holds
    /// itself, or for a position past the records held.
    #[must_use]
    pub fn bindings(&self, choice: RecordChoice) -> Option<&RecordBindings> {
        self.kept(choice).map(KeptRecord::bindings)
    }

    /// The record `choice` names, with what it binds.
    fn kept(&self, choice: RecordChoice) -> Option<&KeptRecord> {
        match choice {
            RecordChoice::Newest => None,
            RecordChoice::Observed(index) => self.records.get(index),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        kept_record::KeptRecord,
        observed_records::{InstanceChoice, KeptInstance, ObservedRecords, RecordChoice},
    };
    use cassiopeia_mapping::{dataset_keyed_declaration::DatasetKeyedIndex, instance_key::InstanceKey, observation_slot::SlotIndex};
    use cassiopeia_ngsi_ld::entity::dataset_reference::DatasetReference;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn each_slot_names_the_record_it_kept() {
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"a": 1}).into())],
            vec![RecordChoice::Observed(0), RecordChoice::Newest],
            Vec::new(),
        );

        assert_eq!(observed.choice(SlotIndex::new(0)), RecordChoice::Observed(0));
        assert_eq!(observed.record(observed.choice(SlotIndex::new(0))), Some(&json!({"a": 1})));
        assert_eq!(observed.choice(SlotIndex::new(1)), RecordChoice::Newest);
        assert_eq!(observed.record(RecordChoice::Newest), None);
    }

    fn dataset(text: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::read(text).unwrap())
    }

    #[test]
    fn each_keyed_declaration_names_its_own_instances_and_their_records_in_order() {
        let [first, second] = [DatasetKeyedIndex::new(0), DatasetKeyedIndex::new(1)];
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"a": 1}).into()), KeptRecord::unbound(json!({"a": 2}).into())],
            Vec::new(),
            vec![
                InstanceChoice::new(first, dataset("urn:ngsi-ld:Dataset:gfs"), RecordChoice::Observed(1)),
                InstanceChoice::new(first, dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Newest),
                InstanceChoice::new(second, InstanceKey::Unwritable, RecordChoice::Observed(0)),
            ],
        );

        assert_eq!(
            observed.instance_choices(first).collect::<Vec<_>>(),
            [
                KeptInstance::keyed(dataset("urn:ngsi-ld:Dataset:gfs"), RecordChoice::Observed(1)),
                KeptInstance::keyed(dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Newest),
            ]
        );
        assert_eq!(
            observed.instance_choices(second).collect::<Vec<_>>(),
            [KeptInstance::keyed(InstanceKey::Unwritable, RecordChoice::Observed(0))]
        );
        assert_eq!(observed.instance_choices(DatasetKeyedIndex::new(2)).count(), 0);
    }

    #[test]
    fn a_kept_instance_admits_its_own_dataset_and_every_instance_admits_any() {
        let gfs = DatasetReference::read("urn:ngsi-ld:Dataset:gfs").unwrap();
        let kept = KeptInstance::keyed(dataset("urn:ngsi-ld:Dataset:gfs"), RecordChoice::Newest);
        let unwritable = KeptInstance::keyed(InstanceKey::Unwritable, RecordChoice::Newest);

        assert!(kept.admits(Some(&gfs)));
        assert!(!kept.admits(Some(&DatasetReference::Default)));
        assert!(!kept.admits(None));
        assert!(unwritable.admits(None));
        assert!(!unwritable.admits(Some(&gfs)));
        assert!(KeptInstance::every(RecordChoice::Newest).admits(Some(&gfs)));
        assert!(KeptInstance::every(RecordChoice::Newest).admits(None));
        assert_eq!(kept.choice(), RecordChoice::Newest);
        assert_eq!(kept.key(), &Some(dataset("urn:ngsi-ld:Dataset:gfs")));
    }

    #[test]
    fn a_slot_or_record_the_records_do_not_know_falls_back_to_the_newest() {
        let observed = ObservedRecords::new(Vec::new(), Vec::new(), Vec::new());

        assert_eq!(observed.choice(SlotIndex::new(3)), RecordChoice::Newest);
        assert_eq!(observed.record(RecordChoice::Observed(0)), None);
    }
}
