use crate::{
    attribute::{
        conversion::{attribute_conversion::ConversionOutput, source_parts::SourceParts, value_conversion::ValueConversion},
        declaration_output::DeclarationOutput,
        declared_value::DeclaredValue,
        localized_text::LocalizedEntry,
        resolution_context::ResolutionContext,
        resolution_error::{ResolutionError, Result},
        structured_value::{StructureRule, built_array, built_object},
        timestamp_filing::TimestampFiling,
        vocab_resolution::read_vocab,
    },
    value_loss::ValueLoss,
};
use cassiopeia_geometry::refusal::GeometryRefusal;
use cassiopeia_ir::{attribute_content::AttributeContent, sited_ref::SitedRef};
use cassiopeia_mapping::{
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        language_map_reading::LanguageMapReading,
        language_property_declaration::LanguageMapDeclaration,
        member_declaration::MemberDeclaration,
        structured_value::StructuredValue,
        template_form::Compiled,
        value_declaration::ValueDeclaration,
    },
    reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
    template::CompiledTemplate,
};
use cassiopeia_ngsi_ld::{
    entity::{
        attribute::{language_key::LanguageKey, language_property::LanguageMap, localized_text::LocalizedText, vocab_term::VocabTerm},
        name::NameBuf,
    },
    value::{json_payload::JsonObject, omitted_nulls::OmittedNulls, time_reading::TimeReading, types::Value},
};
use cassiopeia_unreadable_timestamps::timestamp_loss::TimestampLoss;
use indexmap::IndexMap;
use serde_json::Value as JsonValue;
use smallvec::smallvec;
use std::result;
use vec1::Vec1;

/// What one declaration's value read from the record, before it converts.
pub(crate) struct ReadValue {
    /// The source values collected for it.
    parts: SourceParts,
    /// The nulls the reading filters of its templates already left out of the parts.
    omitted: OmittedNulls,
}

/// What reading one declared value gave: source values still to convert, a `languageMap` its
/// entries built, or the values a `vocab` declared one by one gave.
pub(crate) enum ReadDeclared {
    /// Source values to convert through `conversion`.
    Parts(ReadValue, ValueConversion),
    /// The `languageMap` the entries built, or `None` when none gave text.
    Language(Option<LanguageMap>),
    /// The `vocab` values, or `None` when none was given or one was unusable.
    Vocab(Option<Vec1<VocabTerm>>),
}

/// Reads the value `declared` states for the declaration `name` from the record, without converting
/// it, so the caller can resolve the declaration's metadata between the two, as every declaration
/// does.
///
/// # Errors
/// Returns [`ResolutionError::Template`] when a template fails to render, and
/// [`ResolutionError::RecursionLimitExceeded`] when members nest past the guard depth.
pub(crate) fn read_declared(ctx: &ResolutionContext, name: &NameBuf, declared: DeclaredValue<'_>) -> Result<ReadDeclared> {
    match declared {
        DeclaredValue::Read { value, conversion } => Ok(ReadDeclared::Parts(read_value(ctx, name, value, StructureRule::of(conversion))?, conversion)),
        DeclaredValue::LanguageMap(entries, reading) => Ok(ReadDeclared::Language(read_language_map(ctx, name, entries, reading)?)),
        DeclaredValue::Vocab { terms, reading } => Ok(ReadDeclared::Vocab(read_vocab(ctx, name, terms, reading)?)),
    }
}

/// Converts what [`read_declared`] read for the declaration `name` into what it produces where it
/// sits, binding a refusal to the sink that gathers it.
pub(crate) fn convert_declared<O: DeclarationOutput>(ctx: &ResolutionContext, name: &NameBuf, read: ReadDeclared) -> Option<O> {
    match read {
        ReadDeclared::Parts(read, conversion) => convert(ctx, name, conversion, read, TimestampFiling::Value).map(O::single),
        ReadDeclared::Language(map) => map.map(|map| O::single(AttributeContent::Language(map).into())),
        ReadDeclared::Vocab(terms) => terms.map(|terms| O::single(AttributeContent::Vocab(terms).into())),
    }
}

