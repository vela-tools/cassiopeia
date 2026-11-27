use crate::{
    document::entity_label::EntityLabel,
    template::{
        binding_reads::{BindingReads, ItemMember, NamespaceReads},
        entity_ids::EntityIds,
        field_path::{IDS, ITEM},
        item_position::ItemPosition,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

/// What one record binds an entity's templates to read beside the record and the run variables,
/// kept with the record until the entity's attributes are resolved: the identifiers of the record's
/// entities and the item the entity is produced for, each only when a template resolved then reads
/// it, and the position of that item, which diagnostics name the entity's attributes by.
///
/// The namespaces are held as one object keyed by their names, `ids` and `item`, so two records of
/// one entity merge them by the rule their fields merge by, and a disagreement is named by the path
/// a template reads it through, such as `ids.owner` or `item.code`. Of `ids`, only the labels a
/// template reads are kept, and of an item that is an object, only the members a template reads, so
/// what nothing reads never disagrees and is not held for every entity an `each` produces.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordBindings {
    /// The namespaces bound, keyed by name; `null` when none is.
    namespaces: JsonValue,
    /// The position of the item among the items its `each` gave, for an entity produced for an
    /// item.
    item_position: Option<ItemPosition>,
}

impl RecordBindings {
    /// Nothing bound, for an entity whose templates read neither namespace and that no `each`
    /// produced.
    #[must_use]
    pub const fn none() -> RecordBindings {
        RecordBindings {
            namespaces: JsonValue::Null,
            item_position: None,
        }
    }

    /// What `reads` says the entity's templates read of `ids`, the identifiers of the record's
    /// entities, and of `item`, the item at `item` the entity is produced for, if any, which the
    /// bindings take.
    #[must_use]
    pub fn new(reads: &BindingReads, ids: &EntityIds, item: Option<(ItemPosition, JsonValue)>) -> RecordBindings {
        let mut namespaces = Map::new();
        if !reads.ids().is_empty()
            && let JsonValue::Object(produced) = ids.as_value()
        {
            let read = produced
                .iter()
                .filter(|(label, _)| EntityLabel::new(label.as_str()).is_ok_and(|label| reads.ids().reads(&label)))
                .map(|(label, identifiers)| (label.clone(), identifiers.clone()))
                .collect::<Map<String, JsonValue>>();
            namespaces.insert(IDS.to_owned(), JsonValue::Object(read));
        }
        let item_position = item.as_ref().map(|(position, _)| *position);
        if let Some(read) = item.and_then(|(_, value)| read_of_item(reads.item(), value)) {
            namespaces.insert(ITEM.to_owned(), read);
        }
        RecordBindings {
            namespaces: if namespaces.is_empty() {
                JsonValue::Null
            } else {
                JsonValue::Object(namespaces)
            },
            item_position,
        }
    }

    /// The namespaces bound, keyed by name, `null` when none is.
    #[must_use]
    pub const fn namespaces(&self) -> &JsonValue {
        &self.namespaces
    }

    /// The namespaces bound, for merging the bindings of another record of the entity into them.
    pub const fn namespaces_mut(&mut self) -> &mut JsonValue {
        &mut self.namespaces
    }

    /// The identifiers of the record's entities that a template reads, when one does.
    #[must_use]
    pub fn ids(&self) -> Option<&JsonValue> {
        self.namespaces.get(IDS)
    }

    /// The item the entity is produced for, when a template reads it.
    #[must_use]
    pub fn item(&self) -> Option<&JsonValue> {
        self.namespaces.get(ITEM)
    }

    /// The position of the item the entity is produced for, when an `each` produced it.
    #[must_use]
    pub const fn item_position(&self) -> Option<ItemPosition> {
        self.item_position
    }
}

/// What `reads` says the templates read of `item`: nothing when none reads it, the members they read
/// of an item that is an object, in the item's order, and the item whole otherwise, since a member
/// of a value that has none reads as the value does.
fn read_of_item(reads: &NamespaceReads<ItemMember>, item: JsonValue) -> Option<JsonValue> {
    match (reads, item) {
        (NamespaceReads::Members(members), _) if members.is_empty() => None,
        (NamespaceReads::Members(members), JsonValue::Object(fields)) => Some(JsonValue::Object(
            fields
                .into_iter()
                .filter(|(name, _)| members.iter().any(|member| member.as_str() == name))
                .collect(),
        )),
        (NamespaceReads::Members(_) | NamespaceReads::Whole, item) => Some(item),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        template::{
            binding_reads::BindingReads,
            entity_ids::EntityIds,
            item_position::ItemPosition,
            produced_identifiers::ProducedIdentifiers,
            record_bindings::RecordBindings,
        },
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn only_the_labels_and_the_item_a_template_reads_are_bound() {
        let (owner, station) = (EntityLabel::new("owner").unwrap(), EntityLabel::new("station").unwrap());
        let (owner_id, station_id): (NgsiLdUri, NgsiLdUri) = ("urn:ngsi-ld:O:1".parse().unwrap(), "urn:ngsi-ld:S:1".parse().unwrap());
        let ids = EntityIds::new([(&owner, ProducedIdentifiers::One(&owner_id)), (&station, ProducedIdentifiers::One(&station_id))]);
        let item = json!({"name": "Main", "code": "a", "address": "long text no template reads"});

        let bindings = RecordBindings::new(
            &BindingReads::of_source("{{ ids.owner }}{{ item.code }}-{{ item['name'] }}"),
            &ids,
            Some((ItemPosition::of_index(1), item)),
        );

        assert_eq!(
            bindings.namespaces(),
            &json!({"ids": {"owner": "urn:ngsi-ld:O:1"}, "item": {"name": "Main", "code": "a"}})
        );
        assert_eq!(bindings.ids(), Some(&json!({"owner": "urn:ngsi-ld:O:1"})));
        assert_eq!(bindings.item(), Some(&json!({"name": "Main", "code": "a"})));
        assert_eq!(bindings.item_position(), Some(ItemPosition::of_index(1)));
    }

    #[test]
    fn an_item_read_whole_or_one_that_is_no_object_is_bound_whole() {
        let item = json!({"name": "Main", "code": "a"});
        for source in ["{{ item }}", "{{ item.code }}-{{ item | length }}", "{{ item[key] }}"] {
            let bindings = RecordBindings::new(
                &BindingReads::of_source(source),
                &EntityIds::none(),
                Some((ItemPosition::of_index(0), item.clone())),
            );

            assert_eq!(bindings.item(), Some(&item), "{source}");
        }
        let token = RecordBindings::new(
            &BindingReads::of_source("{{ item.code }}"),
            &EntityIds::none(),
            Some((ItemPosition::of_index(0), json!("E95"))),
        );
        assert_eq!(token.item(), Some(&json!("E95")));
    }

    #[test]
    fn templates_reading_neither_namespace_bind_only_the_item_s_position() {
        let bindings = RecordBindings::new(&BindingReads::nothing(), &EntityIds::none(), Some((ItemPosition::of_index(0), json!("a"))));

        assert_eq!(bindings.namespaces(), &json!(null));
        assert_eq!((bindings.ids(), bindings.item()), (None, None));
        assert_eq!(bindings.item_position(), Some(ItemPosition::of_index(0)));
        assert_eq!(RecordBindings::new(&BindingReads::nothing(), &EntityIds::none(), None), RecordBindings::none());
    }

    #[test]
    fn bindings_survive_the_store_encoding() {
        let bindings = RecordBindings::new(
            &BindingReads::of_source("{{ item }}"),
            &EntityIds::none(),
            Some((ItemPosition::of_index(2), json!(["a", 1]))),
        );

        let encoded = serde_json::to_vec(&bindings).unwrap();

        assert_eq!(serde_json::from_slice::<RecordBindings>(&encoded).unwrap(), bindings);
    }
}
