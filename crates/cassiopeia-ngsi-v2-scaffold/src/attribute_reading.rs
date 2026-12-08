use crate::{
    attribute_kind::TypeRow,
    coverage::Coverage,
    known_from::KnownFrom,
    object_type_metadata::ObjectTypeMetadata,
    observed_values::ObservedValues,
    percent_decoding::PercentDecoding,
    relationship_target::{FoundTarget, ObjectForm, TargetSource, Unwritable, object_form, target},
    scaffold_note::{NotedMember, ScaffoldNote},
    type_naming::TypeNaming,
    value_facts::ValueFact,
};
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use cassiopeia_ngsi_v2::{attribute_type::AttributeType, entity::entity_type::EntityType};

/// How a Property reads its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyReading {
    /// The value whole, as served, so it keeps the JSON type served, through `percent_decode` where
    /// the decoding asks it of a value that was text.
    AsServed(PercentDecoding),
    /// The value as a time, written in UTC, with `valueType: "DateTime"` (ETSI GS CIM 009 v1.9.1
    /// clauses 4.5.2.2 and 4.6.3).
    DateTime,
}

/// What one attribute, or one metadata, is written as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// A Property (clause 4.5.2.2).
    Property(PropertyReading),
    /// A `GeoProperty` whose value is the record's `geometry` (clause 4.7.1).
    GeoProperty,
    /// A `LanguageProperty` whose `languageMap` reads the value whole (clause 4.5.18).
    LanguageProperty,
    /// A `VocabProperty` whose `vocab` reads the value whole (clause 4.5.20).
    VocabProperty,
    /// A `ListProperty` whose `valueList` reads the value whole (clause 4.5.21).
    ListProperty,
    /// A `ListRelationship` whose `objectList` reads the value whole (clause 4.5.22).
    ListRelationship,
    /// A `JsonProperty` whose `json` reads the value whole (clause 4.5.24).
    JsonProperty,
    /// A Relationship whose `object` is written as the form says (clause 4.5.3.2).
    Relationship(ObjectForm),
    /// No declaration.
    LeftOut,
}

impl Decision {
    /// The NGSI-LD attribute type the declaration is of, or `None` for no declaration.
    #[must_use]
    pub const fn kind(&self) -> Option<NgsiLdAttributeKind> {
        match self {
            Decision::Property(_) => Some(NgsiLdAttributeKind::Property),
            Decision::GeoProperty => Some(NgsiLdAttributeKind::GeoProperty),
            Decision::LanguageProperty => Some(NgsiLdAttributeKind::LanguageProperty),
            Decision::VocabProperty => Some(NgsiLdAttributeKind::VocabProperty),
            Decision::ListProperty => Some(NgsiLdAttributeKind::ListProperty),
            Decision::ListRelationship => Some(NgsiLdAttributeKind::ListRelationship),
            Decision::JsonProperty => Some(NgsiLdAttributeKind::JsonProperty),
            Decision::Relationship(_) => Some(NgsiLdAttributeKind::Relationship),
            Decision::LeftOut => None,
        }
    }
}

/// Where what is decided is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingLevel {
    /// An attribute of the entity.
    Attribute,
    /// A metadata, written as a sub-attribute: the record offers `geometry` for attributes only.
    Metadata,
}

/// What the rules are given besides the attribute itself: the type its entities are of, the names
/// of every known type, the decoding asked for, and how many of the type's entities were seen.
#[derive(Debug, Clone, Copy)]
pub struct RuleContext<'r> {
    /// The entity type, as served.
    pub entity_type: &'r EntityType,
    /// The NGSI-LD names of every known type, which a relationship may point at.
    pub naming: &'r TypeNaming,
    /// Whether text values are percent-decoded.
    pub decoding: PercentDecoding,
    /// How many of the type's entities were folded, as far as the broker's listing tells.
    pub coverage: Coverage,
}