/// Reads the source values one value declaration is built from.
///
/// A template that is the lone reference `{{ context }}` binds the whole record, which holds only
/// what the source gave, never the run variables it is read with; otherwise each template is
/// evaluated against the record and its run variables. A list-form source that reads the record but
/// finds none of what it reads yields no values (see [`TemplateResolver::resolve_parts`]), so its
/// literal parts are not written alone, as a single template's would not be. A literal is taken as
/// written. Members assemble one object (see [`assemble`]). Each null a reading filter of a template
/// leaves out is counted.
///
/// # Errors
/// Returns [`ResolutionError::Template`] when a template fails to render, and
/// [`ResolutionError::RecursionLimitExceeded`] when members nest past the guard depth.
///
/// [`TemplateResolver::resolve_parts`]: cassiopeia_mapping::template::resolver::TemplateResolver::resolve_parts
pub(crate) fn read_value(ctx: &ResolutionContext, name: &NameBuf, value: &ValueDeclaration<Compiled>, rule: StructureRule) -> Result<ReadValue> {
    let mut omitted = OmittedNulls::default();
    let parts = match value {
        // The value owns the record it binds whole, which every other declaration still reads.
        ValueDeclaration::Structured(StructuredValue::Template(CompiledTemplate::Simple { reference, .. })) if reference.is_whole_record() => {
            smallvec![ctx.input.record().clone()]
        }
        ValueDeclaration::Structured(StructuredValue::Template(template)) => smallvec![ctx.resolver.resolve(template, ctx.input, &mut omitted)?],
        // The value owns the literal, which every record of the mapping reads.
        ValueDeclaration::Structured(StructuredValue::Literal(literal)) => smallvec![literal.clone()],
        // The resolved values move into the parts on the heap buffer they were gathered in.
        ValueDeclaration::Parts(templates) => ctx
            .resolver
            .resolve_parts(templates, ctx.input, &mut omitted)?
            .map_or_else(SourceParts::new, SourceParts::from_vec),
        ValueDeclaration::Structured(StructuredValue::Object(members)) => {
            built_object(ctx, members, &mut omitted, rule)?.map_or_else(SourceParts::new, |built| smallvec![built])
        }
        ValueDeclaration::Structured(StructuredValue::Array(items)) => {
            built_array(ctx, items, &mut omitted, rule)?.map_or_else(SourceParts::new, |built| smallvec![built])
        }
        ValueDeclaration::Members(members) => assemble(ctx, name, members)?.map_or_else(SourceParts::new, |object| smallvec![JsonValue::Object(object)]),
    };
    Ok(ReadValue { parts, omitted })
}

/// Assembles the object a declaration's members spell, member by member, as raw JSON, or `None`
/// when no member contributed anything.
///
/// A member is read but not admitted by its own type: the assembled object is admitted once, by the
/// type of the declaration holding it, so a null a member keeps survives under a `JsonProperty` and
/// is left out, and counted under that declaration, under a `Property`.
fn assemble(ctx: &ResolutionContext, name: &NameBuf, members: &IndexMap<NameBuf, MemberDeclaration<Compiled>>) -> Result<Option<JsonObject>> {
    let owner = DeclarationTrail::below(name, Nesting::Member, ctx.owners);
    let beneath = ctx.beneath(&owner);
    let mut object = JsonObject::new();
    for (key, member) in members {
        let member_ctx = beneath.child(beneath.input.record());
        if member_ctx.recursion_limit_exceeded() {
            return Err(ResolutionError::RecursionLimitExceeded { depth: member_ctx.depth });
        }
        let read = read_declared(&member_ctx, key, DeclaredValue::of_member(member))?;
        if let Some(member) = convert_declared::<JsonValue>(&member_ctx, key, read) {
            object.insert(String::from(key.as_str()), member);
        }
    }

    Ok(if object.is_empty() { None } else { Some(object) })
}

