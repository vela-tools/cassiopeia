use crate::{
    entity::{Entity, EntityParts},
    entity_relationships::EntityRelationships,
    observed_records::{KeptInstance, ObservedRecords, RecordChoice},
    relationship_key::RelationshipKey,
    shared_record::SharedRecord,
};
use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    dataset_keyed_declaration::DatasetKeyedIndex,
    document::attribute_instances::AttributeInstances,
    observation_slot::{AttributeSlots, SlotIndex},
    template::{input_reading::InputReading, record_bindings::RecordBindings, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::entity::{ngsi_ld_uri::NgsiLdUri, scope::NgsiLdScope};
use chrono::{DateTime, Utc};
use getset::Getters;
use serde_json::Value as JsonValue;
use smallvec::{SmallVec, smallvec};
use std::sync::Arc;
use vec1::smallvec_v1::SmallVec1;

/// One source record paired with the entity template that renders it into attributes, and with what
/// the input it came from is read with.
///
/// Each fragment resolves through its own entity template against its own record: a current-state
/// join of a static geometry mapping and a temporal state mapping keeps each template's record
/// distinct rather than merging them, so two templates that happen to read the same column do not
/// collide. A template whose attributes are observed at distinct times can keep several records of
/// one entity, one per slot it ranks them in; the fragment then carries them beside its own record,
/// which is the one observed last, and each attribute resolves against the record its slot kept.
#[derive(Debug, Clone, Getters)]
#[getset(get = "pub")]
pub struct AssembledFragment {
    /// The source record, exactly as the source gave it: the one observed last, for a mapping whose
    /// records are ranked.
    record: SharedRecord,
    /// The records some slot of the template kept besides `record`, or `None` when every attribute
    /// comes from `record`.
    observed: Option<Box<ObservedRecords>>,
    /// The entity template that renders the record.
    template: Arc<CompiledEntityTemplate>,
    /// What the template reads the record with: its input's run variables and the zone its times are
    /// in.
    reading: InputReading,
    /// What `record` binds the template to read beside it.
    bindings: RecordBindings,
}

impl AssembledFragment {
    /// Pairs a source record, with what it binds, and the records the slots of its entity template
    /// kept besides it, with the template that renders them and what they are read with.
    #[must_use]
    pub const fn new(
        record: SharedRecord,
        bindings: RecordBindings,
        observed: Option<Box<ObservedRecords>>,
        template: Arc<CompiledEntityTemplate>,
        reading: InputReading,
    ) -> AssembledFragment {
        AssembledFragment {
            record,
            observed,
            template,
            reading,
            bindings,
        }
    }

    /// Which record the slot `slot` of the fragment's entity template kept: its own record for an attribute
    /// no slot ranks, and for a fragment whose slots all kept it.
    #[must_use]
    pub fn choice(&self, slot: Option<SlotIndex>) -> RecordChoice {
        match (slot, self.observed.as_deref()) {
            (Some(slot), Some(observed)) => observed.choice(slot),
            (None, _) | (Some(_), None) => RecordChoice::Newest,
        }
    }

    /// Each instance the declaration `keyed` gives, with the record it was kept from, in the order
    /// the instances are written: every instance of its own record for a fragment that kept every
    /// attribute from it.
    #[must_use]
    pub fn instance_choices(&self, keyed: DatasetKeyedIndex) -> SmallVec<[KeptInstance; 1]> {
        self.observed.as_deref().map_or_else(
            || smallvec![KeptInstance::every(RecordChoice::Newest)],
            |observed| observed.instance_choices(keyed).collect(),
        )
    }

    /// The instances the declaration at `declaration` of the top-level attribute at `attribute` gives,
    /// with the records they were kept from, in the order they are written: one for each `datasetId`
    /// its records named for a declaration keyed by `datasetId`, and for any other every instance it
    /// gives against the record its slot kept.
    #[must_use]
    pub fn declaration_choices(&self, attribute: usize, declaration: usize) -> SmallVec<[KeptInstance; 1]> {
        let plan = self.template.observation_plan();
        if let Some(keyed) = plan.keyed_index(attribute, declaration) {
            return self.instance_choices(keyed);
        }
        let slots = plan.slots_of(attribute);
        let slot = match self.template.attributes().get_index(attribute) {
            Some((_, AttributeInstances::Multiple(_))) => slots.and_then(|slots| slots.instance(declaration)),
            Some((_, AttributeInstances::Single(_))) | None => slots.and_then(AttributeSlots::declaration),
        };
        smallvec![KeptInstance::every(self.choice(slot))]
    }

    /// Whether the entity is written with the objects the record `choice` names gave the relationship
    /// recorded under `key`: the record is one that the declaration holding the relationship, as the
    /// relationship itself or beneath it, was kept from (ETSI GS CIM 009 v1.9.1 clause 4.5.5.3).
    ///
    /// A declaration keyed by the `datasetId` each record, or each item of its `each`, renders is
    /// kept from one record per dataset its records named, so the objects a record gave under a key
    /// naming a dataset are taken exactly when it is the record that dataset's instance was kept from
    /// (clause 4.5.5), whether the relationship is the declaration itself, a `Relationship` or a
    /// `ListRelationship` (clauses 4.5.3 and 4.5.22), or nested beneath it. Objects minted under a key
    /// naming no dataset belong to the instance whose `datasetId` names none that can be written.
    #[must_use]
    pub fn takes_objects(&self, key: &RelationshipKey, choice: RecordChoice) -> bool {
        let (name, instance) = key.top_level();
        let dataset = key.top_level_dataset();
        self.template.attributes().get_index_of(name).is_some_and(|attribute| {
            self.declaration_choices(attribute, instance.map_or(0, usize::from))
                .iter()
                .any(|kept| kept.choice() == choice && kept.admits(dataset))
        })
    }

    /// The record `choice` names.
    #[must_use]
    pub fn record_of(&self, choice: RecordChoice) -> &JsonValue {
        self.observed.as_deref().and_then(|observed| observed.record(choice)).unwrap_or(&*self.record)
    }

    /// What the record `choice` names binds.
    #[must_use]
    pub fn bindings_of(&self, choice: RecordChoice) -> &RecordBindings {
        self.observed
            .as_deref()
            .and_then(|observed| observed.bindings(choice))
            .unwrap_or(&self.bindings)
    }

    /// What the fragment's templates read for the record `choice` names: the record, what its input
    /// is read with, and what the record binds.
    #[must_use]
    pub fn input(&self, choice: RecordChoice) -> TemplateInput<'_> {
        TemplateInput::new(self.record_of(choice), &self.reading).with_bindings(self.bindings_of(choice))
    }
}