/// What `member`, served with the types and values of `values` and, for an attribute, the
/// `objectType` metadata `object_type`, is written as at `level`, every note on the way added to
/// `notes`.
///
/// The NGSI-v2 type decides by the table of attribute kinds; types of several rows give a Property.
/// A Property a value of which holds a key a broker would expand is a `JsonProperty`, or left out
/// when such a value is an array that also holds an item that is no object.
///
/// An attribute the broker's listing alone names is decided by its types, as any other is, except a
/// Relationship: none of its values was seen to write an object from, so it is a Property holding
/// the value as served. A note says what is unknown of it, unless no entity of the type was seen at
/// all, which the type's own note says once for every attribute.
pub fn decide(
    context: RuleContext<'_>,
    member: &NotedMember,
    values: &ObservedValues,
    object_type: &ObjectTypeMetadata,
    level: ReadingLevel,
    notes: &mut Vec<ScaffoldNote>,
) -> Decision {
    let as_served = Decision::Property(PropertyReading::AsServed(PercentDecoding::AsServed));
    // Each note owns what it names, the member, its types or its target, as every note does: notes
    // outlive the observation they are made from.
    let note_on = |note: fn(NotedMember) -> ScaffoldNote| note(member.clone());
    let row = TypeRow::of_all(values.types());
    let decision = match row {
        None => {
            notes.push(ScaffoldNote::SeveralKinds {
                member: member.clone(),
                types: values.types().iter().cloned().collect(),
            });
            Decision::Property(PropertyReading::AsServed(decoding(context, values)))
        }
        Some(TypeRow::Relationship) if values.known_from() == KnownFrom::ListingAlone => as_served,
        Some(TypeRow::Relationship) => {
            let FoundTarget { known, metadata_note } = target(member, object_type, context.naming);
            match object_form(values.facts(), known) {
                Ok(form) => {
                    notes.extend(metadata_note);
                    if let ObjectForm::Tested(target) | ObjectForm::List(Some(target)) = &form
                        && target.source == TargetSource::Name
                    {
                        notes.push(ScaffoldNote::TargetGuessed {
                            member: member.clone(),
                            target: target.name.clone(),
                        });
                    }
                    Decision::Relationship(form)
                }
                Err(Unwritable::IdsOutsideNamespace) => {
                    notes.push(note_on(|member| ScaffoldNote::IdsOutsideNamespace { member }));
                    as_served
                }
                Err(Unwritable::TargetUnknown) => {
                    notes.push(note_on(|member| ScaffoldNote::TargetUnknown { member }));
                    as_served
                }
            }
        }
        Some(TypeRow::Location) => match level {
            ReadingLevel::Attribute => Decision::GeoProperty,
            ReadingLevel::Metadata => {
                notes.extend(first_type(values).map(|served| ScaffoldNote::LocationMetadata {
                    member: member.clone(),
                    served,
                }));
                as_served
            }
        },
        Some(TypeRow::OtherGeometry) => {
            notes.extend(first_type(values).map(|served| ScaffoldNote::GeometryAsServed {
                member: member.clone(),
                served,
            }));
            as_served
        }
        Some(TypeRow::DateOrTime) => {
            notes.extend(first_type(values).map(|served| ScaffoldNote::DateOrTimeAsServed {
                member: member.clone(),
                served,
            }));
            as_served
        }
        Some(TypeRow::DateTime) => Decision::Property(PropertyReading::DateTime),
        Some(TypeRow::LanguageProperty) => Decision::LanguageProperty,
        Some(TypeRow::VocabProperty) => Decision::VocabProperty,
        Some(TypeRow::ListProperty) => Decision::ListProperty,
        Some(TypeRow::ListRelationship) => Decision::ListRelationship,
        Some(TypeRow::JsonProperty) => Decision::JsonProperty,
        Some(TypeRow::Plain) => Decision::Property(PropertyReading::AsServed(decoding(context, values))),
    };
    notes.extend(listing_note(context, member, values, row));
    match decision {
        Decision::Property(_) if values.facts().seen(ValueFact::ExpandedKey) => {
            if values.facts().seen(ValueFact::ExpandedKeyAmidNonObjects) {
                notes.push(note_on(|member| ScaffoldNote::LeftOut { member }));
                Decision::LeftOut
            } else {
                notes.push(note_on(|member| ScaffoldNote::JsonProperty { member }));
                Decision::JsonProperty
            }
        }
        decided @ (Decision::Property(_)
        | Decision::GeoProperty
        | Decision::LanguageProperty
        | Decision::VocabProperty
        | Decision::ListProperty
        | Decision::ListRelationship
        | Decision::JsonProperty
        | Decision::Relationship(_)
        | Decision::LeftOut) => decided,
    }
}