/// Builds a `languageMap` from its entries, each read and converted as the localized text it holds.
///
/// A `languageMap` is keyed by language, not attribute name (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.18), so every entry is read against the same record. Under the localized reading an entry is
/// a string or an array of strings (Table 5.2.32-1), and one of another shape is left out and
/// recorded. Under the mapping format v4 reading an entry is one string, and a value that is not text
/// reads as its compact JSON text. An entry that resolved to nothing, or to empty text, has no text
/// to localize and is left out; when none is left, the map is `None`.
fn read_language_map(
    ctx: &ResolutionContext,
    name: &NameBuf,
    entries: &LanguageMapDeclaration<Compiled>,
    reading: LanguageMapReading,
) -> Result<Option<LanguageMap>> {
    let mut language_map = LanguageMap::default();
    for (language, entry) in entries {
        let read = read_value(ctx, name, entry, StructureRule::Text)?;
        let text = match reading {
            LanguageMapReading::Localized => localized(ctx, name, language, read),
            LanguageMapReading::V4 => match convert(ctx, name, ValueConversion::LanguageText, read, TimestampFiling::Value) {
                Some(AttributeContent::Value(Value::String(text))) if !text.is_empty() => Some(LocalizedText::from(String::from(text))),
                Some(_) | None => None,
            },
        };
        if let Some(text) = text {
            // The map owns its keys, which are only borrowed from the mapping's declaration.
            language_map.insert(language.clone(), text);
        }
    }

    Ok(if language_map.is_empty() { None } else { Some(language_map) })
}

/// The localized text the entry for `language` holds, or `None` when it holds none, recording a
/// value of another shape as the loss of that entry of the declaration `name`.
fn localized(ctx: &ResolutionContext, name: &NameBuf, language: &LanguageKey, read: ReadValue) -> Option<LocalizedText> {
    let value = read.parts.into_iter().next()?;
    match LocalizedEntry::of(&value) {
        LocalizedEntry::Text(text) => Some(text),
        LocalizedEntry::Absent => None,
        LocalizedEntry::Misshapen => {
            ctx.dropped.unusable_values.record(
                ctx.path_of(name),
                // The loss outlives the declaration the language is borrowed from.
                ValueLoss::LanguageEntry(language.clone()),
                RequiredValue::LanguageMap,
                &value.to_string(),
            );
            None
        }
    }
}

/// Converts one declaration's source values into what they produce where the declaration sits,
/// binding a refusal, and any nulls left out of the value, to the sinks that gather them.
///
/// The nulls the reading filters already left out, and the ones the conversion leaves out, are
/// recorded only when the declaration keeps a value: a refused or absent value lost the whole
/// declaration, not some of its members. A time written without a zone is read in the zone the
/// record's input states, and a date-time that does not read is filed as `timestamps` says.
pub(crate) fn convert<C: ConversionOutput>(
    ctx: &ResolutionContext,
    name: &NameBuf,
    conversion: ValueConversion,
    read: ReadValue,
    timestamps: TimestampFiling<'_>,
) -> Option<C> {
    let ReadValue { parts, mut omitted } = read;
    let time = TimeReading {
        format: None,
        zone: ctx.input.reading().zone(),
    };
    let outcome = conversion.convert(parts, time, &mut omitted);
    let content = bind_refusal(ctx, name, outcome, timestamps)?;
    ctx.dropped.nulls.record(ctx.site, name, omitted);
    Some(content)
}