/// The fragments contributing to one emit-unit. One in the common case; several when more than one
/// entity template targets a single entity id (the current-state join). The inline capacity of one keeps the
/// single-fragment case off the heap, and the list holds at least one fragment by its type.
pub type AssembledFragments = SmallVec1<[AssembledFragment; 1]>;

/// The owned constituent parts of an [`AssembledEntity`], produced by [`AssembledEntity::into_parts`].
///
/// Each field is the [`AssembledEntity`] field of the same name.
#[derive(Debug)]
pub struct AssembledEntityParts {
    /// The entity's base identifier, shared by every fragment.
    pub id: NgsiLdUri,
    /// The entity's scope, when one was resolved.
    pub scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt`, when one was resolved (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    pub expires_at: Option<DateTime<Utc>>,
    /// Every relationship object minted for the entity: top-level, nested, and per instance.
    pub relationships: EntityRelationships,
    /// One record, with its entity template and reading, per fragment.
    pub fragments: AssembledFragments,
}

/// One entity id's fragments, assembled from the store and ready for extraction.
///
/// Temporality now lives on attributes (ETSI GS CIM 009 v1.9.1 clause 4.5.5), so the resolver keys
/// its store by the base entity id and every mapping and every observation of that id merges into one
/// assembly. Each emit-unit the store returns becomes one `AssembledEntity`: a current-state unit
/// carries every mapping's fragment for the id, and a series unit carries one observation's fragment.
/// The relationships are read once and attach to every unit of the id.
#[derive(Debug, Clone, Getters)]
#[getset(get = "pub")]
pub struct AssembledEntity {
    /// The entity's base identifier, shared by every fragment.
    id: NgsiLdUri,
    /// The entity's scope, when one was resolved.
    scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt`, when one was resolved (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    expires_at: Option<DateTime<Utc>>,
    /// Every relationship object minted for the entity: top-level, nested, and per instance.
    relationships: EntityRelationships,
    /// One record, with its entity template and reading, per fragment, each rendered through
    /// its own template against its own record.
    fragments: AssembledFragments,
}

impl AssembledEntity {
    /// Assembles an entity from its id, scope, entity `expiresAt`, relationships, and one or more
    /// fragments.
    #[must_use]
    pub const fn new(
        id: NgsiLdUri,
        scope: Option<NgsiLdScope>,
        expires_at: Option<DateTime<Utc>>,
        relationships: EntityRelationships,
        fragments: AssembledFragments,
    ) -> AssembledEntity {
        AssembledEntity {
            id,
            scope,
            expires_at,
            relationships,
            fragments,
        }
    }

