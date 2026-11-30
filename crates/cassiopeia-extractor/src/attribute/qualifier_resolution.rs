use crate::{
    attribute::{
        conversion::value_conversion::ValueConversion,
        earlier_instance::EarlierInstance,
        resolution_context::ResolutionContext,
        resolution_error::{ResolutionError, Result},
        structured_value::StructureRule,
        timestamp_filing::TimestampFiling,
        value_resolution::{bind_refusal, convert, read_value},
    },
    value_loss::ValueLoss,
};
use cassiopeia_geometry::policy::GeometryPolicy;
use cassiopeia_ir::{attribute_content::AttributeContent, dataset_id_value::DatasetIdValue, qualifier_values::QualifierValues};
use cassiopeia_mapping::{
    document::{
        attribute_declaration::AttributeDeclaration,
        dataset_id_declaration::DatasetIdDeclaration,
        qualifiers::QualifierDeclaration,
        template_form::Compiled,
    },
    reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
    template::uri::uri_failure::UriFailure,
};
use cassiopeia_ngsi_ld::{
    entity::{attribute_qualifier::AttributeQualifier, name::NameBuf},
    value::types::Value,
};
use compact_str::CompactString;

/// A qualifier whose value is read from the record as a `Property` value: every qualifier but
/// `datasetId`, which is rendered as a URI template or read as a mapping format v4 one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadQualifier {
    /// The `observedAt`.
    ObservedAt,
    /// The `expiresAt`.
    ExpiresAt,
    /// A `Property`'s `unitCode`.
    UnitCode,
}

// Manual because each read qualifier is the qualifier of the same name, which no derive maps.
impl From<ReadQualifier> for AttributeQualifier {
    fn from(qualifier: ReadQualifier) -> AttributeQualifier {
        match qualifier {
            ReadQualifier::ObservedAt => AttributeQualifier::ObservedAt,
            ReadQualifier::ExpiresAt => AttributeQualifier::ExpiresAt,
            ReadQualifier::UnitCode => AttributeQualifier::UnitCode,
        }
    }
}