/// Binds the outcome of converting one declaration's value to the sink that gathers its refusal.
///
/// A refusal is not a record failure: the declaration drops, the entity is still emitted, and the
/// run reports what was lost and why. Every conversion the resolver runs binds its outcome here, so
/// none of them can forget to.
pub(crate) fn bind_refusal<T>(
    ctx: &ResolutionContext,
    name: &NameBuf,
    outcome: result::Result<Option<T>, ValueRefusal>,
    timestamps: TimestampFiling<'_>,
) -> Option<T> {
    match outcome {
        Ok(value) => value,
        Err(ValueRefusal::Geometry(GeometryRefusal::Inadmissible(refusal))) => {
            ctx.dropped.geometries.record(ctx.path_of(name), refusal);
            None
        }
        Err(ValueRefusal::Geometry(GeometryRefusal::OutsideWgs84(position))) => {
            ctx.dropped.out_of_range_geometries.record(ctx.path_of(name), &position);
            None
        }
        Err(ValueRefusal::JsonPayload(refusal)) => {
            // The key owns the name, which is only borrowed from the mapping's declaration.
            ctx.dropped.json_payloads.record(ctx.sited(name.clone()), refusal);
            None
        }
        Err(ValueRefusal::UnreadableTimestamp { text }) => {
            let (loss, path) = match timestamps {
                TimestampFiling::ObservedAt(owner) => (TimestampLoss::ObservedAt, owner.path()),
                TimestampFiling::ExpiresAt(owner) => (TimestampLoss::ExpiresAt, owner.path()),
                TimestampFiling::Value => (TimestampLoss::AttributeValue, DeclarationTrail::path_of(ctx.owners, name)),
            };
            ctx.dropped.timestamps.record(loss, SitedRef::new(ctx.site, &path), &text);
            None
        }
        Err(ValueRefusal::UnusableValue { required, text }) => {
            ctx.dropped.unusable_values.record(ctx.path_of(name), ValueLoss::Declaration, required, &text);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        attribute::{
            conversion::{source_parts::SourceParts, value_conversion::ValueConversion},
            resolution_error::ResolutionError,
            resolution_fixture::{Resolution, name},
            structured_value::StructureRule,
            timestamp_filing::TimestampFiling,
            value_resolution::{ReadDeclared, ReadValue, bind_refusal, convert, convert_declared, read_declared, read_value},
        },
        dropped_attributes::DroppedAttributes,
        dropped_null::{DroppedNull, NullSite},
    };
    use cassiopeia_batch_sink::{batch_sink::BatchSink, recurring::Recurring};
    use cassiopeia_geometry::{
        error::GeometryError,
        geometry::NgsiLdGeometry,
        policy::GeometryPolicy,
        refusal::GeometryRefusal,
        wgs84::{OutOfRangePosition, check_range},
    };
    use cassiopeia_ir::{attribute_content::AttributeContent, sited::Sited};
    use cassiopeia_mapping::{
        conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
        declaration_trail::{DeclarationTrail, Nesting},
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
    };
    use cassiopeia_ngsi_ld::{
        entity::attribute_path::AttributePath,
        value::{
            json_payload_error::{JsonPayloadError, JsonShape},
            omitted_nulls::OmittedNulls,
            types::{Number, Value},
        },
    };
    use cassiopeia_unreadable_timestamps::timestamp_loss::TimestampLoss;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use smallvec::smallvec;

    /// The parts of the value `attribute` declares, read from `record`.
    fn parts_of(attribute: &str, record: JsonValue) -> Vec<JsonValue> {
        let resolution = Resolution::new(attribute, record);

        read_value(&resolution.context(), &name("value"), resolution.value(), StructureRule::Value)
            .unwrap()
            .parts
            .into_vec()
    }

    /// The conversion of an integer `Property`, which refuses every value that is no integer.
    fn integer() -> ValueConversion {
        ValueConversion::Property(PropertyConversion::One(ValueReading::Integer), GeometryPolicy::default())
    }

    /// The attribute `value` declared as a `languageMap` of four entries.
    const LANGUAGE_ENTRIES: &str = r#"{
        type: "LanguageProperty",
        languageMap: {
            en: { source: "{{ en }}" },
            sl: { source: "{{ sl }}" },
            de: { source: "{{ de }}" },
            fr: { source: "{{ fr }}" },
        },
    }"#;

    /// What the `languageMap` `LANGUAGE_ENTRIES` declares reads as from `record`, as `(tag, text)`
    /// pairs, or `None` when no entry gave text.
    fn language_entries(record: JsonValue) -> Option<Vec<(String, String)>> {
        let resolution = Resolution::new(LANGUAGE_ENTRIES, record);
        let ReadDeclared::Language(map) = read_declared(&resolution.context(), &name("value"), resolution.declared()).unwrap() else {
            panic!("expected a language map built entry by entry");
        };

        map.map(|map| {
            map.iter()
                .map(|(tag, text)| (tag.as_str().to_owned(), text.strings().first().clone()))
                .collect()
        })
    }

    /// Every null the sink recorded, with how many values lost one there.
    fn null_entries(dropped: DroppedAttributes) -> Vec<(DroppedNull, u64)> {
        BatchSink::from(dropped.nulls)
            .into_entries()
            .map(|(null, record)| (null, record.occurrences().get()))
            .collect()
    }

    #[test]
    fn the_whole_record_template_binds_the_record_without_the_run_variables() {
        let resolution = Resolution::new(r#"{ source: "{{ context }}" }"#, json!({"a": 1, "b": [2]})).with_variables(json!({"network": "bikes"}));

        let read = read_value(&resolution.context(), &name("value"), resolution.value(), StructureRule::Value).unwrap();

        assert_eq!(read.parts.into_vec(), [json!({"a": 1, "b": [2]})]);
        assert!(read.omitted.is_empty());
    }

    #[test]
    fn a_template_resolves_against_the_record() {
        assert_eq!(parts_of(r#"{ source: "{{ temperature }}" }"#, json!({"temperature": 21.5})), [json!(21.5)]);
    }

    #[test]
    fn a_template_resolves_against_the_run_variables_beside_the_record() {
        let resolution = Resolution::new(r#"{ source: "{{ vars.network }}" }"#, json!({"temperature": 21.5})).with_variables(json!({"network": "bikes"}));

        let read = read_value(&resolution.context(), &name("value"), resolution.value(), StructureRule::Value).unwrap();

        assert_eq!(read.parts.into_vec(), [json!("bikes")]);
    }

    #[test]
    fn a_literal_that_is_not_text_is_taken_as_written() {
        for (source, expected) in [("42", json!(42)), ("true", json!(true)), (r#"{ unit: "CEL" }"#, json!({"unit": "CEL"}))] {
            let attribute = format!("{{ source: {source} }}");

            assert_eq!(parts_of(&attribute, json!({"unit": "ignored"})), [expected], "{source}");
        }
    }

    #[test]
    fn a_list_form_source_resolves_each_part_in_order() {
        assert_eq!(
            parts_of(r#"{ source: ["{{ street }}", " ", "{{ number }}"] }"#, json!({"street": "Ring", "number": 7})),
            [json!("Ring"), json!(" "), json!(7)]
        );
    }

    #[test]
    fn a_list_form_source_that_reads_the_record_and_finds_nothing_gives_no_parts() {
        assert_eq!(parts_of(r#"{ source: ["Station-", "{{ id }}"] }"#, json!({"other": 1})), [] as [JsonValue; 0]);
        assert_eq!(parts_of(r#"{ source: ["{{ a }}", "{{ b }}"] }"#, json!({"a": null})), [] as [JsonValue; 0]);
    }

    #[test]
    fn a_declaration_naming_no_source_gives_no_parts() {
        assert_eq!(parts_of("{}", json!({"a": 1})), [] as [JsonValue; 0]);
    }

    #[test]
    fn a_template_that_fails_to_render_is_the_failure_of_the_read() {
        let resolution = Resolution::new(r#"{ source: "{{ missing | split(pat=' ') }}" }"#, json!({"a": 1}));

        let read = read_value(&resolution.context(), &name("value"), resolution.value(), StructureRule::Value);

        assert!(matches!(read, Err(ResolutionError::Template { .. })));
    }

    #[test]
    fn members_assemble_one_object_leaving_out_the_members_that_give_nothing() {
        let attribute = r#"{ mappings: { city: { source: "{{ city }}" }, street: { source: "{{ street }}" }, zip: { source: "{{ zip }}" } } }"#;

        assert_eq!(
            parts_of(attribute, json!({"city": "Wien", "zip": 1010})),
            [json!({"city": "Wien", "zip": "1010"})]
        );
    }

    #[test]
    fn members_that_all_give_nothing_assemble_no_part_rather_than_an_empty_object() {
        let attribute = r#"{ mappings: { city: { source: "{{ city }}" }, street: { source: "{{ street }}" } } }"#;

        assert_eq!(parts_of(attribute, json!({"other": 1})), [] as [JsonValue; 0]);
    }

    #[test]
    fn a_member_keeps_the_nulls_it_read_until_the_attribute_holding_it_admits_them() {
        let resolution = Resolution::new(
            r#"{ mappings: { info: { source: "{{ info }}", transformation: "object" } } }"#,
            json!({"info": {"a": null, "b": 1}}),
        );

        let read = read_value(&resolution.context(), &name("value"), resolution.value(), StructureRule::Value).unwrap();

        assert_eq!(read.parts.into_vec(), [json!({"info": {"a": null, "b": 1}})]);
        assert!(resolution.dropped.nulls.is_empty());
    }

    #[test]
    fn members_nested_past_the_guard_depth_fail_the_read() {
        let resolution = Resolution::new(r#"{ mappings: { city: { source: "{{ city }}" } } }"#, json!({"city": "Wien"}));
        let (mut at_limit, mut below_limit) = (resolution.context(), resolution.context());
        at_limit.depth = 50;
        below_limit.depth = 49;

        assert!(matches!(
            read_value(&at_limit, &name("value"), resolution.value(), StructureRule::Value),
            Err(ResolutionError::RecursionLimitExceeded { depth: 51 })
        ));
        assert!(read_value(&below_limit, &name("value"), resolution.value(), StructureRule::Value).is_ok());
    }

    #[test]
    fn a_value_read_whole_is_read_with_the_conversion_its_type_declares() {
        let resolution = Resolution::new(r#"{ source: "{{ count }}", transformation: "integer" }"#, json!({"count": "7"}));

        let Ok(ReadDeclared::Parts(read, conversion)) = read_declared(&resolution.context(), &name("value"), resolution.declared()) else {
            panic!("expected source values to convert");
        };

        assert_eq!(read.parts.into_vec(), [json!("7")]);
        assert_eq!(conversion, integer());
    }

    #[test]
    fn a_language_map_keeps_only_the_entries_that_gave_non_empty_text() {
        assert_eq!(
            language_entries(json!({"en": "Hello", "sl": null, "de": "", "fr": "Bonjour"})),
            Some(vec![("en".to_owned(), "Hello".to_owned()), ("fr".to_owned(), "Bonjour".to_owned())])
        );
    }

    #[test]
    fn a_language_map_none_of_whose_entries_gave_text_is_no_map() {
        assert_eq!(language_entries(json!({"sl": null, "de": ""})), None);
    }

    #[test]
    fn a_language_map_converts_into_the_content_of_its_attribute() {
        let resolution = Resolution::new(LANGUAGE_ENTRIES, json!({"en": "Hello"}));
        let read = read_declared(&resolution.context(), &name("value"), resolution.declared()).unwrap();

        let content = convert_declared::<AttributeContent>(&resolution.context(), &name("value"), read).unwrap();

        let AttributeContent::Language(map) = content else {
            panic!("expected a language map, got {content:?}");
        };
        assert_eq!(
            map.iter()
                .map(|(tag, text)| (tag.as_str(), text.strings().first().as_str()))
                .collect::<Vec<_>>(),
            [("en", "Hello")]
        );
    }

    #[test]
    fn a_language_map_without_entries_converts_into_nothing() {
        let resolution = Resolution::new(LANGUAGE_ENTRIES, json!({}));

        assert_eq!(
            convert_declared::<AttributeContent>(&resolution.context(), &name("value"), ReadDeclared::Language(None)),
            None
        );
    }

    #[test]
    fn a_kept_value_records_the_nulls_its_reading_and_its_conversion_left_out_once_per_site() {
        let resolution = Resolution::new("{}", json!({}));
        let read = ReadValue {
            parts: smallvec![json!("7")],
            omitted: OmittedNulls {
                array_items: 2,
                object_members: 1,
            },
        };

        let content = convert::<AttributeContent>(&resolution.context(), &name("value"), integer(), read, TimestampFiling::Value);

        assert_eq!(content, Some(AttributeContent::Value(Value::Number(Number::Integer(7)))));
        assert_eq!(
            null_entries(resolution.dropped),
            [
                (
                    DroppedNull {
                        attribute: Sited::new(None, name("value")),
                        site: NullSite::ArrayItem,
                    },
                    1
                ),
                (
                    DroppedNull {
                        attribute: Sited::new(None, name("value")),
                        site: NullSite::ObjectMember,
                    },
                    1
                ),
            ]
        );
    }

    #[test]
    fn a_refused_value_records_no_nulls_since_the_whole_declaration_was_lost() {
        let resolution = Resolution::new("{}", json!({}));
        let read = ReadValue {
            parts: smallvec![json!("abc")],
            omitted: OmittedNulls {
                array_items: 1,
                object_members: 0,
            },
        };

        let content = convert::<AttributeContent>(&resolution.context(), &name("value"), integer(), read, TimestampFiling::Value);

        assert_eq!(content, None);
        assert!(resolution.dropped.nulls.is_empty());
        assert!(!resolution.dropped.unusable_values.is_empty());
    }

    #[test]
    fn an_absent_value_records_no_nulls_and_no_refusal() {
        let resolution = Resolution::new("{}", json!({}));
        let read = ReadValue {
            parts: SourceParts::new(),
            omitted: OmittedNulls {
                array_items: 0,
                object_members: 3,
            },
        };

        let content = convert::<AttributeContent>(&resolution.context(), &name("value"), integer(), read, TimestampFiling::Value);

        assert_eq!(content, None);
        assert!(resolution.dropped.nulls.is_empty());
        assert!(resolution.dropped.unusable_values.is_empty());
    }

    /// What `bind_refusal` makes of `outcome`, for a declaration `value` held beneath the
    /// sub-attribute `temperature`, with the sinks it recorded into.
    fn binding(outcome: Result<Option<u8>, ValueRefusal>, timestamps: TimestampFiling<'_>) -> (Option<u8>, Resolution) {
        let resolution = Resolution::new("{}", json!({}));
        let temperature = name("temperature");
        let owner = DeclarationTrail::below(&temperature, Nesting::SubAttribute, None);
        let base = resolution.context();
        let ctx = base.beneath(&owner);

        (bind_refusal(&ctx, &name("value"), outcome, timestamps), resolution)
    }

    #[test]
    fn a_value_that_was_read_or_was_absent_binds_to_itself_and_records_nothing() {
        for outcome in [Some(5), None] {
            let (bound, resolution) = binding(Ok(outcome), TimestampFiling::Value);

            assert_eq!(bound, outcome);
            assert!(resolution.dropped.geometries.is_empty());
            assert!(resolution.dropped.out_of_range_geometries.is_empty());
            assert!(resolution.dropped.json_payloads.is_empty());
            assert!(resolution.dropped.timestamps.is_empty());
            assert!(resolution.dropped.unusable_values.is_empty());
        }
    }

    #[test]
    fn an_inadmissible_geometry_is_filed_under_the_path_of_the_declaration() {
        let refusal = ValueRefusal::Geometry(GeometryRefusal::Inadmissible(GeometryError::GeometryCollection));

        let (bound, resolution) = binding(Err(refusal), TimestampFiling::Value);

        assert_eq!(bound, None);
        let entries = BatchSink::from(resolution.dropped.geometries)
            .into_entries()
            .map(|(dropped, record)| (dropped.attribute.to_string(), dropped.refusal, record.occurrences().get()))
            .collect::<Vec<_>>();
        assert_eq!(entries, [("temperature.value".to_owned(), GeometryError::GeometryCollection, 1)]);
    }

    #[test]
    fn a_geometry_outside_wgs84_is_filed_under_the_path_of_the_declaration() {
        let point = NgsiLdGeometry::Point {
            coordinates: [2600.5, 0.0].into(),
        };
        let position: OutOfRangePosition = check_range(&point).unwrap_err();
        let example = position.to_string();

        let (bound, resolution) = binding(Err(ValueRefusal::Geometry(GeometryRefusal::OutsideWgs84(position))), TimestampFiling::Value);

        assert_eq!(bound, None);
        let entries = BatchSink::from(resolution.dropped.out_of_range_geometries)
            .into_entries()
            .map(|(path, record)| (path.to_string(), record.example.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(entries, [("temperature.value".to_owned(), example)]);
    }

    #[test]
    fn a_refused_json_payload_is_filed_under_the_name_of_the_declaration() {
        let refusal = JsonPayloadError::NotAnObject { found: JsonShape::Number };

        let (bound, resolution) = binding(Err(ValueRefusal::JsonPayload(refusal)), TimestampFiling::Value);

        assert_eq!(bound, None);
        let entries = BatchSink::from(resolution.dropped.json_payloads)
            .into_entries()
            .map(|(refused, record)| (refused.attribute, refused.refusal, record.occurrences().get()))
            .collect::<Vec<_>>();
        assert_eq!(entries, [(Sited::new(None, name("value")), refusal, 1)]);
    }

    #[test]
    fn an_unusable_value_is_filed_under_the_path_of_the_declaration_quoting_the_value() {
        let (bound, resolution) = binding(Err(ValueRefusal::unusable(RequiredValue::Integer, "abc")), TimestampFiling::Value);

        assert_eq!(bound, None);
        let entries = BatchSink::from(resolution.dropped.unusable_values)
            .into_entries()
            .map(|(unusable, record)| (unusable.attribute, unusable.required, record.example.to_string()))
            .collect::<Vec<_>>();
        let path = AttributePath::new(name("temperature"), vec![name("value")], Vec::new());
        assert_eq!(entries, [(Sited::new(None, path), RequiredValue::Integer, "abc".to_owned())]);
    }

    #[test]
    fn an_unreadable_date_time_is_the_loss_of_the_declaration_s_own_value_named_by_its_path() {
        let refusal = ValueRefusal::UnreadableTimestamp { text: "soon".into() };

        let (bound, resolution) = binding(Err(refusal), TimestampFiling::Value);

        assert_eq!(bound, None);
        assert_eq!(
            resolution.timestamp_losses(),
            [(TimestampLoss::AttributeValue, "temperature.value".to_owned(), "soon".to_owned(), 1)]
        );
    }

    #[test]
    fn an_unreadable_date_time_of_an_observed_at_is_the_loss_of_the_declaration_it_qualifies_named_by_its_path() {
        let refusal = ValueRefusal::UnreadableTimestamp { text: "soon".into() };
        let (pressure, accuracy) = (name("pressure"), name("accuracy"));
        let outer = DeclarationTrail::below(&pressure, Nesting::SubAttribute, None);
        let inner = DeclarationTrail::below(&accuracy, Nesting::SubAttribute, Some(&outer));

        for (owner, path) in [(&outer, "pressure"), (&inner, "pressure.accuracy")] {
            let (bound, resolution) = binding(Err(refusal.clone()), TimestampFiling::ObservedAt(owner));

            assert_eq!(bound, None);
            assert_eq!(
                resolution.timestamp_losses(),
                [(TimestampLoss::ObservedAt, path.to_owned(), "soon".to_owned(), 1)]
            );
        }
    }
}