/// The note on `member`, served with `values` of the types of `row`, when the broker's listing alone
/// names it and an entity of its type was seen: its metadata and its values are unknown, and a
/// Relationship is a Property. Where no entity of the type was seen, the type's own note says so
/// once for every attribute.
fn listing_note(context: RuleContext<'_>, member: &NotedMember, values: &ObservedValues, row: Option<TypeRow>) -> Option<ScaffoldNote> {
    // The note owns the member it names, as every note does: notes outlive the observation.
    let member = || member.clone();
    match (values.known_from(), context.coverage) {
        (KnownFrom::Sample, Coverage::Whole | Coverage::Partial { .. } | Coverage::ListingAlone) | (KnownFrom::ListingAlone, Coverage::ListingAlone) => None,
        (KnownFrom::ListingAlone, Coverage::Whole | Coverage::Partial { .. }) => Some(match row {
            Some(TypeRow::Relationship) => ScaffoldNote::ListedRelationship { member: member() },
            Some(
                TypeRow::Location
                | TypeRow::OtherGeometry
                | TypeRow::DateTime
                | TypeRow::DateOrTime
                | TypeRow::LanguageProperty
                | TypeRow::VocabProperty
                | TypeRow::ListProperty
                | TypeRow::ListRelationship
                | TypeRow::JsonProperty
                | TypeRow::Plain,
            )
            | None => ScaffoldNote::ListedOnly { member: member() },
        }),
    }
}

/// Whether a value read as served is decoded: where the decoding asks it and every value was text.
pub(crate) fn decoding(context: RuleContext<'_>, values: &ObservedValues) -> PercentDecoding {
    match context.decoding {
        PercentDecoding::Decoded if values.facts().all_text() => PercentDecoding::Decoded,
        PercentDecoding::Decoded | PercentDecoding::AsServed => PercentDecoding::AsServed,
    }
}

/// The first type `values` were served with, which every other one shares its row with: one there
/// always is where a row other than any other type's is found.
fn first_type(values: &ObservedValues) -> Option<AttributeType> {
    // The note names the type apart from what was observed.
    values.types().first().cloned()
}

#[cfg(test)]
mod tests {
    use crate::{
        listed_cases::{attributes_in_the_sample_order_then_the_listing_order, kinds_widened_by_the_listing, unsampled_attribute, unsampled_relationship},
        test_cases::{decoded_bracket_names, decoded_device, mixed_array, mixed_json_values, text_type_key, values_a_broker_would_expand},
    };
    use pretty_assertions::assert_eq;
    use serde_json::json;

    /// The note on the attribute `name` the listing alone names, as printed.
    fn listed_only(name: &str) -> String {
        format!("`Device`: `{name}` is named by the listing of the types alone, so its metadata and the shape of its values are unknown")
    }

    #[test]
    fn unsampled_attributes_are_written_from_the_listing() {
        let scaffolded = unsampled_attribute().scaffolded();

        assert_eq!(scaffolded.attributes(), ["name", "humidity"]);
        assert_eq!(scaffolded.member("humidity"), Some(&json!({"value": "{{ attributes.humidity.value }}"})));
        assert_eq!(scaffolded.notes(), [listed_only("humidity")]);
    }

    #[test]
    fn an_unsampled_relationship_is_a_property_though_its_target_is_known() {
        let scaffolded = unsampled_relationship().scaffolded();

        assert_eq!(scaffolded.member("refGateway"), Some(&json!({"value": "{{ attributes.refGateway.value }}"})));
        assert_eq!(
            scaffolded.notes(),
            [
                "`Device`: `refGateway` is named by the listing of the types alone, as a Relationship: none of its values was seen, so it is written as a Property holding the value as served, and its metadata is unknown"
            ]
        );
    }

