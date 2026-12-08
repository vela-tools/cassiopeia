use crate::{
    object_type_metadata::ObjectTypeMetadata,
    scaffold_note::{NotedMember, ScaffoldNote},
    type_naming::TypeNaming,
    value_facts::{ValueFact, ValueFacts},
};
use cassiopeia_ngsi_ld::entity::type_name::TypeName;
use cassiopeia_ngsi_v2::entity::entity_type::EntityType;

/// The start of the name a Smart Data Model gives a relationship by the type it points at, as
/// `refDevice` points at a `Device`.
const REFERENCE_PREFIX: &str = "ref";

/// How the type a relationship points at was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSource {
    /// From its `objectType` metadata, under which Lepus keeps a Relationship's target type.
    ObjectType,
    /// From its name, by the convention that a relationship to a `Device` is called `refDevice`.
    Name,
}

/// The NGSI-LD type a relationship points at, and how it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownTarget {
    /// The type the target's own mapping writes.
    pub name: TypeName,
    /// How it was found.
    pub source: TargetSource,
}

/// How a Relationship's `object` is written from its values (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectForm {
    /// Each single value by the template that tests it, an id of the known target type.
    Tested(KnownTarget),
    /// Each single value as it is: every value seen is an id in the namespace, and a later value
    /// outside it gives no object, under a warning.
    Whole,
    /// The value in list form, one object per item of an array and one for a single id: every id
    /// seen is in the namespace, some in arrays.
    List(Option<KnownTarget>),
}

/// Why a relationship is written as a Property holding the value as served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unwritable {
    /// Its values are arrays and ids outside the namespace, which no URI template writes, since
    /// one inserts one value.
    IdsOutsideNamespace,
    /// Its target type is unknown and a value is outside the namespace, or none was seen: a
    /// Relationship to an id built from a wrong type would be written without any warning.
    TargetUnknown,
}

/// The type a relationship points at, if one is known, and the note its `objectType` metadata
/// calls for where the relationship is written as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundTarget {
    /// The type.
    pub known: Option<KnownTarget>,
    /// The note on the metadata: it names another type than the name, differs between entities, or
    /// is no type name.
    pub metadata_note: Option<ScaffoldNote>,
}

/// The type the relationship `member` points at: the type its `objectType` metadata names when every
/// value of it names one type name, else the type its name names among the known types, else none.
/// A guess from the name is noted where the guess is used, and the note on the metadata where the
/// relationship is written as one: an attribute written as a Property keeps its metadata as a
/// sub-attribute.
#[must_use]
pub fn target(member: &NotedMember, object_type: &ObjectTypeMetadata, naming: &TypeNaming) -> FoundTarget {
    let by_name = member
        .served()
        .strip_prefix(REFERENCE_PREFIX)
        .and_then(|named| naming.get(&EntityType::from(named.to_owned())))
        // The target names the type apart from the naming of every known type.
        .map(|named| named.name.clone());
    // Each note owns the member and the types it names, as every note does: notes outlive the
    // observation they are made from.
    let (known, metadata_note) = match object_type {
        ObjectTypeMetadata::One(named) => (
            Some(KnownTarget {
                name: named.clone(),
                source: TargetSource::ObjectType,
            }),
            by_name.filter(|by_name| by_name != named).map(|by_name| ScaffoldNote::ObjectTypeAgainstName {
                member: member.clone(),
                object_type: named.clone(),
                by_name,
            }),
        ),
        ObjectTypeMetadata::Differs => (by_name.map(guessed), Some(ScaffoldNote::ObjectTypeDiffers { member: member.clone() })),
        ObjectTypeMetadata::Illegal(served) => (
            by_name.map(guessed),
            Some(ScaffoldNote::ObjectTypeIllegal {
                member: member.clone(),
                served: served.clone(),
            }),
        ),
        ObjectTypeMetadata::Absent => (by_name.map(guessed), None),
    };
    FoundTarget { known, metadata_note }
}

/// The target `name`, guessed from a relationship's name.
const fn guessed(name: TypeName) -> KnownTarget {
    KnownTarget {
        name,
        source: TargetSource::Name,
    }
}

