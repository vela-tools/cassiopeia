use crate::{coverage::Coverage, expiry::Expiry, observed_attribute::ObservedAttribute, type_request::TypeRequest};
use cassiopeia_ngsi_v2::{
    attribute_name::AttributeName,
    entity::{
        attribute_member::attribute,
        builtin_attribute::BuiltinAttribute,
        entity_id::EntityId,
        entity_service_path::EntityServicePath,
        entity_type::EntityType,
    },
    selection::entity_type_name::EntityTypeNameError,
    served_member::{ID_MEMBER, TYPE_MEMBER, VALUE_MEMBER},
    types_listing::listed_type::ListedAttribute,
};
use indexmap::{IndexMap, IndexSet};
use serde_json::{Map, Value};

/// What was seen of one NGSI-v2 entity type: the type as served, each id with the service paths it
/// was seen in, the service paths seen, whether an entity had `dateExpires`, the attributes in the
/// order first seen, how many entities were folded, and what the broker's listing told of it.
///
/// It is filled by folding one entity at a time, each read as a record of it holds it, and keeps
/// only what the rules decide by. Nothing in it assumes a snapshot: the entities may as well be a
/// sample a broker served, to which the broker's listing of its entity types is then added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedType {
    /// The type, as served.
    entity_type: EntityType,
    /// Each id, with the service paths an entity of it was seen in, in the order first seen.
    ids: IndexMap<EntityId, IndexSet<EntityServicePath>>,
    /// The service paths an entity was seen in, in the order first seen.
    service_paths: IndexSet<EntityServicePath>,
    /// Whether an entity had the builtin `dateExpires` with a value.
    expiry: Expiry,
    /// The user's attributes, in the order first seen, then those the listing alone names, in its
    /// order.
    attributes: IndexMap<AttributeName, ObservedAttribute>,
    /// How many entities were folded, one id seen in two service paths counted twice.
    folded: u64,
    /// What the broker's listing told of the type, when it was added.
    listing: Option<Listing>,
}

/// What the broker's listing of its entity types told of one type, and whether a request could ask
/// for its sample.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listing {
    /// How many entities of the type the listing counts.
    count: u64,
    /// Whether a request can ask for the type alone.
    request: TypeRequest,
}

impl ObservedType {
    /// What was seen of `entity_type` before any of its entities.
    #[must_use]
    pub fn new(entity_type: EntityType) -> ObservedType {
        ObservedType {
            entity_type,
            ids: IndexMap::new(),
            service_paths: IndexSet::new(),
            expiry: Expiry::NotSeen,
            attributes: IndexMap::new(),
            folded: 0,
            listing: None,
        }
    }

    /// Adds the entity `id`, stored under `service_path` when the broker served one, served as
    /// `entity`.
    ///
    /// Each member is read as a record of the entity holds it: a builtin attribute is the entity's,
    /// as [`BuiltinAttribute::of_member`] tells it from a user's attribute of the same name, and a
    /// member that is no attribute is none of the mapping's business.
    pub(crate) fn fold(&mut self, id: EntityId, service_path: Option<EntityServicePath>, entity: Map<String, Value>) {
        self.folded += 1;
        let paths = self.ids.entry(id).or_default();
        if let Some(path) = service_path {
            if !self.service_paths.contains(&path) {
                // The set of the type's paths and the set of the id's paths each keep the path.
                self.service_paths.insert(path.clone());
            }
            paths.insert(path);
        }
        for (name, member) in entity {
            if name == ID_MEMBER || name == TYPE_MEMBER {
                continue;
            }
            let name = AttributeName::from(name);
            let Some(member) = attribute(member) else {
                continue;
            };
            match BuiltinAttribute::of_member(&name, &member) {
                Some(BuiltinAttribute::DateExpires) => {
                    if member.contains_key(VALUE_MEMBER) {
                        self.expiry = Expiry::Seen;
                    }
                }
                Some(BuiltinAttribute::DateCreated | BuiltinAttribute::DateModified | BuiltinAttribute::ServicePath) => {}
                None => self.attributes.entry(name).or_default().observe(member),
            }
        }
    }

    /// Adds what the broker's listing of its entity types tells of the type, once every entity of
    /// its sample was folded: the `count` of its entities, and the types of each of `attributes`;
    /// and `request`, whether a request could ask for the sample, as the caller that samples decided.
    ///
    /// An attribute an entity carried gains the types it was not yet seen with. One no entity carried
    /// is added after those, from its types alone, in the listing's order. The listing names the
    /// user's attributes only, a user's attribute named like a builtin among them, except that a
    /// broker older than Orion 3.11.0 also lists `dateExpires`, which it keeps as an attribute the
    /// user sets: that one is the entity's whatever the listing says, as it is in a sampled entity.
    pub(crate) fn add_listed(&mut self, count: u64, attributes: Vec<ListedAttribute>, request: TypeRequest) {
        self.listing = Some(Listing { count, request });
        for listed in attributes {
            let (name, types) = listed.into_parts();
            match self.attributes.get_mut(&name) {
                Some(observed) => observed.add_listed(types),
                None if name.as_str() == BuiltinAttribute::DateExpires.name() => {}
                None => {
                    self.attributes.insert(name, ObservedAttribute::listed(types));
                }
            }
        }
    }