    /// Assembles a single-fragment entity from an [`Entity`] and the entity template that produced it, its
    /// record read with no run variables and no zone.
    ///
    /// The entity's already-resolved values and metadata are discarded: an assembled entity holds only
    /// what extraction needs, namely the source record, its template, and the relationship objects.
    #[must_use]
    pub fn from_single(entity: Entity, template: Arc<CompiledEntityTemplate>) -> AssembledEntity {
        let EntityParts {
            id,
            data,
            scope,
            expires_at,
            relationships,
            instance_relationships,
            nested_relationships,
            ..
        } = entity.into_parts();
        AssembledEntity {
            id,
            scope,
            expires_at,
            relationships: EntityRelationships::new(relationships, nested_relationships, instance_relationships),
            fragments: AssembledFragments::new(AssembledFragment::new(
                SharedRecord::new(data),
                RecordBindings::none(),
                None,
                template,
                InputReading::none(),
            )),
        }
    }

    /// Deconstructs the assembled entity into its owned parts, consuming it.
    #[must_use]
    pub fn into_parts(self) -> AssembledEntityParts {
        AssembledEntityParts {
            id: self.id,
            scope: self.scope,
            expires_at: self.expires_at,
            relationships: self.relationships,
            fragments: self.fragments,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        assembled_entity::{AssembledEntity, AssembledEntityParts, AssembledFragment},
        entity::Entity,
        instance_index::InstanceIndex,
        kept_record::KeptRecord,
        observed_records::{InstanceChoice, KeptInstance, ObservedRecords, RecordChoice},
        relationships::{InstanceObjects, InstanceRelationships},
    };
    use cassiopeia_mapping::{
        compiled::compiled_entity_template::CompiledEntityTemplate,
        dataset_keyed_declaration::DatasetKeyedIndex,
        instance_key::InstanceKey,
        observation_slot::SlotIndex,
        template::{input_reading::InputReading, record_bindings::RecordBindings, runner::TemplateRunner},
    };
    use cassiopeia_mapping_v4::read::compile;
    use cassiopeia_mapping_v5::read::compile as compile_v5;
    use cassiopeia_ngsi_ld::entity::{dataset_reference::DatasetReference, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use chrono::{TimeZone, Utc};
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, sync::Arc};

    fn template() -> Arc<CompiledEntityTemplate> {
        let document = r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "S-{{ id }}" }, attributes: { v: { source: "{{ v }}" } } }"#;
        let (mapping, _) = compile(document, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        Arc::clone(&mapping.entities()[0])
    }

    fn urn() -> NgsiLdUri {
        "urn:ngsi-ld:Sensor:1".parse::<NgsiLdUri>().unwrap()
    }

    /// The instance the dataset `text` names.
    fn dataset(text: &str) -> InstanceKey {
        InstanceKey::Instance(DatasetReference::read(text).unwrap())
    }

    #[test]
    fn a_fragment_without_observed_records_resolves_every_slot_against_its_own_record() {
        let fragment = AssembledFragment::new(json!({"v": 1}).into(), RecordBindings::none(), None, template(), InputReading::none());

        assert_eq!(fragment.choice(Some(SlotIndex::new(0))), RecordChoice::Newest);
        assert_eq!(fragment.choice(None), RecordChoice::Newest);
        assert_eq!(fragment.record_of(RecordChoice::Observed(0)), &json!({"v": 1}));
        assert_eq!(
            fragment.instance_choices(DatasetKeyedIndex::new(0)).as_slice(),
            [KeptInstance::every(RecordChoice::Newest)]
        );
    }