/// How a relationship whose values gave `facts`, pointing at `target`, writes its `object`, or why
/// it cannot.
///
/// A single value with a known target is always written with the template that tests it, whatever
/// values were seen, as an id is: a value of the other kind read later would be wrapped a second
/// time into a valid URN, and nothing would report it. Without a known target the snapshot decides
/// only what cannot go wrong silently: a later value outside the namespace is no URI and is dropped
/// under a warning.
///
/// # Errors
/// Returns [`Unwritable::IdsOutsideNamespace`] when arrays and ids outside the namespace were seen,
/// and [`Unwritable::TargetUnknown`] when there is no target and a value outside the namespace, or
/// none, was seen.
pub fn object_form(facts: &ValueFacts, target: Option<KnownTarget>) -> Result<ObjectForm, Unwritable> {
    let arrays = facts.seen(ValueFact::NamespacedIds) || facts.seen(ValueFact::OtherIds);
    if arrays {
        return if facts.seen(ValueFact::OtherIds) || facts.seen(ValueFact::OtherId) {
            Err(Unwritable::IdsOutsideNamespace)
        } else {
            Ok(ObjectForm::List(target))
        };
    }
    match target {
        Some(target) => Ok(ObjectForm::Tested(target)),
        None if facts.seen(ValueFact::NamespacedId) && !facts.seen(ValueFact::OtherId) => Ok(ObjectForm::Whole),
        None => Err(Unwritable::TargetUnknown),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        identifier_shape::object,
        object_type_metadata::ObjectTypeMetadata,
        record_reference::{ReadMember, RecordReference},
        relationship_target::{FoundTarget, KnownTarget, ObjectForm, TargetSource, Unwritable, object_form, target},
        scaffold_note::NotedMember,
        test_cases::{
            bare_relationship,
            bracketed_relationships,
            list_relationship_with_a_known_target,
            namespaced_relationship_without_target,
            namespaced_relationships,
            object_type_against_the_name,
            object_type_in_every_entity,
            object_type_of_a_relationship_written_as_a_property,
            object_type_that_is_no_type_name,
            object_types_that_differ,
            object_types_that_differ_without_a_target,
            relationship_to_bare_ids,
            relationship_with_an_array,
            relationship_without_target,
            relationships_of_both_kinds,
        },
        type_naming::TypeNaming,
        value_facts::ValueFacts,
    };
    use cassiopeia_ngsi_ld::entity::type_name::TypeName;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_type::EntityType};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    fn facts(values: &[Value]) -> ValueFacts {
        let mut facts = ValueFacts::default();
        for value in values {
            facts.observe(value);
        }
        facts
    }

    fn device() -> KnownTarget {
        KnownTarget {
            name: TypeName::new("Device").unwrap(),
            source: TargetSource::Name,
        }
    }

    fn found(served: &str, object_type: &ObjectTypeMetadata) -> FoundTarget {
        let types = [EntityType::from("Device".to_owned())];
        let naming = TypeNaming::new(&types).unwrap();
        target(&NotedMember::Attribute(AttributeName::from(served.to_owned())), object_type, &naming)
    }

    #[test]
    fn a_known_target_tests_each_single_value() {
        for values in [
            vec![json!("d-17")],
            vec![json!("urn:ngsi-ld:Device:d-18")],
            vec![json!("d-17"), json!("urn:ngsi-ld:Device:d-18")],
            vec![],
        ] {
            assert_eq!(object_form(&facts(&values), Some(device())), Ok(ObjectForm::Tested(device())), "{values:?}");
        }
    }

    #[test]
    fn without_a_target_ids_in_the_namespace_are_read_whole_and_any_other_is_unwritable() {
        assert_eq!(object_form(&facts(&[json!("urn:ngsi-ld:Part:p-1")]), None), Ok(ObjectForm::Whole));
        assert_eq!(object_form(&facts(&[json!("s-1")]), None), Err(Unwritable::TargetUnknown));
        assert_eq!(object_form(&facts(&[]), None), Err(Unwritable::TargetUnknown));
    }

    #[test]
    fn arrays_of_ids_in_the_namespace_are_a_list_and_any_other_array_is_unwritable() {
        assert_eq!(
            object_form(&facts(&[json!("urn:ngsi-ld:Device:d-18"), json!(["urn:ngsi-ld:Device:d-19"])]), None),
            Ok(ObjectForm::List(None))
        );
        assert_eq!(
            object_form(&facts(&[json!(["d-17", "d-18"])]), Some(device())),
            Err(Unwritable::IdsOutsideNamespace)
        );
        assert_eq!(
            object_form(&facts(&[json!("d-17"), json!(["urn:ngsi-ld:Device:d-19"])]), None),
            Err(Unwritable::IdsOutsideNamespace)
        );
    }

    #[test]
    fn the_object_type_metadata_wins_over_the_name_with_a_note() {
        let found = found("refDevice", &ObjectTypeMetadata::One(TypeName::new("Sensor").unwrap()));

        assert_eq!(
            found.known.map(|target| (target.name.to_string(), target.source)),
            Some(("Sensor".to_owned(), TargetSource::ObjectType))
        );
        assert!(found.metadata_note.is_some());
    }

    #[test]
    fn metadata_that_differs_or_is_illegal_falls_back_to_the_name_with_a_note() {
        for object_type in [ObjectTypeMetadata::Differs, ObjectTypeMetadata::Illegal(json!("Room-1"))] {
            let found = found("refDevice", &object_type);

            assert_eq!(found.known, Some(device()), "{object_type:?}");
            assert!(found.metadata_note.is_some(), "{object_type:?}");
        }
    }

    #[test]
    fn a_name_that_names_no_known_type_gives_no_target() {
        for served in ["refStation", "hasDevice"] {
            assert_eq!(
                found(served, &ObjectTypeMetadata::Absent),
                FoundTarget {
                    known: None,
                    metadata_note: None
                },
                "{served}"
            );
        }
    }

    /// The declaration of a Relationship `name` to entities of `target`, by the template that tests
    /// each value.
    fn tested(name: &str, target: &str) -> Value {
        let value = RecordReference::attribute(&AttributeName::from(name.to_owned()))
            .unwrap()
            .expression(ReadMember::Value);
        json!({
            "type": "Relationship",
            "object": object(&value, &TypeName::new(target).unwrap()).as_str(),
            "objectType": target
        })
    }

    /// The note that `name` of `Device` was taken to point at `target` by its name.
    fn guessed(name: &str, target: &str) -> String {
        format!("`Device`: `{name}` is taken to point at `{target}`, by its name; check its object and objectType")
    }

    #[test]
    fn a_relationship_with_a_known_target_gets_the_template_that_tests_each_value() {
        for case in [bare_relationship(), namespaced_relationships(), relationships_of_both_kinds()] {
            let scaffolded = case.scaffolded();

            assert_eq!(scaffolded.member("refDevice"), Some(&tested("refDevice", "Device")));
            assert_eq!(scaffolded.notes(), [guessed("refDevice", "Device")]);
        }
    }

    #[test]
    fn a_relationship_to_single_ids_in_the_namespace_without_a_target_reads_them_whole() {
        let scaffolded = namespaced_relationship_without_target().scaffolded();

        assert_eq!(
            scaffolded.member("refPart"),
            Some(&json!({"type": "Relationship", "object": "{{ attributes.refPart.value }}"}))
        );
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn a_relationship_to_ids_in_the_namespace_with_an_array_is_written_in_list_form() {
        let scaffolded = relationship_with_an_array().scaffolded();

        assert_eq!(
            scaffolded.member("refSensor"),
            Some(&json!({"type": "Relationship", "object": ["{{ attributes.refSensor.value }}"]}))
        );
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn a_relationship_to_an_array_of_bare_ids_is_a_property() {
        let scaffolded = relationship_to_bare_ids().scaffolded();

        assert_eq!(scaffolded.member("refDevice"), Some(&json!({"value": "{{ attributes.refDevice.value }}"})));
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: `refDevice` holds arrays and ids outside the `urn:ngsi-ld:` namespace; it is written as a Property holding the value as served"]
        );
    }

    #[test]
    fn a_relationship_without_a_known_target_is_a_property() {
        let scaffolded = relationship_without_target().scaffolded();

        assert_eq!(scaffolded.member("refStation"), Some(&json!({"value": "{{ attributes.refStation.value }}"})));
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: the type `refStation` points at is unknown; it is written as a Property holding the value as served"]
        );
    }

    #[test]
    fn object_type_metadata_gives_the_target() {
        let scaffolded = object_type_in_every_entity().scaffolded();

        assert_eq!(scaffolded.member("hasSensor"), Some(&tested("hasSensor", "Device")));
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn object_type_metadata_wins_over_the_name() {
        let scaffolded = object_type_against_the_name().scaffolded();

        assert_eq!(scaffolded.member("refDevice"), Some(&tested("refDevice", "Sensor")));
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: the objectType metadata of `refDevice` names `Sensor` and its name `Device`; it points at `Sensor`"]
        );
    }

    #[test]
    fn object_type_metadata_that_differs_or_is_illegal_falls_back_to_the_name() {
        for (case, metadata_note) in [
            (
                object_types_that_differ(),
                "`Device`: the objectType metadata of `refDevice` differs between entities; it is not written",
            ),
            (
                object_type_that_is_no_type_name(),
                "`Device`: the objectType metadata `Room-1` of `refDevice` is no type name; it is not written",
            ),
        ] {
            let scaffolded = case.scaffolded();

            assert_eq!(scaffolded.member("refDevice"), Some(&tested("refDevice", "Device")));
            assert_eq!(scaffolded.notes(), [metadata_note.to_owned(), guessed("refDevice", "Device")]);
        }
    }

    #[test]
    fn a_name_read_through_brackets_is_one_optional_expression_in_every_uri_position() {
        let scaffolded = bracketed_relationships().scaffolded();

        assert_eq!(
            scaffolded.member("ns:hasPart"),
            Some(&json!({"type": "Relationship", "object": ["{{ attributes?['ns:hasPart']?.value or none }}"]}))
        );
        assert_eq!(
            scaffolded.member("ns:madeBy"),
            Some(&json!({"type": "Relationship", "object": "{{ attributes?['ns:madeBy']?.value or none }}"}))
        );
        let has_device = RecordReference::attribute(&AttributeName::from("has-device".to_owned()))
            .unwrap()
            .expression(ReadMember::Value);
        assert_eq!(
            scaffolded.member("has_device"),
            Some(&json!({
                "type": "Relationship",
                "object": object(&has_device, &TypeName::new("Device").unwrap()).as_str(),
                "objectType": "Device"
            }))
        );
        assert_eq!(
            scaffolded.member("has_parts"),
            Some(&json!({"type": "ListRelationship", "objectList": "{{ attributes?['has-parts']?.value or none }}"}))
        );
        assert_eq!(
            scaffolded.member("ns:category"),
            Some(&json!({"type": "VocabProperty", "vocab": "{{ attributes?['ns:category']?.value or none }}"}))
        );
        assert_eq!(
            scaffolded.notes(),
            [
                "`Device`: `has-device` is no NGSI-LD name; it is written as `has_device`",
                "`Device`: `has-parts` is no NGSI-LD name; it is written as `has_parts`"
            ]
        );
    }

    #[test]
    fn a_relationship_in_list_form_with_a_known_target_names_it() {
        let scaffolded = list_relationship_with_a_known_target().scaffolded();

        assert_eq!(
            scaffolded.member("refDevice"),
            Some(&json!({"type": "Relationship", "object": ["{{ attributes.refDevice.value }}"], "objectType": "Device"}))
        );
        assert_eq!(scaffolded.notes(), [guessed("refDevice", "Device")]);
    }

    #[test]
    fn the_object_type_of_a_relationship_written_as_a_property_is_a_sub_attribute() {
        let scaffolded = object_type_of_a_relationship_written_as_a_property().scaffolded();

        for name in ["refDevice", "refStation"] {
            assert_eq!(
                scaffolded.member(name),
                Some(&json!({
                    "value": format!("{{{{ attributes.{name}.value }}}}"),
                    "objectType_": {"value": format!("{{{{ attributes.{name}.metadata.objectType.value }}}}")}
                })),
                "{name}"
            );
        }
        let reserved = |name: &str| {
            format!(
                "`Device`: the metadata `objectType` of `{name}` is written as `objectType_`: the mapping reader reads it inside a declaration as a member or a directive"
            )
        };
        assert_eq!(
            scaffolded.notes(),
            [
                "`Device`: `refDevice` holds arrays and ids outside the `urn:ngsi-ld:` namespace; it is written as a Property holding the value as served"
                    .to_owned(),
                reserved("refDevice"),
                "`Device`: the type `refStation` points at is unknown; it is written as a Property holding the value as served".to_owned(),
                reserved("refStation"),
            ]
        );
    }

    #[test]
    fn object_type_metadata_that_differs_is_noted_on_a_relationship_without_a_target() {
        let scaffolded = object_types_that_differ_without_a_target().scaffolded();

        assert_eq!(
            scaffolded.member("refPart"),
            Some(&json!({"type": "Relationship", "object": "{{ attributes.refPart.value }}"}))
        );
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: the objectType metadata of `refPart` differs between entities; it is not written"]
        );
    }
}
