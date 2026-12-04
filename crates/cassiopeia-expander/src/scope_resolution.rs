use crate::scope_error::ScopeError;
use cassiopeia_mapping::{
    compiled::compiled_scope::{CompiledScope, CompiledScopeTemplate},
    template::{CompiledTemplate, TemplatePart, resolver::TemplateResolver, template_input::TemplateInput, template_origin::TemplateOrigin},
};
use cassiopeia_ngsi_ld::{
    entity::scope::{NgsiLdScope, ScopeBuf},
    value::omitted_nulls::OmittedNulls,
};
use cassiopeia_uri_template::non_text_shape::NonTextShape;
use serde_json::Value;

/// Resolves the scope, or scopes, of an entity from its template's `scope` declaration.
///
/// A scope template that resolves to null or an empty string contributes no scope, and one that
/// resolves to a list contributes one scope per item. A declaration that yields nothing at all
/// resolves to `None` rather than an empty list, and one whose templates or items resolve to the same
/// scope yields it once.
///
/// # Errors
///
/// Returns [`ScopeError::Template`] when a scope template fails to resolve, another [`ScopeError`]
/// when one reads or resolves to a value that is not text (see [`ScopeError::FieldNotText`],
/// [`ScopeError::ValueNotText`] and [`ScopeError::ItemNotText`]), and [`ScopeError::Invalid`] when
/// its resolved text cannot be the scope of a written entity: text that is not a legal NGSI-LD scope,
/// or the NGSI-LD Null.
pub(crate) fn resolve_scope(resolver: &TemplateResolver, scope: Option<&CompiledScope>, input: TemplateInput<'_>) -> Result<Option<NgsiLdScope>, ScopeError> {
    let Some(scope) = scope else {
        return Ok(None);
    };
    let mut scopes = Vec::with_capacity(scope.templates().len());
    for template in scope.templates() {
        collect_scopes(resolver, template, input, &mut scopes)?;
    }

    Ok(NgsiLdScope::from_scopes(scopes))
}

/// Resolves one scope template and appends the scopes it contributes to `scopes`, treating an absent
/// field anywhere in the template, or an empty result, as "no scope".
///
/// A scope path is only meaningful whole: `/{{ country }}/{{ city }}` over a record with no city
/// must contribute no scope rather than `/Slovenia/null`, which is a legal but wrong scope. For the
/// same reason a value that is not text is never written as its JSON rendering: a scope is a string
/// of levels (ETSI GS CIM 009 v1.9.1 clause 4.18), and `true` or `/Sensors/true` would be legal but
/// meaningless. Only a number printed into a longer scope, as in `/Floor{{ floor }}`, is part of a
/// level the source meant. A list resolved whole is the one value that is not text and still names
/// scopes: an entity may belong to several (clause 4.18), so each item is a scope of its own.
fn collect_scopes(
    resolver: &TemplateResolver,
    template: &CompiledScopeTemplate,
    input: TemplateInput<'_>,
    scopes: &mut Vec<ScopeBuf>,
) -> Result<(), ScopeError> {
    match template.compiled() {
        CompiledTemplate::Composite { parts, origin } => refuse_non_text_parts(template, parts, origin, input)?,
        CompiledTemplate::Static(_) | CompiledTemplate::Simple { .. } | CompiledTemplate::Expression(_) | CompiledTemplate::Complex(_) => {}
    }

    match resolver.resolve_complete(template.compiled(), input)? {
        Some(Value::String(text)) => push_scope(template, text, scopes),
        Some(Value::Array(items)) => items
            .into_iter()
            .zip(1..)
            .try_for_each(|(item, position)| collect_item_scope(template, item, position, scopes)),
        Some(other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_))) => {
            NonTextShape::of(&other).map_or(Ok(()), |shape| Err(non_text_scope(template, shape)))
        }
        None => Ok(()),
    }
}