    /// The type, as served.
    #[must_use]
    pub const fn entity_type(&self) -> &EntityType {
        &self.entity_type
    }

    /// Each id, with the service paths an entity of it was seen in, in the order first seen.
    #[must_use]
    pub const fn ids(&self) -> &IndexMap<EntityId, IndexSet<EntityServicePath>> {
        &self.ids
    }

    /// The service paths an entity was seen in, in the order first seen.
    #[must_use]
    pub const fn service_paths(&self) -> &IndexSet<EntityServicePath> {
        &self.service_paths
    }

    /// Whether an entity had the builtin `dateExpires` with a value.
    #[must_use]
    pub const fn expiry(&self) -> Expiry {
        self.expiry
    }

    /// The user's attributes, in the order first seen, then those the listing alone names, in its
    /// order.
    #[must_use]
    pub const fn attributes(&self) -> &IndexMap<AttributeName, ObservedAttribute> {
        &self.attributes
    }

    /// How many of the type's entities were folded, as far as the broker's listing tells.
    #[must_use]
    pub const fn coverage(&self) -> Coverage {
        match &self.listing {
            Some(_) if self.folded == 0 => Coverage::ListingAlone,
            Some(listing) if self.folded < listing.count => Coverage::Partial {
                sampled: self.folded,
                counted: listing.count,
            },
            None | Some(_) => Coverage::Whole,
        }
    }

