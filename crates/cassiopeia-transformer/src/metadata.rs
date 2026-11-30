use crate::{attribute_builder::build_sub_attribute, distinct_instances::distinct_instances, entity_losses::EntityLosses, qualifier_cache::QualifierCache};
use cassiopeia_ir::{
    attribute_metadata::AttributeMetadata,
    dataset_id_value::DatasetIdValue,
    metadata::EntityMetadata,
    sited_ref::SitedRef,
    sub_attribute::{SubAttribute, SubAttributeInstances},
};
use cassiopeia_ngsi_ld::{
    entity::{
        attribute::{NestedAttributes, NgsiLdAttribute, NgsiLdAttributeWrapper},
        attribute_path::AttributePath,
        dataset_id::DatasetId,
        dataset_reference::DatasetReference,
        name::NameBuf,
        value_type::ValueType,
    },
    value::types::Value,
};
use cassiopeia_unreadable_timestamps::timestamp_loss::TimestampLoss;
use cefact_units::UnitCode;
use chrono::{DateTime, Utc};

/// The NGSI-LD metadata resolved for one attribute (or one relationship instance).
///
/// The standard qualifiers NGSI-LD defines on an attribute (ETSI GS CIM 009 v1.9.1 clauses 4.5.2.2
/// and 4.22) are lifted into typed fields; every sub-attribute the mapping declared is carried as
/// the NGSI-LD kind it was declared as in `custom_attributes`.
pub struct MetadataSummary {
    /// The `observedAt` temporal qualifier.
    pub observed_at: Option<DateTime<Utc>>,
    /// The `expiresAt` temporal qualifier, the instant after which the value ceases to hold (ETSI
    /// GS CIM 009 v1.9.1 clause 4.22).
    pub expires_at: Option<DateTime<Utc>>,
    /// The `unitCode` qualifier, valid only on a Property.
    pub unit_code: Option<UnitCode>,
    /// The `datasetId` qualifier (ETSI GS CIM 009 v1.9.1 clause 4.5.5.1), absent for the default
    /// instance.
    pub dataset_id: Option<DatasetId>,
    /// Any further declared sub-attributes, each built as the NGSI-LD kind it was declared as (a
    /// Property or one of its subclasses, ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).
    pub custom_attributes: NestedAttributes,
    /// The `valueType` the declaration named for the value (ETSI GS CIM 009 v1.9.1 clause 4.5.2),
    /// valid only on a Property or one of its subclasses.
    pub value_type: Option<ValueType>,
}

impl MetadataSummary {
    /// Carries the `valueType` the attribute's declaration named, which lives on the declaration
    /// rather than among the properties this summary is resolved from.
    #[must_use]
    pub fn with_value_type(self, value_type: Option<ValueType>) -> MetadataSummary {
        MetadataSummary { value_type, ..self }
    }
}