/// Appends the scope one item of a list-valued scope template names, at `position` counted from 1. A
/// null or empty item names no scope, as a null or empty field does.
fn collect_item_scope(template: &CompiledScopeTemplate, item: Value, position: usize, scopes: &mut Vec<ScopeBuf>) -> Result<(), ScopeError> {
    match item {
        Value::String(text) => push_scope(template, text, scopes),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => NonTextShape::of(&other).map_or(Ok(()), |shape| {
            Err(ScopeError::ItemNotText {
                // The error outlives the record and the mapping the template is borrowed from.
                origin: Box::new(template.origin().clone()),
                position,
                shape,
            })
        }),
    }
}

/// Validates text the scope template `template` resolved and appends it to `scopes`; empty text
/// names no scope.
fn push_scope(template: &CompiledScopeTemplate, text: String, scopes: &mut Vec<ScopeBuf>) -> Result<(), ScopeError> {
    if !text.is_empty() {
        scopes.push(parse_scope(template, text)?);
    }
    Ok(())
}

/// Refuses a concatenated scope template whose plain reference gives a boolean, an array or an
/// object, none of which prints as a level the source meant.
///
/// A plain reference whose filter fails over its value fails the template written as `origin`.
/// A scope holds no null, so the nulls a reading filter leaves out are not counted.
fn refuse_non_text_parts(
    template: &CompiledScopeTemplate,
    parts: &[TemplatePart],
    origin: &TemplateOrigin,
    input: TemplateInput<'_>,
) -> Result<(), ScopeError> {
    parts.iter().try_for_each(|part| match part {
        TemplatePart::Static(_) => Ok(()),
        TemplatePart::Dynamic(field) => match field
            .value(input, &mut OmittedNulls::default())
            .map_err(|failure| origin.filter_failed(failure))?
            .as_deref()
            .and_then(NonTextShape::of)
        {
            None | Some(NonTextShape::Number) => Ok(()),
            Some(shape @ (NonTextShape::Boolean | NonTextShape::Array | NonTextShape::Object)) => Err(ScopeError::FieldNotText {
                // The error outlives the record and the mapping the template is borrowed from.
                origin: Box::new(template.origin().clone()),
                field: field.clone(),
                shape,
            }),
        },
    })
}

/// The error for a scope template that resolved to a value of `shape` rather than text, naming the
/// plain reference when the template is one.
fn non_text_scope(template: &CompiledScopeTemplate, shape: NonTextShape) -> ScopeError {
    // The error outlives the record and the mapping the template is borrowed from.
    let origin = Box::new(template.origin().clone());
    match template.compiled() {
        CompiledTemplate::Simple { reference: field, .. } => ScopeError::FieldNotText {
            origin,
            // The error owns what it names, since it outlives the mapping it is met on.
            field: field.clone(),
            shape,
        },
        CompiledTemplate::Static(_) | CompiledTemplate::Composite { .. } | CompiledTemplate::Expression(_) | CompiledTemplate::Complex(_) => {
            ScopeError::ValueNotText { origin, shape }
        }
    }
}