    #[test]
    fn the_types_the_listing_finds_widen_those_sampled() {
        let scaffolded = kinds_widened_by_the_listing().scaffolded();

        assert_eq!(scaffolded.member("owner"), Some(&json!({"value": "{{ attributes.owner.value }}"})));
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: `owner` is served as `Text` and `Relationship`, types of several kinds; it is written as a Property"]
        );
    }

    #[test]
    fn sampled_attributes_keep_their_order_and_listed_ones_follow_in_the_listing_s() {
        let scaffolded = attributes_in_the_sample_order_then_the_listing_order().scaffolded();

        assert_eq!(scaffolded.attributes(), ["name", "batteryLevel", "alpha", "humidity"]);
        assert_eq!(scaffolded.notes(), [listed_only("alpha"), listed_only("humidity")]);
    }

    #[test]
    fn a_value_a_broker_could_not_expand_is_a_json_property() {
        let scaffolded = values_a_broker_would_expand().scaffolded();

        for name in ["config", "extra", "parts"] {
            assert_eq!(
                scaffolded.member(name),
                Some(&json!({"type": "JsonProperty", "json": format!("{{{{ attributes.{name}.value }}}}")})),
                "{name}"
            );
        }
        assert_eq!(
            scaffolded.notes(),
            ["config", "extra", "parts"]
                .map(|name| format!("`Device`: a value of `{name}` holds a key a broker would expand; it is written as a JsonProperty"))
        );
    }

    #[test]
    fn a_mixed_array_a_broker_could_not_expand_is_left_out() {
        let scaffolded = mixed_array().scaffolded();

        assert_eq!(scaffolded.attributes(), Vec::<&str>::new());
        assert_eq!(
            scaffolded.notes(),
            ["`Device`: a value of `mixed` is an array holding a key a broker would expand and an item that is no object; it is left out"]
        );
    }

    #[test]
    fn values_beside_one_a_broker_could_not_expand_leave_it_a_json_property() {
        let scaffolded = mixed_json_values().scaffolded();

        for name in ["config", "parts"] {
            assert_eq!(
                scaffolded.member(name),
                Some(&json!({"type": "JsonProperty", "json": format!("{{{{ attributes.{name}.value }}}}")})),
                "{name}"
            );
        }
        assert_eq!(
            scaffolded.notes(),
            ["config", "parts"].map(|name| format!("`Device`: a value of `{name}` holds a key a broker would expand; it is written as a JsonProperty"))
        );
    }

    #[test]
    fn a_decoded_name_read_through_brackets_is_guarded_by_its_value() {
        let scaffolded = decoded_bracket_names().scaffolded();

        assert_eq!(
            scaffolded.member("display_name"),
            Some(&json!({
                "value": "{% if attributes['display-name'].value %}{{ attributes['display-name'].value | percent_decode }}{% endif %}"
            }))
        );
        assert_eq!(
            scaffolded.member("t_max"),
            Some(&json!({
                "value": "{% if attributes['t-max'] %}{{ attributes['t-max'].value }}{% endif %}",
                "unitCode": "{% if attributes['t-max'].metadata.unitCode.value %}{{ attributes['t-max'].metadata.unitCode.value | percent_decode }}{% endif %}"
            }))
        );
    }

    #[test]
    fn a_text_type_key_stays_a_property() {
        let scaffolded = text_type_key().scaffolded();

        assert_eq!(scaffolded.member("address"), Some(&json!({"value": "{{ attributes.address.value }}"})));
        assert_eq!(scaffolded.notes(), Vec::<String>::new());
    }

    #[test]
    fn text_values_are_decoded_on_request() {
        let scaffolded = decoded_device().scaffolded();

        assert_eq!(
            scaffolded.member("name"),
            Some(&json!({"value": "{{ attributes.name.value | percent_decode }}"}))
        );
        assert_eq!(
            scaffolded.member("batteryLevel"),
            Some(&json!({"value": "{{ attributes.batteryLevel.value }}"}))
        );
        assert_eq!(
            scaffolded.member("n"),
            Some(&json!({
                "value": "{{ attributes.n.value }}",
                "unitCode": "{{ attributes.n.metadata.unitCode.value | percent_decode }}",
                "source": {"value": "{{ attributes.n.metadata.source.value | percent_decode }}"}
            }))
        );
    }
}