/// Resolves the qualifiers `declaration` declares against the record, each by what it is.
///
/// `ctx` is the context the declaration's sub-attributes resolve in, beneath the declaration, so a
/// loss among the qualifiers is named by its path. A read qualifier one of the `earlier` instances of
/// the same attribute declares alike takes what it resolved to (see [`EarlierInstance`]). The
/// `datasetId` is resolved first, then each read qualifier as a `Property` value through its own
/// reading, in a fixed order: `observedAt`, `expiresAt`, then a `Property`'s `unitCode`. A qualifier
/// that resolves to nothing, or to anything but an NGSI-LD Value, carries nothing.
///
/// # Errors
/// Returns [`ResolutionError::Template`] when a qualifier's template fails to render, and
/// [`ResolutionError::RecursionLimitExceeded`] past the guard depth.
pub(crate) fn resolve_qualifiers(
    ctx: &ResolutionContext,
    declaration: &AttributeDeclaration<Compiled>,
    earlier: &[EarlierInstance<'_>],
) -> Result<QualifierValues> {
    let value = |qualifier| -> Result<Option<Value>> {
        let Some(declared) = declared_qualifier(declaration, qualifier) else {
            return Ok(None);
        };
        match earlier
            .iter()
            .find(|instance| declared_qualifier(instance.declaration, qualifier) == Some(declared))
        {
            // Each instance owns its metadata, so the value an identical declaration resolved is
            // copied into it rather than resolved again.
            Some(instance) => Ok(resolved_qualifier(instance.metadata.qualifiers(), qualifier).cloned()),
            None => resolve_qualifier(ctx, AttributeQualifier::from(qualifier), declared),
        }
    };
    Ok(QualifierValues::builder()
        .dataset_id(resolve_dataset_id(ctx, declaration.qualifiers().dataset_id().as_ref())?)
        .observed_at(value(ReadQualifier::ObservedAt)?)
        .expires_at(value(ReadQualifier::ExpiresAt)?)
        .unit_code(value(ReadQualifier::UnitCode)?)
        .build())
}

/// How `declaration` declares the read qualifier `qualifier`, if it does.
fn declared_qualifier(declaration: &AttributeDeclaration<Compiled>, qualifier: ReadQualifier) -> Option<&QualifierDeclaration<Compiled>> {
    let qualifiers = declaration.qualifiers();
    match qualifier {
        ReadQualifier::ObservedAt => qualifiers.observed_at().as_ref(),
        ReadQualifier::ExpiresAt => qualifiers.expires_at().as_ref(),
        ReadQualifier::UnitCode => declaration.unit_code(),
    }
}

/// What the read qualifier `qualifier` resolved to among `values`.
fn resolved_qualifier(values: &QualifierValues, qualifier: ReadQualifier) -> Option<&Value> {
    match qualifier {
        ReadQualifier::ObservedAt => values.observed_at().as_ref(),
        ReadQualifier::ExpiresAt => values.expires_at().as_ref(),
        ReadQualifier::UnitCode => values.unit_code().as_ref(),
    }
}

/// Resolves the `datasetId` `declared`, or `None` when it names the default instance.
///
/// A URI template that renders nothing names the default instance; its rendered text, `@none`
/// included, is the value, which the stage writing the instance judges as it judges a mapping format
/// v4 `datasetId`. A value that is no text inserted into the template, and text a section's filter
/// refuses, are recorded, and the instance is lost with its `datasetId`.
///
/// # Errors
/// Returns [`ResolutionError::Template`] when the template fails to render, and
/// [`ResolutionError::RecursionLimitExceeded`] past the guard depth.
fn resolve_dataset_id(ctx: &ResolutionContext, declared: Option<&DatasetIdDeclaration<Compiled>>) -> Result<Option<DatasetIdValue>> {
    let template = match declared {
        None | Some(DatasetIdDeclaration::DefaultInstance) => return Ok(None),
        Some(DatasetIdDeclaration::V4(declared)) => return Ok(resolve_qualifier(ctx, AttributeQualifier::DatasetId, declared)?.map(DatasetIdValue::Value)),
        Some(DatasetIdDeclaration::Uri(template)) => template,
    };
    let name = NameBuf::from(AttributeQualifier::DatasetId);
    // The instance a lost `datasetId` costs is the declaration the qualifiers are resolved beneath.
    let instance = || ctx.owners.map_or_else(|| ctx.path_of(&name), |owner| ctx.sited(owner.path()));
    let text = match ctx.resolver.resolve_uri_text(template, ctx.input) {
        Ok(None) => return Ok(None),
        Ok(Some(text)) => text,
        Err(UriFailure::Template(error)) => return Err(error.into()),
        Err(UriFailure::NotText { shape, .. }) => {
            ctx.dropped
                .unusable_values
                .record(instance(), ValueLoss::DatasetId, RequiredValue::UriText, &shape.to_string());
            return Ok(Some(DatasetIdValue::Lost));
        }
        Err(UriFailure::SectionRefused {
            refusal: ValueRefusal::UnusableValue { required, text },
            ..
        }) => {
            ctx.dropped.unusable_values.record(instance(), ValueLoss::DatasetId, required, &text);
            return Ok(Some(DatasetIdValue::Lost));
        }
        Err(UriFailure::SectionRefused {
            refusal: refusal @ (ValueRefusal::Geometry(_) | ValueRefusal::JsonPayload(_) | ValueRefusal::UnreadableTimestamp { .. }),
            ..
        }) => {
            bind_refusal::<()>(ctx, &name, Err(refusal), TimestampFiling::Value);
            return Ok(Some(DatasetIdValue::Lost));
        }
        Err(UriFailure::Invalid(invalid)) => invalid.text().to_owned(),
    };
    Ok(Some(DatasetIdValue::Value(Value::String(CompactString::from(text)))))
}

/// Resolves the qualifier `qualifier` as `declared`, or `None` when it carries nothing.
///
/// An `observedAt` that does not read as a date-time is the loss of the attribute or sub-attribute it
/// qualifies, named by its path; any other refusal is filed under the qualifier's own path, as a
/// sub-attribute's is.
fn resolve_qualifier(ctx: &ResolutionContext, qualifier: AttributeQualifier, declared: &QualifierDeclaration<Compiled>) -> Result<Option<Value>> {
    let child = ctx.child(ctx.input.record());
    if child.recursion_limit_exceeded() {
        return Err(ResolutionError::RecursionLimitExceeded { depth: child.depth });
    }
    let name = NameBuf::from(qualifier);
    let timestamps = match (qualifier, child.owners) {
        (AttributeQualifier::ObservedAt, Some(owner)) => TimestampFiling::ObservedAt(owner),
        (AttributeQualifier::ObservedAt, None) | (AttributeQualifier::DatasetId | AttributeQualifier::ExpiresAt | AttributeQualifier::UnitCode, _) => {
            TimestampFiling::Value
        }
    };
    let read = read_value(&child, &name, declared.value(), StructureRule::Text)?;
    let conversion = ValueConversion::Property(declared.reading(), GeometryPolicy::default());
    Ok(match convert(&child, &name, conversion, read, timestamps) {
        Some(AttributeContent::Value(value)) => Some(value),
        Some(AttributeContent::Json(_) | AttributeContent::Vocab(_) | AttributeContent::Language(_)) | None => None,
    })
}

#[cfg(test)]
mod tests {
    use crate::attribute::{
        earlier_instance::EarlierInstance,
        qualifier_resolution::resolve_qualifiers,
        resolution_error::{ResolutionError, Result},
        resolution_fixture::{Resolution, name},
    };
    use cassiopeia_ir::{
        attribute_metadata::AttributeMetadata,
        dataset_id_value::DatasetIdValue,
        qualifier_values::QualifierValues,
        sub_attribute::SubAttributes,
    };
    use cassiopeia_mapping::declaration_trail::{DeclarationTrail, Nesting};
    use cassiopeia_ngsi_ld::value::types::Value;
    use cassiopeia_unreadable_timestamps::timestamp_loss::TimestampLoss;
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};

    /// The value a resolved `datasetId` carries, when it carries one.
    fn dataset_value(dataset_id: &DatasetIdValue) -> Option<&Value> {
        match dataset_id {
            DatasetIdValue::Value(value) => Some(value),
            DatasetIdValue::Lost => None,
        }
    }

    /// An attribute whose four qualifiers each read a field of its own.
    const QUALIFIED: &str = r#"{
        source: "{{ v }}",
        properties: {
            datasetId: { source: "{{ ds }}" },
            observedAt: { source: "{{ t }}", transformation: "datetime" },
            expiresAt: { source: "{{ e }}", transformation: "datetime" },
            unitCode: { source: "{{ u }}" },
        },
    }"#;

    /// Two instances of one attribute, both reading the `observedAt` the attribute declares, and
    /// each its own `datasetId`.
    const SHARED_OBSERVED_AT: &str = r#"{
        transformation: "float",
        properties: { observedAt: { source: "{{ t }}", transformation: "datetime" } },
        instances: [
            { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:a" } } },
            { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:b" } } },
        ],
    }"#;

    /// What a qualifier carries, as JSON: `null` for none.
    fn carried(qualifier: Option<&Value>) -> JsonValue {
        serde_json::to_value(qualifier).unwrap()
    }

    /// Resolves the qualifiers of the instance `index` beneath the attribute `value`, as an
    /// attribute's metadata does, given the `earlier` instances.
    fn resolved_beneath_value(resolution: &Resolution, index: usize, earlier: &[EarlierInstance<'_>]) -> Result<QualifierValues> {
        let attribute = name("value");
        let owner = DeclarationTrail::below(&attribute, Nesting::SubAttribute, None);
        let base = resolution.context();

        resolve_qualifiers(&base.beneath(&owner), &resolution.declarations()[index], earlier)
    }

    /// Resolves the qualifiers of the attribute's first declaration beneath the attribute `value`.
    fn resolved(resolution: &Resolution) -> QualifierValues {
        resolved_beneath_value(resolution, 0, &[]).unwrap()
    }

    #[test]
    fn each_qualifier_resolves_into_its_own_typed_field() {
        let resolution = Resolution::new(
            QUALIFIED,
            json!({"v": 1, "ds": "urn:ngsi-ld:Dataset:a", "t": "2026-03-01T10:00:00Z", "e": "2026-03-02T10:00:00Z", "u": "CEL"}),
        );

        let qualifiers = resolved(&resolution);

        assert_eq!(
            carried(qualifiers.dataset_id().as_ref().and_then(dataset_value)),
            json!("urn:ngsi-ld:Dataset:a")
        );
        assert_eq!(carried(qualifiers.observed_at().as_ref()), json!("2026-03-01T10:00:00Z"));
        assert!(matches!(qualifiers.observed_at(), Some(Value::Temporal(_))));
        assert_eq!(carried(qualifiers.expires_at().as_ref()), json!("2026-03-02T10:00:00Z"));
        assert!(matches!(qualifiers.expires_at(), Some(Value::Temporal(_))));
        assert_eq!(carried(qualifiers.unit_code().as_ref()), json!("CEL"));
        assert!(resolution.dropped.timestamps.is_empty());
    }

    #[test]
    fn a_qualifier_the_declaration_does_not_declare_carries_nothing() {
        let resolution = Resolution::new(
            r#"{ source: "{{ v }}", properties: { unitCode: { source: "{{ u }}" } } }"#,
            json!({"v": 1, "u": "CEL"}),
        );

        let qualifiers = resolved(&resolution);

        assert_eq!(qualifiers.dataset_id(), &None);
        assert_eq!(qualifiers.observed_at(), &None);
        assert_eq!(qualifiers.expires_at(), &None);
        assert_eq!(carried(qualifiers.unit_code().as_ref()), json!("CEL"));
    }

    #[test]
    fn a_qualifier_over_a_field_the_record_lacks_carries_nothing() {
        let resolution = Resolution::new(QUALIFIED, json!({"v": 1}));

        let qualifiers = resolved(&resolution);

        assert!(qualifiers.is_empty(), "{qualifiers:?}");
        assert!(resolution.dropped.timestamps.is_empty());
    }

    #[test]
    fn a_unit_code_is_carried_by_a_property_alone() {
        let resolution = Resolution::new(
            r#"{ type: "GeoProperty", source: "{{ g }}", properties: { unitCode: { source: "{{ u }}" } } }"#,
            json!({"g": {"type": "Point", "coordinates": [1.0, 2.0]}, "u": "CEL"}),
        );

        assert_eq!(resolved(&resolution).unit_code(), &None);
    }

    #[test]
    fn an_unreadable_observed_at_is_the_loss_of_the_attribute_it_qualifies() {
        let resolution = Resolution::new(QUALIFIED, json!({"v": 1, "t": "soon", "u": "CEL"}));

        let qualifiers = resolved(&resolution);

        assert_eq!(qualifiers.observed_at(), &None);
        assert_eq!(carried(qualifiers.unit_code().as_ref()), json!("CEL"));
        assert_eq!(
            resolution.timestamp_losses(),
            [(TimestampLoss::ObservedAt, "value".to_owned(), "soon".to_owned(), 1)]
        );
    }

    #[test]
    fn an_unreadable_expires_at_is_filed_as_the_loss_of_an_attribute_value_named_by_the_qualifier_s_path() {
        let resolution = Resolution::new(QUALIFIED, json!({"v": 1, "e": "later"}));

        let qualifiers = resolved(&resolution);

        assert_eq!(qualifiers.expires_at(), &None);
        assert_eq!(
            resolution.timestamp_losses(),
            [(TimestampLoss::AttributeValue, "value.expiresAt".to_owned(), "later".to_owned(), 1)]
        );
    }

    #[test]
    fn an_unreadable_observed_at_beneath_no_attribute_is_filed_as_the_loss_of_its_own_value() {
        let resolution = Resolution::new(QUALIFIED, json!({"v": 1, "t": "soon"}));

        let qualifiers = resolve_qualifiers(&resolution.context(), resolution.declaration(), &[]).unwrap();

        assert_eq!(qualifiers.observed_at(), &None);
        assert_eq!(
            resolution.timestamp_losses(),
            [(TimestampLoss::AttributeValue, "observedAt".to_owned(), "soon".to_owned(), 1)]
        );
    }

    #[test]
    fn qualifiers_nested_past_the_guard_depth_fail_the_resolution() {
        let resolution = Resolution::new(QUALIFIED, json!({"v": 1, "u": "CEL"}));
        let attribute = name("value");
        let owner = DeclarationTrail::below(&attribute, Nesting::SubAttribute, None);
        let base = resolution.context();
        let mut ctx = base.beneath(&owner);
        ctx.depth = 50;

        assert!(matches!(
            resolve_qualifiers(&ctx, resolution.declaration(), &[]),
            Err(ResolutionError::RecursionLimitExceeded { depth: 51 })
        ));
    }

    #[test]
    fn a_qualifier_an_earlier_instance_declares_identically_takes_the_earlier_value_without_resolving_again() {
        let resolution = Resolution::new(SHARED_OBSERVED_AT, json!({"a": 1.0, "b": 2.0, "t": "2026-03-01T10:00:00Z"}));
        let declarations = resolution.declarations();
        let earlier_metadata = AttributeMetadata::new(
            QualifierValues::builder()
                .observed_at(Some(Value::String("taken from the earlier instance".into())))
                .build(),
            SubAttributes::default(),
        );
        let earlier = [EarlierInstance {
            declaration: &declarations[0],
            metadata: &earlier_metadata,
        }];

        let qualifiers = resolved_beneath_value(&resolution, 1, &earlier).unwrap();

        assert_eq!(carried(qualifiers.observed_at().as_ref()), json!("taken from the earlier instance"));
    }

    #[test]
    fn a_qualifier_an_earlier_instance_declares_identically_but_resolved_to_nothing_stays_absent() {
        let resolution = Resolution::new(SHARED_OBSERVED_AT, json!({"a": 1.0, "b": 2.0, "t": "2026-03-01T10:00:00Z"}));
        let declarations = resolution.declarations();
        let earlier_metadata = AttributeMetadata::default();
        let earlier = [EarlierInstance {
            declaration: &declarations[0],
            metadata: &earlier_metadata,
        }];

        let qualifiers = resolved_beneath_value(&resolution, 1, &earlier).unwrap();

        assert_eq!(qualifiers.observed_at(), &None);
    }

    #[test]
    fn a_qualifier_an_earlier_instance_declares_differently_resolves_on_its_own() {
        let resolution = Resolution::new(
            r#"{
                transformation: "float",
                instances: [
                    { source: "{{ a }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:a" }, observedAt: { source: "{{ ta }}", transformation: "datetime" } } },
                    { source: "{{ b }}", properties: { datasetId: { source: "urn:ngsi-ld:Dataset:b" }, observedAt: { source: "{{ tb }}", transformation: "datetime" } } },
                ],
            }"#,
            json!({"a": 1.0, "b": 2.0, "ta": "2026-03-01T10:00:00Z", "tb": "2026-03-01T12:00:00Z"}),
        );
        let declarations = resolution.declarations();
        let earlier_metadata = AttributeMetadata::new(resolved_beneath_value(&resolution, 0, &[]).unwrap(), SubAttributes::default());
        let earlier = [EarlierInstance {
            declaration: &declarations[0],
            metadata: &earlier_metadata,
        }];

        let qualifiers = resolved_beneath_value(&resolution, 1, &earlier).unwrap();

        assert_eq!(
            carried(qualifiers.dataset_id().as_ref().and_then(dataset_value)),
            json!("urn:ngsi-ld:Dataset:b")
        );
        assert_eq!(carried(qualifiers.observed_at().as_ref()), json!("2026-03-01T12:00:00Z"));
    }

    #[test]
    fn an_unreadable_observed_at_two_instances_share_is_recorded_once() {
        let resolution = Resolution::new(SHARED_OBSERVED_AT, json!({"a": 1.0, "b": 2.0, "t": "soon"}));
        let declarations = resolution.declarations();
        let first = resolved_beneath_value(&resolution, 0, &[]).unwrap();
        let first_metadata = AttributeMetadata::new(first, SubAttributes::default());
        let earlier = [EarlierInstance {
            declaration: &declarations[0],
            metadata: &first_metadata,
        }];

        let second = resolved_beneath_value(&resolution, 1, &earlier).unwrap();

        assert_eq!(second.observed_at(), &None);
        assert_eq!(carried(second.dataset_id().as_ref().and_then(dataset_value)), json!("urn:ngsi-ld:Dataset:b"));
        assert_eq!(
            resolution.timestamp_losses(),
            [(TimestampLoss::ObservedAt, "value".to_owned(), "soon".to_owned(), 1)]
        );
    }

    #[test]
    fn an_unreadable_observed_at_two_instances_share_is_recorded_per_instance_when_none_is_earlier() {
        let resolution = Resolution::new(SHARED_OBSERVED_AT, json!({"a": 1.0, "b": 2.0, "t": "soon"}));

        resolved_beneath_value(&resolution, 0, &[]).unwrap();
        resolved_beneath_value(&resolution, 1, &[]).unwrap();

        assert_eq!(
            resolution.timestamp_losses(),
            [(TimestampLoss::ObservedAt, "value".to_owned(), "soon".to_owned(), 2)]
        );
    }
}