/// Validates text the scope template `template` resolved into the scope of the entity being
/// written.
fn parse_scope(template: &CompiledScopeTemplate, text: String) -> Result<ScopeBuf, ScopeError> {
    match ScopeBuf::for_written_entity(&text) {
        Ok(scope) => Ok(scope),
        Err(source) => Err(ScopeError::Invalid {
            // The error outlives the record and the mapping the template is borrowed from.
            origin: Box::new(template.origin().clone()),
            rejected: text.into_boxed_str(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use crate::{expander_fixture::compiled_with_resolver, scope_error::ScopeError, scope_resolution::resolve_scope};
    use cassiopeia_mapping::template::{input_reading::InputReading, template_input::TemplateInput};
    use cassiopeia_ngsi_ld::entity::error::NgsiLdError;
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// The scope of the entity the mapping format v4 `document` declares, for one record, as its wire
    /// form.
    fn resolved_scope(document: &str, data: &Value) -> Result<Option<Value>, ScopeError> {
        let (mapping, resolver) = compiled_with_resolver(document);

        resolve_scope(
            &resolver,
            mapping.entities()[0].scope().as_ref(),
            TemplateInput::new(data, &InputReading::none()),
        )
        .map(|scope| scope.map(|scope| serde_json::to_value(scope).unwrap()))
    }

    /// The scope of a `Thing` whose mapping declares `scope`, for one record, as its wire form.
    fn thing_scope(scope: &str, data: &Value) -> Result<Option<Value>, ScopeError> {
        resolved_scope(
            &format!(r#"{{ version: "v4", dataModel: "Thing", identity: {{ entityName: "{{{{ id }}}}" }}, scope: {scope}, attributes: {{}} }}"#),
            data,
        )
    }

    fn is_null_scope_rejection(result: &Result<Option<Value>, ScopeError>) -> bool {
        matches!(
            result,
            Err(ScopeError::Invalid { rejected, source: NgsiLdError::NullScope, .. }) if &**rejected == "urn:ngsi-ld:null"
        )
    }

    #[test]
    fn a_list_of_mapping_scopes_resolves_per_record_into_the_fragment_scope() {
        let result = thing_scope(
            r#"["/{{ country }}", "/{{ country }}/{{ city }}"]"#,
            &json!({"id": 1, "country": "Slovenia", "city": "Ljubljana"}),
        );

        assert_eq!(result.unwrap(), Some(json!(["/Slovenia", "/Slovenia/Ljubljana"])));
    }

    #[test]
    fn scope_templates_resolving_to_the_same_scope_yield_it_once() {
        let result = thing_scope(r#"["/{{ city }}", "/{{ town }}"]"#, &json!({"id": 1, "city": "Ljubljana", "town": "Ljubljana"}));

        assert_eq!(result.unwrap(), Some(json!("/Ljubljana")));
    }

    #[test]
    fn a_scope_template_with_a_missing_field_contributes_no_scope() {
        let result = thing_scope(r#"["/{{ country }}", "/{{ country }}/{{ city }}"]"#, &json!({"id": 1, "country": "Slovenia"}));

        assert_eq!(result.unwrap(), Some(json!("/Slovenia")));
    }

    #[test]
    fn a_single_scope_template_over_a_missing_field_leaves_the_fragment_unscoped() {
        let result = thing_scope(r#""/{{ city }}""#, &json!({"id": 1}));

        assert_eq!(result.unwrap(), None);
    }

    #[test]
    fn a_mapping_without_a_scope_produces_an_unscoped_fragment() {
        let result = resolved_scope(
            r#"{ version: "v4", dataModel: "Thing", identity: { entityName: "{{ id }}" }, attributes: {} }"#,
            &json!({"id": 1}),
        );

        assert_eq!(result.unwrap(), None);
    }

    #[test]
    fn a_scope_resolving_to_the_ngsi_ld_null_is_rejected() {
        let result = thing_scope(r#""{{ s }}""#, &json!({"id": "B", "s": "urn:ngsi-ld:null"}));

        assert!(is_null_scope_rejection(&result), "{result:?}");
    }

    #[test]
    fn one_scope_of_a_list_resolving_to_the_ngsi_ld_null_rejects_the_whole_scope() {
        let result = thing_scope(r#"["/Madrid", "{{ s }}"]"#, &json!({"id": "B", "s": "urn:ngsi-ld:null"}));

        assert!(is_null_scope_rejection(&result), "{result:?}");
    }

    #[test]
    fn a_scope_resolving_to_a_legal_scope_is_generated() {
        let result = thing_scope(r#""{{ s }}""#, &json!({"id": "A", "s": "/Madrid"}));

        assert_eq!(result.unwrap(), Some(json!("/Madrid")));
    }

    #[test]
    fn a_scope_resolving_to_a_malformed_scope_is_rejected_as_illegal() {
        let result = thing_scope(r#""{{ s }}""#, &json!({"id": "A", "s": "/Madrid Centro"}));

        assert!(
            matches!(
                &result,
                Err(ScopeError::Invalid {
                    source: NgsiLdError::InvalidScope { .. },
                    ..
                })
            ),
            "{result:?}"
        );
    }

    /// Whether `result` refuses the scope template `template` for reading `field` as `shape`.
    fn is_field_not_text(result: &Result<Option<Value>, ScopeError>, template: &str, field: &str, shape: NonTextShape) -> bool {
        matches!(
            result,
            Err(ScopeError::FieldNotText { origin, field: read, shape: held })
                if origin.source.as_str() == template && read.to_string() == field && *held == shape
        )
    }

    #[test]
    fn a_scope_reading_a_boolean_field_whole_is_refused_naming_the_field_and_its_type() {
        let result = thing_scope(r#""{{ indoor }}""#, &json!({"id": "A", "indoor": true}));

        assert!(is_field_not_text(&result, "{{ indoor }}", "indoor", NonTextShape::Boolean), "{result:?}");
        assert_eq!(
            result.unwrap_err().to_string(),
            "The scope template `{{ indoor }}` reads `indoor`, which holds a boolean, not a scope"
        );
    }

    #[test]
    fn a_scope_printing_a_boolean_field_into_a_level_is_refused() {
        let result = thing_scope(r#""/Sensors/{{ indoor }}""#, &json!({"id": "B", "indoor": false}));

        assert!(
            is_field_not_text(&result, "/Sensors/{{ indoor }}", "indoor", NonTextShape::Boolean),
            "{result:?}"
        );
    }

    #[test]
    fn a_scope_list_with_a_template_reading_a_boolean_field_is_refused() {
        let result = thing_scope(r#"["/Madrid", "/Sensors/{{ indoor }}"]"#, &json!({"id": "A", "indoor": true}));

        assert!(
            is_field_not_text(&result, "/Sensors/{{ indoor }}", "indoor", NonTextShape::Boolean),
            "{result:?}"
        );
    }

    #[test]
    fn a_scope_reading_a_number_or_an_object_whole_is_refused_naming_its_type() {
        for (value, shape) in [(json!(3), NonTextShape::Number), (json!({"city": "Madrid"}), NonTextShape::Object)] {
            let result = thing_scope(r#""{{ zone }}""#, &json!({"id": "A", "zone": value}));

            assert!(is_field_not_text(&result, "{{ zone }}", "zone", shape), "{value}: {result:?}");
        }
    }

    #[test]
    fn a_scope_printing_an_array_or_an_object_into_a_level_is_refused() {
        for (value, shape) in [(json!(["Madrid"]), NonTextShape::Array), (json!({"city": "Madrid"}), NonTextShape::Object)] {
            let result = thing_scope(r#""/Zone/{{ zone }}""#, &json!({"id": "A", "zone": value}));

            assert!(is_field_not_text(&result, "/Zone/{{ zone }}", "zone", shape), "{value}: {result:?}");
        }
    }

    #[test]
    fn a_scope_printing_a_number_into_a_level_is_generated() {
        let result = thing_scope(r#""/Floor{{ floor }}""#, &json!({"id": "A", "floor": 3}));

        assert_eq!(result.unwrap(), Some(json!("/Floor3")));
    }

    #[test]
    fn a_scope_expression_resolving_to_a_number_is_refused_naming_its_type() {
        let result = thing_scope(r#""{{ floor + 1 }}""#, &json!({"id": "A", "floor": 3}));

        assert!(
            matches!(&result, Err(ScopeError::ValueNotText { origin, shape: NonTextShape::Number }) if origin.source.as_str() == "{{ floor + 1 }}"),
            "{result:?}"
        );
        assert_eq!(
            result.unwrap_err().to_string(),
            "The scope template `{{ floor + 1 }}` resolves to a number, not a scope"
        );
    }

    #[test]
    fn a_scope_over_a_null_or_missing_field_still_gives_no_scope() {
        for record in [json!({"id": "A", "indoor": null}), json!({"id": "A"})] {
            for scope in [r#""{{ indoor }}""#, r#""/Sensors/{{ indoor }}""#] {
                let result = thing_scope(scope, &record);

                assert_eq!(result.unwrap(), None, "{scope} over {record}");
            }
        }
    }

    #[test]
    fn a_scope_reading_a_list_field_whole_gives_one_scope_per_item() {
        let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": ["/Ljubljana", "/Ljubljana/Center"]}));

        assert_eq!(result.unwrap(), Some(json!(["/Ljubljana", "/Ljubljana/Center"])));
    }

    #[test]
    fn a_scope_reading_a_one_item_list_field_gives_a_single_scope() {
        let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": ["/Ljubljana"]}));

        assert_eq!(result.unwrap(), Some(json!("/Ljubljana")));
    }

    #[test]
    fn a_list_field_in_a_scope_list_joins_the_other_scopes_without_duplicates() {
        let result = thing_scope(
            r#"["/Ljubljana", "{{ areas }}"]"#,
            &json!({"id": "A", "areas": ["/Ljubljana/Center", "/Ljubljana"]}),
        );

        assert_eq!(result.unwrap(), Some(json!(["/Ljubljana", "/Ljubljana/Center"])));
    }

    #[test]
    fn a_scope_reading_a_list_with_no_scope_items_gives_no_scope() {
        for areas in [json!([]), json!([null, ""])] {
            let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": areas}));

            assert_eq!(result.unwrap(), None, "{areas}");
        }
    }

    #[test]
    fn a_scope_expression_resolving_to_a_list_gives_one_scope_per_item() {
        let result = thing_scope(r#""{{ areas | reverse }}""#, &json!({"id": "A", "areas": ["/Ljubljana", "/Maribor"]}));

        assert_eq!(result.unwrap(), Some(json!(["/Ljubljana", "/Maribor"])));
    }

    #[test]
    fn a_list_item_that_is_not_text_is_refused_naming_its_position_and_type() {
        for (item, shape) in [
            (json!(3), NonTextShape::Number),
            (json!(true), NonTextShape::Boolean),
            (json!(["/Maribor"]), NonTextShape::Array),
            (json!({"city": "Maribor"}), NonTextShape::Object),
        ] {
            let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": ["/Ljubljana", item]}));

            assert!(
                matches!(
                    &result,
                    Err(ScopeError::ItemNotText { origin, position: 2, shape: held }) if origin.source.as_str() == "{{ areas }}" && *held == shape
                ),
                "{item}: {result:?}"
            );
        }
    }

    #[test]
    fn a_list_item_that_is_not_text_is_named_by_itself_in_the_message() {
        let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": ["/Ljubljana", 3]}));

        assert_eq!(
            result.unwrap_err().to_string(),
            "The scope template `{{ areas }}` gives a list whose item 2 holds a number, not a scope"
        );
    }

    #[test]
    fn a_list_item_that_is_not_a_legal_scope_is_rejected_quoting_the_item_alone() {
        let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": ["/Ljubljana", "/Novo mesto"]}));

        assert!(
            matches!(
                &result,
                Err(ScopeError::Invalid { rejected, source: NgsiLdError::InvalidScope { .. }, .. }) if &**rejected == "/Novo mesto"
            ),
            "{result:?}"
        );
    }

    #[test]
    fn a_list_item_resolving_to_the_ngsi_ld_null_is_rejected() {
        let result = thing_scope(r#""{{ areas }}""#, &json!({"id": "A", "areas": ["/Ljubljana", "urn:ngsi-ld:null"]}));

        assert!(is_null_scope_rejection(&result), "{result:?}");
    }
}