    /// Why no request could ask for the type alone, when the caller that sampled the broker found
    /// none could.
    #[must_use]
    pub const fn unaskable(&self) -> Option<&EntityTypeNameError> {
        match &self.listing {
            Some(Listing {
                request: TypeRequest::Unaskable(reason),
                ..
            }) => Some(reason),
            Some(Listing {
                request: TypeRequest::Askable, ..
            })
            | None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{coverage::Coverage, expiry::Expiry, known_from::KnownFrom, observed_types::ObservedTypes, type_request::TypeRequest};
    use cassiopeia_ngsi_v2::{
        attribute_name::AttributeName,
        attribute_type::AttributeType,
        entity::entity_type::EntityType,
        selection::entity_type_name::EntityTypeNameError,
        types_listing::listed_type::ListedType,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// The type a broker lists as `json`.
    fn listed(json: &str) -> ListedType {
        serde_json::from_str(json).unwrap()
    }

    fn folded(entities: &[Value]) -> ObservedTypes {
        let mut observed = ObservedTypes::default();
        for entity in entities {
            let Value::Object(entity) = entity.clone() else {
                panic!("expected an object");
            };
            observed.fold(entity);
        }
        observed
    }

    #[test]
    fn builtins_are_the_entitys_and_attributes_are_kept_in_the_order_first_seen() {
        let observed = folded(&[
            json!({
                "id": "alert-7",
                "type": "Alert",
                "servicePath": {"type": "Text", "value": "/", "metadata": {}},
                "dateCreated": {"type": "DateTime", "value": "2026-12-02T09:00:00.000Z", "metadata": {}},
                "dateExpires": {"type": "DateTime", "value": "2026-12-03T09:00:00.000Z", "metadata": {}},
                "description": {"type": "Text", "value": "Road closed", "metadata": {}},
                "x": 5
            }),
            json!({"id": "alert-8", "type": "Alert", "severity": {"type": "Text", "value": "high"}, "description": {"type": "Text", "value": "Open"}}),
        ]);
        let alert = observed.get(&EntityType::from("Alert".to_owned())).unwrap();

        assert_eq!(
            alert.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(),
            ["description", "severity"]
        );
        assert_eq!(alert.expiry(), Expiry::Seen);
        assert_eq!(alert.service_paths().iter().map(ToString::to_string).collect::<Vec<_>>(), ["/"]);
        assert_eq!(alert.ids().len(), 2);
    }

    #[test]
    fn a_users_attribute_named_like_a_builtin_is_an_attribute() {
        let observed = folded(&[json!({
            "id": "a",
            "type": "T",
            "dateModified": {"type": "DateTime", "value": "2050-01-01T00:00:00.000Z", "metadata": {"dateCreated": {}, "dateModified": {}}}
        })]);

        let kind = observed.get(&EntityType::from("T".to_owned())).unwrap();
        assert_eq!(kind.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(), ["dateModified"]);
    }

    #[test]
    fn a_date_expires_without_a_value_gives_no_expiry() {
        let observed = folded(&[json!({"id": "a", "type": "T", "dateExpires": {"type": "DateTime", "value": null, "metadata": {}}})]);

        assert_eq!(observed.get(&EntityType::from("T".to_owned())).unwrap().expiry(), Expiry::NotSeen);
    }

    #[test]
    fn the_listing_adds_types_to_sampled_attributes_and_its_own_attributes_after_them() {
        let mut observed = folded(&[json!({"id": "d-17", "type": "Device", "name": {"type": "Text", "value": "a"}, "owner": {"type": "Text", "value": "b"}})]);

        observed.add_listed(listed(
            r#"{"type": "Device", "attrs": {"alpha": {"types": ["Number"]}, "name": {"types": ["Text"]}, "owner": {"types": ["Relationship", "Text"]}, "zeta": {"types": ["Text"]}}, "count": 1}"#,
        ), TypeRequest::Askable);

        let device = observed.get(&EntityType::from("Device".to_owned())).unwrap();
        assert_eq!(
            device
                .attributes()
                .iter()
                .map(|(name, attribute)| (name.as_str(), attribute.values().known_from()))
                .collect::<Vec<_>>(),
            [
                ("name", KnownFrom::Sample),
                ("owner", KnownFrom::Sample),
                ("alpha", KnownFrom::ListingAlone),
                ("zeta", KnownFrom::ListingAlone)
            ]
        );
        assert_eq!(
            device.attributes()[1].values().types().iter().map(AttributeType::as_str).collect::<Vec<_>>(),
            ["Text", "Relationship"]
        );
    }

    #[test]
    fn a_listed_date_expires_is_the_entitys() {
        let mut observed = folded(&[json!({"id": "a", "type": "Alert"})]);

        observed.add_listed(
            listed(r#"{"type": "Alert", "attrs": {"dateExpires": {"types": ["DateTime"]}, "dateModified": {"types": ["DateTime"]}}, "count": 1}"#),
            TypeRequest::Askable,
        );

        let alert = observed.get(&EntityType::from("Alert".to_owned())).unwrap();
        assert_eq!(alert.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(), ["dateModified"]);
        assert_eq!(alert.expiry(), Expiry::NotSeen);
    }

    #[test]
    fn the_coverage_compares_the_entities_folded_with_those_the_listing_counts() {
        let entities: Vec<Value> = ["/A", "/B"]
            .map(|path| json!({"id": "d-1", "type": "Device", "servicePath": {"type": "Text", "value": path, "metadata": {}}}))
            .into();
        let coverage = |count: Option<u64>| {
            let mut observed = folded(&entities);
            if let Some(count) = count {
                observed.add_listed(
                    listed(&format!(r#"{{"type": "Device", "attrs": {{}}, "count": {count}}}"#)),
                    TypeRequest::Askable,
                );
            }
            observed.get(&EntityType::from("Device".to_owned())).unwrap().coverage()
        };

        assert_eq!(coverage(None), Coverage::Whole);
        assert_eq!(coverage(Some(2)), Coverage::Whole);
        assert_eq!(coverage(Some(1)), Coverage::Whole);
        assert_eq!(coverage(Some(12)), Coverage::Partial { sampled: 2, counted: 12 });
    }

    #[test]
    fn a_type_the_listing_alone_names_is_known_from_it_alone() {
        let mut observed = ObservedTypes::default();

        let reason = EntityTypeNameError::Comma { name: "A,B".into() };
        observed.add_listed(
            listed(r#"{"type": "A,B", "attrs": {"n": {"types": ["Number"]}}, "count": 3}"#),
            TypeRequest::Unaskable(reason.clone()),
        );

        let kind = observed.get(&EntityType::from("A,B".to_owned())).unwrap();
        assert_eq!(kind.coverage(), Coverage::ListingAlone);
        assert_eq!(kind.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(), ["n"]);
        assert_eq!(kind.ids().len(), 0);
        assert_eq!(kind.unaskable(), Some(&reason));
    }

    #[test]
    fn one_id_keeps_every_path_it_was_seen_in() {
        let observed = folded(&[
            json!({"id": "d-1", "type": "Device", "servicePath": {"type": "Text", "value": "/A", "metadata": {}}}),
            json!({"id": "d-1", "type": "Device", "servicePath": {"type": "Text", "value": "/B", "metadata": {}}}),
        ]);
        let device = observed.get(&EntityType::from("Device".to_owned())).unwrap();

        assert_eq!(device.ids()[0].iter().map(ToString::to_string).collect::<Vec<_>>(), ["/A", "/B"]);
    }
}