/// Resolves the metadata declared for one attribute into typed NGSI-LD qualifiers.
///
/// `index` selects one entry of per-item metadata (used for the instances of a `ListRelationship`);
/// when it is `None`, the attribute's shared metadata is read.
///
/// `cache` carries the already-parsed `observedAt` texts and unit codes a mapping repeats across
/// attributes, and `losses` gathers, beneath the entity the attribute belongs to, the qualifiers
/// that could not be used: an `observedAt` or
/// `expiresAt` that would not read at all, and a `unitCode` that is no UN/CEFACT code, each left off,
/// and a `datasetId` that is no URI.
///
/// Returns `None` when the declaration's `datasetId` is no URI: the declaration cannot be written as
/// the instance the mapping declared, so the caller drops the instance, or the attribute, it
/// describes.
#[must_use]
pub fn transform_metadata(
    metadata: Option<&EntityMetadata>,
    attr_name: &NameBuf,
    index: Option<usize>,
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<MetadataSummary> {
    let declared = metadata.and_then(|metadata| metadata.get(attr_name.as_str())).and_then(|storage| match index {
        Some(index) => storage.get_for_index(index),
        None => storage.as_shared(),
    });

    match declared {
        Some(declared) => summary_from(declared, attr_name, &[], cache, losses),
        None => Some(empty_summary()),
    }
}

/// What a declaration's `datasetId` qualifier names.
enum DatasetIdQualifier {
    /// The default instance: the qualifier carries no text, or `@none`.
    Default,
    /// The dataset the instance belongs to.
    Named(DatasetId),
    /// Text that names no dataset Cassiopeia can write, so the declaration carrying it is lost.
    Refused,
}

/// The path of the declaration whose metadata is read: the top-level attribute `attribute`, or the
/// sub-attribute the trail `beneath` it names.
fn path_of(attribute: &NameBuf, beneath: &[&NameBuf]) -> AttributePath {
    // The path owns its names, since a sink keeps it past the entity; only a lost qualifier, or a
    // duplicate instance, pays for it.
    AttributePath::new(attribute.clone(), beneath.iter().map(|&name| name.clone()).collect(), Vec::new())
}

/// Reads a `datasetId` qualifier, recording it against the declaration `attribute` and `beneath`
/// name when it names no dataset.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.5.1 types a `datasetId` as a URI or the keyword `@none`, which
/// names the default instance. The value is read as the run would quote it ([`Value::reported_text`]):
/// a value the record does not carry, like `@none`, names the default instance, so only text that
/// names a dataset is judged. Written without its `datasetId`, a refused instance would become the
/// default instance, so the declaration is lost rather than left without the qualifier.
fn dataset_id(value: &Value, attribute: &NameBuf, beneath: &[&NameBuf], losses: EntityLosses<'_>) -> DatasetIdQualifier {
    let Some(text) = value.reported_text() else {
        return DatasetIdQualifier::Default;
    };
    match DatasetReference::read(&text) {
        Ok(DatasetReference::Default) => DatasetIdQualifier::Default,
        Ok(DatasetReference::Named(dataset_id)) => DatasetIdQualifier::Named(dataset_id),
        Err(_) => {
            losses.sinks.dataset_ids.record(SitedRef::new(losses.site, &path_of(attribute, beneath)), &text);
            DatasetIdQualifier::Refused
        }
    }
}

/// Records a temporal qualifier that would not read as an instant against the declaration
/// `attribute` and `beneath` name.
///
/// An attribute whose qualifier is dropped is still published, so nothing downstream can tell the
/// qualifier was ever meant to be there: a temporal series built from `observedAt` has no instant to
/// fold on (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2), and an `expiresAt` that would have bounded the
/// value's validity is gone (clause 4.22). Which values are "not carried" rather than unreadable is
/// the shared rule in
/// [`Value::reported_text`].
fn record_unreadable(loss: TimestampLoss, attribute: &NameBuf, beneath: &[&NameBuf], value: &Value, losses: EntityLosses<'_>) {
    if let Some(text) = value.reported_text() {
        losses
            .sinks
            .timestamps
            .record(loss, SitedRef::new(losses.site, &path_of(attribute, beneath)), text.as_ref());
    }
}

/// The UN/CEFACT code a `unitCode` qualifier carries, recording the qualifier as lost when it carries
/// none.
///
/// ETSI GS CIM 009 v1.9.1 clause 4.5.2 admits only a Recommendation No. 20 common code as a
/// `unitCode`, so any other text leaves the attribute without one; the attribute is still published,
/// and the loss is recorded against the declaration `attribute` and `beneath` name so the run can name
/// the text. The code is looked up
/// as the run would quote it, by the rule that tells a value "not carried" from one that is present
/// ([`Value::reported_text`]): text without the whitespace around it, and any other value by its JSON
/// rendering, so a source that holds the code `59` as a number still yields it.
fn unit_code(value: &Value, attribute: &NameBuf, beneath: &[&NameBuf], cache: &mut QualifierCache<'_>, losses: EntityLosses<'_>) -> Option<UnitCode> {
    let text = value.reported_text()?;
    let code = cache.unit_code(&text);
    if code.is_none() {
        losses.sinks.unit_codes.record(SitedRef::new(losses.site, &path_of(attribute, beneath)), &text);
    }
    code
}

/// An empty summary: no qualifiers and no sub-attributes.
fn empty_summary() -> MetadataSummary {
    MetadataSummary {
        observed_at: None,
        expires_at: None,
        unit_code: None,
        dataset_id: None,
        custom_attributes: NestedAttributes::default(),
        value_type: None,
    }
}

/// Folds an attribute's metadata into a [`MetadataSummary`], recursively.
///
/// The standard qualifiers (NGSI-LD 4.5.2.2 with 4.22) are lifted from their typed fields; every
/// sub-attribute becomes a sub-attribute built as the NGSI-LD kind it declared, carrying its own
/// qualifiers and, recursively, its own sub-attributes (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2). A
/// sub-attribute whose builder rejects its value is dropped rather than emitted malformed.
///
/// `attribute` names the top-level attribute and `beneath` the sub-attributes down to the one this
/// metadata qualifies, so an `observedAt` or `expiresAt` that will not read, a `unitCode` that is no
/// code, or a `datasetId` that is no URI is recorded against that declaration's path: a qualifier a
/// sub-attribute declares is that sub-attribute's to lose.
///
/// Returns `None` when the `datasetId` is no URI. It is read first, so a declaration lost to it
/// reports no other qualifier it carried. A sub-attribute lost to its own `datasetId` drops only that
/// sub-attribute.
fn summary_from(
    metadata: &AttributeMetadata,
    attribute: &NameBuf,
    beneath: &[&NameBuf],
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<MetadataSummary> {
    let mut summary = empty_summary();
    let qualifiers = metadata.qualifiers();

    match qualifiers.dataset_id() {
        None => {}
        // The loss was recorded where the `datasetId` was rendered.
        Some(DatasetIdValue::Lost) => return None,
        Some(DatasetIdValue::Value(declared)) => match dataset_id(declared, attribute, beneath, losses) {
            DatasetIdQualifier::Default => {}
            DatasetIdQualifier::Named(dataset_id) => summary.dataset_id = Some(dataset_id),
            DatasetIdQualifier::Refused => return None,
        },
    }
    if let Some(observed_at) = qualifiers.observed_at() {
        match cache.instant(observed_at) {
            Some(datetime) => summary.observed_at = Some(datetime),
            None => record_unreadable(TimestampLoss::ObservedAt, attribute, beneath, observed_at, losses),
        }
    }
    if let Some(expires_at) = qualifiers.expires_at() {
        match cache.instant(expires_at) {
            Some(datetime) => summary.expires_at = Some(datetime),
            None => record_unreadable(TimestampLoss::ExpiresAt, attribute, beneath, expires_at, losses),
        }
    }
    if let Some(declared) = qualifiers.unit_code() {
        summary.unit_code = unit_code(declared, attribute, beneath, cache, losses);
    }

    for (name, instances) in metadata.sub_attributes() {
        let trail = [beneath, &[name]].concat();
        let built = instances
            .instances()
            .iter()
            .filter_map(|sub| sub_attribute(sub, attribute, &trail, cache, losses));
        let wrapper = match instances {
            SubAttributeInstances::Single(_) => built.into_iter().next(),
            SubAttributeInstances::Multiple(_) => {
                let built = built
                    .flat_map(|wrapper| match wrapper {
                        NgsiLdAttributeWrapper::Single(instance) => vec![*instance],
                        NgsiLdAttributeWrapper::Multi(instances) => instances,
                    })
                    .collect::<Vec<NgsiLdAttribute>>();
                // Only a mapping format v5 declaration gives a sub-attribute instances, and only by
                // its own `datasetId`s, which may resolve to one dataset in one record.
                // A duplicate is recorded under the sub-attribute's own path, which owns its names.
                let path = || path_of(attribute, &trail);
                let built = distinct_instances(&path, built, losses);
                (!built.is_empty()).then_some(NgsiLdAttributeWrapper::Multi(built))
            }
        };
        if let Some(wrapper) = wrapper {
            // The summary owns the name, which is only borrowed from the resolved metadata.
            summary.custom_attributes.insert(name.clone(), Box::new(wrapper));
        }
    }

    Some(summary)
}

/// Builds one sub-attribute, or one instance of a multi-attribute declared as a sub-attribute, from
/// what extraction resolved for it, or `None` when it is lost to its own qualifiers or its content.
fn sub_attribute(
    sub: &SubAttribute,
    attribute: &NameBuf,
    beneath: &[&NameBuf],
    cache: &mut QualifierCache<'_>,
    losses: EntityLosses<'_>,
) -> Option<NgsiLdAttributeWrapper> {
    let sub_meta = summary_from(sub.metadata(), attribute, beneath, cache, losses)?;
    // Shared metadata answers for every instance, so each sub-attribute takes its own copy of the
    // datatype its declaration named.
    let sub_meta = sub_meta.with_value_type(sub.value_type().clone());
    // The metadata is borrowed rather than consumed because shared metadata answers for every
    // instance of a multi-instance attribute, so each sub-attribute built from it takes a copy.
    build_sub_attribute(*sub.kind(), sub.value().clone(), sub.object_type().clone(), sub_meta)
}

#[cfg(test)]
mod tests {
    use crate::{
        instant_cache::InstantCache,
        metadata::{MetadataSummary, transform_metadata},
        qualifier_cache::QualifierCache,
        qualifier_losses::QualifierLosses,
        unit_code_cache::UnitCodeCache,
    };
    use cassiopeia_batch_sink::{batch_sink::BatchSink, recurring::Recurring};
    use cassiopeia_geometry::geometry::NgsiLdGeometry;
    use cassiopeia_ir::{
        attribute_content::AttributeContent,
        attribute_metadata::AttributeMetadata,
        dataset_id_value::DatasetIdValue,
        metadata::{EntityMetadata, MetadataStorage},
        qualifier_values::QualifierValues,
        sited::Sited,
        sub_attribute::{SubAttribute, SubAttributeInstances, SubAttributes},
    };
    use cassiopeia_ngsi_ld::{
        entity::{
            attribute::{
                NgsiLdAttribute,
                NgsiLdAttributeKind,
                NgsiLdAttributeWrapper,
                language_key::LanguageKey,
                localized_text::LocalizedText,
                vocab_term::VocabTerm,
            },
            attribute_path::AttributePath,
            dataset_id::DatasetId,
            entity_types::EntityTypes,
            name::NameBuf,
            value_type::ValueType,
        },
        value::types::{TemporalValue, Value},
    };
    use cassiopeia_unreadable_timestamps::{attribute_loss::AttributeLoss, timestamp_loss::TimestampLoss};
    use cefact_units::UnitCode;
    use chrono::{TimeZone, Utc};
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Value as JsonValue, json};

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).unwrap()
    }

    fn sub(kind: NgsiLdAttributeKind, value: JsonValue) -> SubAttribute {
        SubAttribute::new(kind, AttributeContent::Value(Value::try_from(value).unwrap()), AttributeMetadata::default())
    }

    /// The qualifier value a declaration read, as the extractor stores it.
    fn qualifier(value: JsonValue) -> Value {
        Value::try_from(value).unwrap()
    }

    /// Metadata carrying only the given `qualifiers`.
    fn qualified(qualifiers: QualifierValues) -> AttributeMetadata {
        AttributeMetadata::new(qualifiers, SubAttributes::default())
    }

    /// Metadata carrying only the given sub-attributes.
    fn with_sub_attributes(sub_attributes: impl IntoIterator<Item = (NameBuf, SubAttribute)>) -> AttributeMetadata {
        AttributeMetadata::new(
            QualifierValues::default(),
            sub_attributes
                .into_iter()
                .map(|(name, sub)| (name, SubAttributeInstances::Single(Box::new(sub))))
                .collect(),
        )
    }

    /// The entity metadata holding `metadata` as the shared metadata of `attribute`.
    fn entity_metadata(attribute: &str, metadata: AttributeMetadata) -> EntityMetadata {
        EntityMetadata::from_iter([(name(attribute), MetadataStorage::shared(metadata))])
    }

    /// The vocabulary IRI content a `VocabProperty` sub-attribute resolves to.
    fn vocab(iri: &str) -> AttributeContent {
        AttributeContent::Vocab(vec1::vec1![VocabTerm::new(iri).unwrap()])
    }

    fn attribute(summary: &MetadataSummary, key: &str) -> NgsiLdAttribute {
        let NgsiLdAttributeWrapper::Single(attr) = summary.custom_attributes.get(&name(key)).expect("sub-attribute present").as_ref() else {
            panic!("expected a single sub-attribute");
        };
        attr.as_ref().clone()
    }

    #[test]
    fn a_sub_attribute_carries_the_value_type_its_declaration_named() {
        let declared = ValueType::new("PostalAddress").unwrap();
        let metadata = entity_metadata(
            "address",
            with_sub_attributes([(
                name("formatted"),
                sub(NgsiLdAttributeKind::Property, json!("Pariser Platz")).with_value_type(Some(declared.clone())),
            )]),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("address"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        let NgsiLdAttribute::Property(formatted) = attribute(&summary, "formatted") else {
            panic!("expected a property sub-attribute");
        };
        assert_eq!(formatted.value_type, Some(declared));
        assert_eq!(summary.value_type, None);
    }

    #[test]
    fn absent_metadata_yields_an_empty_summary() {
        let summary = transform_metadata(
            None,
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        assert_eq!(summary.observed_at, None);
        assert_eq!(summary.unit_code, None);
        assert_eq!(summary.dataset_id, None);
        assert!(summary.custom_attributes.is_empty());
    }

    #[test]
    fn the_standard_qualifiers_are_lifted_and_the_rest_become_custom_attributes() {
        let metadata = entity_metadata(
            "temperature",
            AttributeMetadata::new(
                QualifierValues::builder()
                    .observed_at(Some(qualifier(json!("2026-04-03T22:00:20Z"))))
                    .unit_code(Some(qualifier(json!("CEL"))))
                    .build(),
                SubAttributes::from_iter([(
                    name("accuracy"),
                    SubAttributeInstances::Single(Box::new(sub(NgsiLdAttributeKind::Property, json!(0.5)))),
                )]),
            ),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        assert!(summary.observed_at.is_some());
        assert!(summary.unit_code.is_some());
        assert_eq!(summary.custom_attributes.len(), 1);
        assert!(matches!(attribute(&summary, "accuracy"), NgsiLdAttribute::Property(_)));
    }

    /// The summary for a `temperature` whose only qualifier is the `observedAt` `value`.
    fn summary_with_observed_at(value: Value, losses: &QualifierLosses) -> MetadataSummary {
        let metadata = entity_metadata("temperature", qualified(QualifierValues::builder().observed_at(Some(value)).build()));

        transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
        .unwrap()
    }

    #[test]
    fn a_numeric_epoch_observed_at_is_lifted_as_an_instant() {
        let losses = QualifierLosses::new();

        let summary = summary_with_observed_at(Value::from(1_775_253_620_i64), &losses);

        assert!(summary.observed_at.is_some());
        assert!(losses.timestamps.is_empty());
    }

    #[test]
    fn a_numeric_observed_at_that_is_no_epoch_is_recorded_rather_than_lost() {
        let losses = QualifierLosses::new();

        let summary = summary_with_observed_at(Value::from(2026_i64), &losses);

        assert_eq!(summary.observed_at, None);
        let entries = BatchSink::from(losses.timestamps).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].0,
            AttributeLoss {
                loss: TimestampLoss::ObservedAt,
                attribute: Sited::new(None, AttributePath::top_level(name("temperature")))
            }
        );
        assert_eq!(entries[0].1.example.as_ref(), "2026");
    }

    #[test]
    fn an_observed_at_extraction_already_read_as_an_instant_is_lifted_as_that_instant() {
        let losses = QualifierLosses::new();
        let instant = Utc.with_ymd_and_hms(2026, 4, 3, 22, 0, 20).unwrap();

        let summary = summary_with_observed_at(Value::Temporal(TemporalValue::DateTime(instant)), &losses);

        assert_eq!(summary.observed_at, Some(instant));
        assert!(losses.timestamps.is_empty());
    }

    #[test]
    fn a_blank_observed_at_is_absent_rather_than_unreadable() {
        let losses = QualifierLosses::new();

        let summary = summary_with_observed_at(Value::String("  ".into()), &losses);

        assert_eq!(summary.observed_at, None);
        assert!(losses.timestamps.is_empty());
    }

    /// The summary for a `temperature` whose only qualifier is the `expiresAt` `value`.
    fn summary_with_expires_at(value: Value, losses: &QualifierLosses) -> MetadataSummary {
        let metadata = entity_metadata("temperature", qualified(QualifierValues::builder().expires_at(Some(value)).build()));

        transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
        .unwrap()
    }

    #[test]
    fn an_expires_at_is_lifted_as_an_instant_rather_than_left_a_sub_attribute() {
        let losses = QualifierLosses::new();

        let summary = summary_with_expires_at(Value::try_from(json!("2026-10-25T13:00:00Z")).unwrap(), &losses);

        assert_eq!(summary.expires_at, Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
        assert!(summary.custom_attributes.is_empty());
        assert!(losses.timestamps.is_empty());
    }

    #[test]
    fn an_expires_at_extraction_already_read_as_an_instant_is_lifted_as_that_instant() {
        let losses = QualifierLosses::new();
        let instant = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();

        let summary = summary_with_expires_at(Value::Temporal(TemporalValue::DateTime(instant)), &losses);

        assert_eq!(summary.expires_at, Some(instant));
        assert!(losses.timestamps.is_empty());
    }

    #[test]
    fn an_expires_at_that_reads_as_no_instant_is_recorded_under_its_own_loss() {
        let losses = QualifierLosses::new();

        let summary = summary_with_expires_at(Value::try_from(json!("tomorrow")).unwrap(), &losses);

        assert_eq!(summary.expires_at, None);
        assert!(summary.custom_attributes.is_empty());
        let entries = BatchSink::from(losses.timestamps).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].0,
            AttributeLoss {
                loss: TimestampLoss::ExpiresAt,
                attribute: Sited::new(None, AttributePath::top_level(name("temperature")))
            }
        );
        assert_eq!(entries[0].1.example.as_ref(), "tomorrow");
    }

    #[test]
    fn a_blank_expires_at_is_absent_rather_than_unreadable() {
        let losses = QualifierLosses::new();

        let summary = summary_with_expires_at(Value::String("  ".into()), &losses);

        assert_eq!(summary.expires_at, None);
        assert!(losses.timestamps.is_empty());
    }

    #[test]
    fn one_attribute_losing_both_qualifiers_records_each_under_its_own_loss() {
        let losses = QualifierLosses::new();
        let metadata = entity_metadata(
            "temperature",
            qualified(
                QualifierValues::builder()
                    .observed_at(Some(qualifier(json!("nope"))))
                    .expires_at(Some(qualifier(json!("later"))))
                    .build(),
            ),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
        .unwrap();

        assert_eq!(summary.observed_at, None);
        assert_eq!(summary.expires_at, None);
        let entries = BatchSink::from(losses.timestamps).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].0,
            AttributeLoss {
                loss: TimestampLoss::ObservedAt,
                attribute: Sited::new(None, AttributePath::top_level(name("temperature")))
            }
        );
        assert_eq!(
            entries[1].0,
            AttributeLoss {
                loss: TimestampLoss::ExpiresAt,
                attribute: Sited::new(None, AttributePath::top_level(name("temperature")))
            }
        );
    }

    /// The summary for a `pm10` whose only qualifier is the `unitCode` `value`.
    fn summary_with_unit_code(value: JsonValue, losses: &QualifierLosses) -> MetadataSummary {
        let metadata = entity_metadata("pm10", qualified(QualifierValues::builder().unit_code(Some(qualifier(value))).build()));

        transform_metadata(
            Some(&metadata),
            &name("pm10"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
        .unwrap()
    }

    /// Every unknown unit code `losses` recorded, as its attribute, its text, and how often it was met.
    fn unknown_unit_codes(losses: QualifierLosses) -> Vec<(String, String, u64)> {
        BatchSink::from(losses.unit_codes)
            .into_entries()
            .map(|(key, record)| (key.attribute.to_string(), key.text.into_string(), record.occurrences().get()))
            .collect()
    }

    /// One recorded loss, as its attribute, its text, and how often it was met.
    fn entry(attribute: &str, text: &str, occurrences: u64) -> (String, String, u64) {
        (attribute.to_owned(), text.to_owned(), occurrences)
    }

    #[test]
    fn a_recommendation_20_unit_code_is_kept() {
        let losses = QualifierLosses::new();

        let summary = summary_with_unit_code(json!("GQ"), &losses);

        assert_eq!(summary.unit_code, Some(UnitCode::Gq));
        assert!(losses.unit_codes.is_empty());
    }

    #[test]
    fn an_unknown_unit_code_is_left_out_and_recorded() {
        let losses = QualifierLosses::new();

        let summary = summary_with_unit_code(json!("ug/m3x"), &losses);

        assert_eq!(summary.unit_code, None);
        assert!(summary.custom_attributes.is_empty());
        assert_eq!(unknown_unit_codes(losses), [entry("pm10", "ug/m3x", 1)]);
    }

    #[test]
    fn a_non_text_unit_code_is_recorded_by_its_json_text() {
        let losses = QualifierLosses::new();

        let summary = summary_with_unit_code(json!(5), &losses);

        assert_eq!(summary.unit_code, None);
        assert_eq!(unknown_unit_codes(losses), [entry("pm10", "5", 1)]);
    }

    #[test]
    fn a_numeric_unit_code_whose_json_text_is_a_code_is_kept() {
        let losses = QualifierLosses::new();

        let summary = summary_with_unit_code(json!(59), &losses);

        assert_eq!(summary.unit_code, Some(UnitCode::Code59));
        assert!(losses.unit_codes.is_empty());
    }

    #[test]
    fn a_unit_code_is_read_without_the_whitespace_around_it() {
        let losses = QualifierLosses::new();

        let summary = summary_with_unit_code(json!(" GQ "), &losses);

        assert_eq!(summary.unit_code, Some(UnitCode::Gq));
        assert!(losses.unit_codes.is_empty());
    }

    #[test]
    fn a_blank_unit_code_is_absent_rather_than_unknown() {
        let losses = QualifierLosses::new();

        let summary = summary_with_unit_code(json!("  "), &losses);

        assert_eq!(summary.unit_code, None);
        assert!(losses.unit_codes.is_empty());
    }

    #[test]
    fn an_unknown_unit_code_on_a_sub_attribute_is_recorded_against_its_path() {
        let losses = QualifierLosses::new();
        let max = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!(30)).unwrap()),
            qualified(QualifierValues::builder().unit_code(Some(qualifier(json!("x")))).build()),
        );
        let metadata = entity_metadata("temperature", with_sub_attributes([(name("max"), max)]));

        let summary = transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
        .unwrap();

        let NgsiLdAttribute::Property(max) = attribute(&summary, "max") else {
            panic!("expected a property sub-attribute");
        };
        assert_eq!(max.unit_code, None);
        assert_eq!(unknown_unit_codes(losses), [entry("temperature.max", "x", 1)]);
    }

    #[test]
    fn an_unreadable_observed_at_or_expires_at_of_a_sub_attribute_is_recorded_against_its_path_at_any_depth() {
        let losses = QualifierLosses::new();
        let level = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!(2)).unwrap()),
            qualified(QualifierValues::builder().expires_at(Some(qualifier(json!("later")))).build()),
        );
        let accuracy = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!(0.5)).unwrap()),
            AttributeMetadata::new(
                QualifierValues::builder().observed_at(Some(qualifier(json!("nope")))).build(),
                [(name("level"), SubAttributeInstances::Single(Box::new(level)))].into_iter().collect(),
            ),
        );
        let metadata = entity_metadata("temperature", with_sub_attributes([(name("accuracy"), accuracy)]));

        transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
        .unwrap();

        let entries = BatchSink::from(losses.timestamps)
            .into_entries()
            .map(|(lost, _)| (lost.loss, lost.attribute.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(
            entries,
            [
                (TimestampLoss::ObservedAt, "temperature.accuracy".to_owned()),
                (TimestampLoss::ExpiresAt, "temperature.accuracy.level".to_owned()),
            ]
        );
    }

    /// The summary for a `temperature` whose metadata is `declared`, or `None` when its declaration
    /// was lost.
    fn summary_with(declared: AttributeMetadata, losses: &QualifierLosses) -> Option<MetadataSummary> {
        let metadata = entity_metadata("temperature", declared);

        transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            losses.of_entity(None),
        )
    }

    /// The summary for a `temperature` whose only qualifier is the `datasetId` `value`.
    fn summary_with_dataset_id(value: JsonValue, losses: &QualifierLosses) -> Option<MetadataSummary> {
        summary_with(
            qualified(QualifierValues::builder().dataset_id(Some(DatasetIdValue::Value(qualifier(value)))).build()),
            losses,
        )
    }

    /// Every unusable `datasetId` `losses` recorded, as its attribute, its first text, and how often
    /// one was met.
    fn unusable_dataset_ids(losses: QualifierLosses) -> Vec<(String, String, u64)> {
        BatchSink::from(losses.dataset_ids)
            .into_entries()
            .map(|(attribute, record)| (attribute.to_string(), record.example.into_string(), record.occurrences.get()))
            .collect()
    }

    #[test]
    fn a_urn_dataset_id_is_kept() {
        let losses = QualifierLosses::new();

        let summary = summary_with_dataset_id(json!("urn:ngsi-ld:Dataset:gfs"), &losses).expect("the declaration is kept");

        assert_eq!(summary.dataset_id.as_ref().map(DatasetId::as_str), Some("urn:ngsi-ld:Dataset:gfs"));
        assert!(losses.dataset_ids.is_empty());
    }

    #[test]
    fn an_absolute_uri_dataset_id_that_is_no_urn_is_kept_as_written() {
        let losses = QualifierLosses::new();

        let summary = summary_with_dataset_id(json!("https://example.org/datasets/gfs"), &losses).expect("the declaration is kept");

        assert_eq!(summary.dataset_id.as_ref().map(DatasetId::as_str), Some("https://example.org/datasets/gfs"));
        assert!(losses.dataset_ids.is_empty());
    }

    #[test]
    fn a_none_dataset_id_names_the_default_instance() {
        for none in ["@none", " @none "] {
            let losses = QualifierLosses::new();

            let summary = summary_with_dataset_id(json!(none), &losses).expect("the declaration is kept");

            assert_eq!(summary.dataset_id, None, "{none:?}");
            assert!(losses.dataset_ids.is_empty(), "{none:?}");
        }
    }

    #[test]
    fn a_blank_dataset_id_names_the_default_instance() {
        let losses = QualifierLosses::new();

        let summary = summary_with_dataset_id(json!("  "), &losses).expect("the declaration is kept");

        assert_eq!(summary.dataset_id, None);
        assert!(losses.dataset_ids.is_empty());
    }

    #[test]
    fn a_dataset_id_that_is_no_uri_loses_the_declaration_and_is_recorded() {
        let losses = QualifierLosses::new();

        assert!(summary_with_dataset_id(json!("gfs model"), &losses).is_none());
        assert_eq!(unusable_dataset_ids(losses), [entry("temperature", "gfs model", 1)]);
    }

    #[test]
    fn a_relative_reference_dataset_id_loses_the_declaration_and_is_recorded() {
        let losses = QualifierLosses::new();

        assert!(summary_with_dataset_id(json!("datasets/gfs"), &losses).is_none());
        assert_eq!(unusable_dataset_ids(losses), [entry("temperature", "datasets/gfs", 1)]);
    }

    #[test]
    fn a_numeric_dataset_id_loses_the_declaration_and_is_recorded_by_its_json_text() {
        let losses = QualifierLosses::new();

        assert!(summary_with_dataset_id(json!(5), &losses).is_none());
        assert_eq!(unusable_dataset_ids(losses), [entry("temperature", "5", 1)]);
    }

    #[test]
    fn a_declaration_lost_to_its_dataset_id_reports_no_other_qualifier_loss() {
        let losses = QualifierLosses::new();
        let declared = qualified(
            QualifierValues::builder()
                .dataset_id(Some(DatasetIdValue::Value(qualifier(json!("gfs model")))))
                .unit_code(Some(qualifier(json!("bogus"))))
                .build(),
        );

        assert!(summary_with(declared, &losses).is_none());
        assert!(losses.unit_codes.is_empty());
        assert_eq!(unusable_dataset_ids(losses), [entry("temperature", "gfs model", 1)]);
    }

    #[test]
    fn a_sub_attribute_lost_to_its_own_dataset_id_leaves_its_attribute_and_is_recorded_against_its_path() {
        let losses = QualifierLosses::new();
        let accuracy = SubAttribute::new(
            NgsiLdAttributeKind::Property,
            AttributeContent::Value(Value::try_from(json!(0.5)).unwrap()),
            qualified(
                QualifierValues::builder()
                    .dataset_id(Some(DatasetIdValue::Value(qualifier(json!("x y")))))
                    .build(),
            ),
        );

        let summary = summary_with(with_sub_attributes([(name("accuracy"), accuracy)]), &losses).expect("the attribute is kept");

        assert!(!summary.custom_attributes.contains_key(&name("accuracy")));
        assert_eq!(unusable_dataset_ids(losses), [entry("temperature.accuracy", "x y", 1)]);
    }

    #[test]
    fn one_cache_shared_across_attributes_yields_the_same_summaries_as_fresh_ones() {
        let shared = qualified(
            QualifierValues::builder()
                .observed_at(Some(qualifier(json!("2026-04-03T22:00:20Z"))))
                .unit_code(Some(qualifier(json!("KWH"))))
                .build(),
        );
        let mut metadata = EntityMetadata::default();
        metadata.insert(name("import"), MetadataStorage::shared(shared.clone()));
        metadata.insert(name("export"), MetadataStorage::shared(shared));

        let mut observed_at = InstantCache::new();
        let mut unit_codes = UnitCodeCache::new();
        let mut cache = QualifierCache::new(&mut observed_at, &mut unit_codes);
        let first = transform_metadata(Some(&metadata), &name("import"), None, &mut cache, QualifierLosses::new().of_entity(None)).unwrap();
        let second = transform_metadata(Some(&metadata), &name("export"), None, &mut cache, QualifierLosses::new().of_entity(None)).unwrap();
        let fresh = transform_metadata(
            Some(&metadata),
            &name("export"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        assert_eq!(first.observed_at, second.observed_at);
        assert_eq!(first.unit_code, second.unit_code);
        assert_eq!(second.observed_at, fresh.observed_at);
        assert_eq!(second.unit_code, fresh.unit_code);
    }

    #[test]
    fn attributes_carrying_different_qualifiers_each_resolve_through_one_cache() {
        let early = qualified(
            QualifierValues::builder()
                .observed_at(Some(qualifier(json!("2026-04-03T22:00:20Z"))))
                .unit_code(Some(qualifier(json!("KWH"))))
                .build(),
        );
        let late = qualified(
            QualifierValues::builder()
                .observed_at(Some(qualifier(json!("2026-04-03T23:15:00Z"))))
                .unit_code(Some(qualifier(json!("VLT"))))
                .build(),
        );
        let mut metadata = EntityMetadata::default();
        metadata.insert(name("energy"), MetadataStorage::shared(early));
        metadata.insert(name("voltage"), MetadataStorage::shared(late));

        let mut observed_at = InstantCache::new();
        let mut unit_codes = UnitCodeCache::new();
        let mut cache = QualifierCache::new(&mut observed_at, &mut unit_codes);
        let energy = transform_metadata(Some(&metadata), &name("energy"), None, &mut cache, QualifierLosses::new().of_entity(None)).unwrap();
        let voltage = transform_metadata(Some(&metadata), &name("voltage"), None, &mut cache, QualifierLosses::new().of_entity(None)).unwrap();

        assert!(energy.observed_at.is_some());
        assert!(voltage.observed_at.is_some());
        assert_ne!(energy.observed_at, voltage.observed_at);
        assert_ne!(energy.unit_code, voltage.unit_code);
        assert_eq!(
            energy.unit_code,
            transform_metadata(
                Some(&metadata),
                &name("energy"),
                None,
                &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
                QualifierLosses::new().of_entity(None),
            )
            .unwrap()
            .unit_code
        );
    }

    #[test]
    fn a_vocab_property_sub_attribute_keeps_its_kind() {
        let metadata = entity_metadata(
            "sugars",
            with_sub_attributes([(
                name("level"),
                SubAttribute::new(
                    NgsiLdAttributeKind::VocabProperty,
                    vocab("https://example.org/level/high"),
                    AttributeMetadata::default(),
                ),
            )]),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("sugars"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        let NgsiLdAttribute::VocabProperty(property) = attribute(&summary, "level") else {
            panic!("expected a vocab property sub-attribute");
        };
        assert_eq!(property.vocab.first().to_string(), "https://example.org/level/high");
    }

    #[test]
    fn a_list_property_and_a_language_property_sub_attribute_keep_their_kinds() {
        let metadata = entity_metadata(
            "sugars",
            with_sub_attributes([
                (name("tags"), sub(NgsiLdAttributeKind::ListProperty, json!(["a", "b"]))),
                (
                    name("label"),
                    SubAttribute::new(
                        NgsiLdAttributeKind::LanguageProperty,
                        AttributeContent::Language(
                            [("en", "high"), ("fr", "eleve")]
                                .into_iter()
                                .map(|(tag, text)| (LanguageKey::new(tag).unwrap(), LocalizedText::from(text.to_owned())))
                                .collect(),
                        ),
                        AttributeMetadata::default(),
                    ),
                ),
            ]),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("sugars"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        assert!(matches!(attribute(&summary, "tags"), NgsiLdAttribute::ListProperty(_)));
        assert!(matches!(attribute(&summary, "label"), NgsiLdAttribute::LanguageProperty(_)));
    }

    #[test]
    fn a_geo_property_sub_attribute_is_built_around_the_geometry_extraction_typed() {
        // A ring wound clockwise, as a `winding: keep` policy leaves it; building the sub-attribute
        // must not rewind it.
        let clockwise = NgsiLdGeometry::Polygon {
            coordinates: vec![vec![
                [0.0, 0.0].into(),
                [0.0, 2.0].into(),
                [2.0, 2.0].into(),
                [2.0, 0.0].into(),
                [0.0, 0.0].into(),
            ]],
        };
        let metadata = entity_metadata(
            "name",
            with_sub_attributes([(
                name("footprint"),
                SubAttribute::new(
                    NgsiLdAttributeKind::GeoProperty,
                    AttributeContent::Value(Value::Geospatial(Box::new(clockwise.clone()))),
                    AttributeMetadata::default(),
                ),
            )]),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("name"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        let NgsiLdAttribute::GeoProperty(footprint) = attribute(&summary, "footprint") else {
            panic!("expected a geo property sub-attribute");
        };
        assert_eq!(footprint.value, clockwise);
    }

    #[test]
    fn an_untyped_sub_attribute_stays_a_property() {
        let metadata = entity_metadata(
            "temperature",
            with_sub_attributes([(name("accuracy"), sub(NgsiLdAttributeKind::Property, json!(0.5)))]),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("temperature"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        assert!(matches!(attribute(&summary, "accuracy"), NgsiLdAttribute::Property(_)));
    }

    #[test]
    fn a_relationship_sub_attribute_becomes_a_relationship_with_object_type_and_nested_sub_attribute() {
        let inner = with_sub_attributes([(name("billingOrder"), sub(NgsiLdAttributeKind::Property, json!(0)))]);
        let relationship = SubAttribute::new_relationship(
            NgsiLdAttributeKind::Relationship,
            Value::try_from(json!("urn:ngsi-ld:Character:JackSparrow")).unwrap(),
            Some(name("Character").into()),
            inner,
        );
        let metadata = entity_metadata("hasLeadActor", with_sub_attributes([(name("playsCharacter"), relationship)]));

        let summary = transform_metadata(
            Some(&metadata),
            &name("hasLeadActor"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        let NgsiLdAttribute::Relationship(relationship) = attribute(&summary, "playsCharacter") else {
            panic!("expected a relationship sub-attribute");
        };
        assert_eq!(relationship.object.first().to_string(), "urn:ngsi-ld:Character:JackSparrow");
        assert_eq!(relationship.object_type, Some(EntityTypes::from(name("Character"))));
        assert!(relationship.attributes.contains_key(&name("billingOrder")));
    }

    #[test]
    fn a_two_level_nested_sub_attribute_carries_its_own_sub_attribute() {
        let inner = with_sub_attributes([(name("source"), sub(NgsiLdAttributeKind::Property, json!("measured")))]);
        let metadata = entity_metadata(
            "sugars",
            with_sub_attributes([(
                name("level"),
                SubAttribute::new(NgsiLdAttributeKind::VocabProperty, vocab("https://example.org/level/high"), inner),
            )]),
        );

        let summary = transform_metadata(
            Some(&metadata),
            &name("sugars"),
            None,
            &mut QualifierCache::new(&mut InstantCache::new(), &mut UnitCodeCache::new()),
            QualifierLosses::new().of_entity(None),
        )
        .unwrap();

        let NgsiLdAttribute::VocabProperty(property) = attribute(&summary, "level") else {
            panic!("expected a vocab property sub-attribute");
        };
        let NgsiLdAttributeWrapper::Single(nested) = property.attributes.get(&name("source")).expect("nested sub-attribute").as_ref() else {
            panic!("expected a single nested sub-attribute");
        };
        assert!(matches!(nested.as_ref(), NgsiLdAttribute::Property(_)));
    }
}