    #[test]
    fn a_fragment_resolves_each_slot_against_the_record_it_kept() {
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"v": 0}).into())],
            vec![RecordChoice::Observed(0), RecordChoice::Newest],
            vec![
                InstanceChoice::new(DatasetKeyedIndex::new(0), dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Observed(0)),
                InstanceChoice::new(DatasetKeyedIndex::new(0), dataset("urn:ngsi-ld:Dataset:gfs"), RecordChoice::Newest),
            ],
        );
        let fragment = AssembledFragment::new(
            json!({"v": 1}).into(),
            RecordBindings::none(),
            Some(Box::new(observed)),
            template(),
            InputReading::none(),
        );

        let first = fragment.choice(Some(SlotIndex::new(0)));
        assert_eq!(fragment.record_of(first), &json!({"v": 0}));
        assert_eq!(fragment.record_of(fragment.choice(Some(SlotIndex::new(1)))), &json!({"v": 1}));
        assert_eq!(fragment.record_of(fragment.choice(None)), &json!({"v": 1}));
        assert_eq!(
            fragment.instance_choices(DatasetKeyedIndex::new(0)).as_slice(),
            [
                KeptInstance::keyed(dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Observed(0)),
                KeptInstance::keyed(dataset("urn:ngsi-ld:Dataset:gfs"), RecordChoice::Newest),
            ]
        );
    }

    #[test]
    fn the_entity_takes_each_relationship_s_objects_from_the_record_its_declaration_was_kept_from() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            attributes: {
                temperature: {
                    source: "{{ t }}",
                    properties: {
                        observedAt: { source: "{{ t_at }}" },
                        measuredBy: { type: "Relationship", target: { entity: "Device" }, source: "{{ device }}" },
                    },
                },
                hasSite: { type: "Relationship", target: { entity: "Site" }, source: "{{ site }}", properties: { observedAt: { source: "{{ site_at }}" } } },
                servedBy: { type: "ListRelationship", target: { entity: "Line" }, source: "{{ lines }}" },
            },
        }"#;
        let (mapping, _) = compile(document, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        // Slot 0 ranks `temperature` and kept the earlier record; slot 1 ranks `hasSite` and kept the
        // newest one.
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"v": 0}).into())],
            vec![RecordChoice::Observed(0), RecordChoice::Newest],
            Vec::new(),
        );
        let fragment = AssembledFragment::new(
            json!({"v": 1}).into(),
            RecordBindings::none(),
            Some(Box::new(observed)),
            Arc::clone(&mapping.entities()[0]),
            InputReading::none(),
        );

        let taken = |key: &str| {
            let key = key.parse().unwrap();
            [RecordChoice::Newest, RecordChoice::Observed(0)].map(|choice| fragment.takes_objects(&key, choice))
        };
        assert_eq!(taken("temperature.measuredBy"), [false, true]);
        assert_eq!(taken("hasSite"), [true, false]);
        assert_eq!(taken("servedBy"), [true, false]);
        assert_eq!(taken("unknown"), [false, false]);
        assert_eq!(fragment.declaration_choices(0, 0).as_slice(), [KeptInstance::every(RecordChoice::Observed(0))]);
    }

    /// A sensor whose relationships are observed, each under the dataset its record names.
    const DATASET_RELATIONSHIPS: &str = r#"{
        version: "v5",
        entities: {
            sensor: {
                id: "urn:ngsi-ld:Sensor:{{ id }}",
                type: "Sensor",
                measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ d }}", datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ t }}" },
                servedBy: { type: "ListRelationship", objectList: ["urn:ngsi-ld:Line:{{ l }}"], datasetId: "urn:ngsi-ld:Dataset:{{ model }}", observedAt: "{{ t }}" },
                owner: { type: "Relationship", object: "urn:ngsi-ld:Owner:{{ o }}", datasetId: "urn:ngsi-ld:Dataset:fixed", observedAt: "{{ t }}" },
            },
        },
    }"#;

    #[test]
    fn the_entity_takes_the_objects_of_a_relationship_keyed_by_dataset_id_from_the_records_its_instances_were_kept_from() {
        let (mapping, _) = compile_v5(DATASET_RELATIONSHIPS, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        // The earlier record holds the `ecmwf` instance of both keyed relationships and the newest
        // one the `gfs` instance of the first; no record holds an instance of the second but the
        // earlier one, and the literal `datasetId` of the third keeps it ranked by its declaration.
        let observed = ObservedRecords::new(
            vec![KeptRecord::unbound(json!({"v": 0}).into())],
            Vec::new(),
            vec![
                InstanceChoice::new(DatasetKeyedIndex::new(0), dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Observed(0)),
                InstanceChoice::new(DatasetKeyedIndex::new(0), dataset("urn:ngsi-ld:Dataset:gfs"), RecordChoice::Newest),
                InstanceChoice::new(DatasetKeyedIndex::new(1), dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Observed(0)),
            ],
        );
        let fragment = AssembledFragment::new(
            json!({"v": 1}).into(),
            RecordBindings::none(),
            Some(Box::new(observed)),
            Arc::clone(&mapping.entities()[0]),
            InputReading::none(),
        );

        let taken = |key: &str| {
            let key = key.parse().unwrap();
            [RecordChoice::Newest, RecordChoice::Observed(0)].map(|choice| fragment.takes_objects(&key, choice))
        };
        assert_eq!(taken("measuredBy{urn:ngsi-ld:Dataset:ecmwf}"), [false, true]);
        assert_eq!(taken("measuredBy{urn:ngsi-ld:Dataset:gfs}"), [true, false]);
        assert_eq!(taken("servedBy{urn:ngsi-ld:Dataset:ecmwf}"), [false, true]);
        assert_eq!(taken("servedBy{@none}"), [false, false]);
        assert_eq!(taken("owner"), [true, false]);
        assert_eq!(
            fragment.declaration_choices(1, 0).as_slice(),
            [KeptInstance::keyed(dataset("urn:ngsi-ld:Dataset:ecmwf"), RecordChoice::Observed(0))]
        );
        assert_eq!(fragment.declaration_choices(2, 0).as_slice(), [KeptInstance::every(RecordChoice::Newest)]);
    }

    #[test]
    fn a_fragment_without_observed_records_takes_the_objects_of_a_relationship_keyed_by_dataset_id_from_its_own_record() {
        let (mapping, _) = compile_v5(DATASET_RELATIONSHIPS, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        let fragment = AssembledFragment::new(
            json!({"v": 1}).into(),
            RecordBindings::none(),
            None,
            Arc::clone(&mapping.entities()[0]),
            InputReading::none(),
        );

        let key = "measuredBy{urn:ngsi-ld:Dataset:gfs}".parse().unwrap();

        assert!(fragment.takes_objects(&key, RecordChoice::Newest));
        assert!(!fragment.takes_objects(&key, RecordChoice::Observed(0)));
    }

    #[test]
    fn from_single_carries_the_record_and_its_template() {
        let entity = Entity::new(urn(), json!({"v": 1}), None, None, IndexMap::default(), None);
        let assembled = AssembledEntity::from_single(entity, template());

        assert_eq!(assembled.id(), &urn());
        assert_eq!(assembled.fragments().len(), 1);
        assert_eq!(**assembled.fragments()[0].record(), json!({"v": 1}));
        assert_eq!(assembled.fragments()[0].reading(), &InputReading::none());
    }

    #[test]
    fn from_single_carries_the_entity_instance_relationships() {
        let mut instances = InstanceRelationships::default();
        instances.insert(
            NameBuf::new("observedBy").unwrap(),
            InstanceObjects::from([(InstanceIndex::from(0), vec![urn()])]),
        );
        let mut entity = Entity::new(urn(), json!({"v": 1}), None, None, IndexMap::default(), None);
        entity.set_instance_relationships(Some(instances.clone()));

        let assembled = AssembledEntity::from_single(entity, template());

        assert_eq!(assembled.relationships().instances().as_ref(), Some(&instances));
    }

    #[test]
    fn from_single_carries_the_entity_expiry() {
        let expires_at = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();
        let entity = Entity::new(urn(), json!({"v": 1}), None, Some(expires_at), IndexMap::default(), None);
        let assembled = AssembledEntity::from_single(entity, template());

        assert_eq!(assembled.expires_at(), &Some(expires_at));
    }

    #[test]
    fn into_parts_returns_every_field() {
        let entity = Entity::new(urn(), json!({"v": 1}), None, None, IndexMap::default(), None);
        let assembled = AssembledEntity::from_single(entity, template());

        let AssembledEntityParts {
            id,
            scope,
            expires_at,
            relationships,
            fragments,
        } = assembled.into_parts();
        assert_eq!(id, urn());
        assert_eq!(scope, None);
        assert_eq!(expires_at, None);
        assert!(relationships.top_level().is_empty());
        assert_eq!(relationships.nested(), &None);
        assert_eq!(relationships.instances(), &None);
        assert_eq!(fragments.len(), 1);
    }
}
