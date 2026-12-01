use crate::{
    error::ExpanderError,
    expiry_resolution::{ResolvedExpiry, resolve_expiry},
    scope_resolution::resolve_scope,
};
use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    template::{resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::entity::scope::NgsiLdScope;

/// What one entity of a record is written under beside its id: the scope and `expiresAt` the record
/// resolves for it. An entity whose head fails to resolve is not written.
#[derive(Debug)]
pub(crate) struct EntityHead {
    /// The entity's scope, or `None` when no scope resolves for the record.
    pub(crate) scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt` as the record resolves it, whose loss, when it reads as no instant,
    /// is recorded once the entity is known to be written.
    pub(crate) expiry: ResolvedExpiry,
}

/// What the entity `template` produces is written under for the record `input` reads, or why it
/// cannot be written: a scope, then an `expiresAt`, that fails to resolve.
///
/// Resolving a head records nothing, so a head resolved again against other identifiers costs no
/// second report.
///
/// # Errors
/// Returns [`ExpanderError::Scope`] or [`ExpanderError::Expiry`].
pub(crate) fn entity_head(resolver: &TemplateResolver, template: &CompiledEntityTemplate, input: TemplateInput<'_>) -> Result<EntityHead, ExpanderError> {
    let scope = resolve_scope(resolver, template.scope().as_ref(), input)?;
    let expiry = resolve_expiry(resolver, template, input)?;
    Ok(EntityHead { scope, expiry })
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_head::{EntityHead, entity_head},
        error::ExpanderError,
        expander_fixture::compiled_with_resolver,
        expiry_resolution::ResolvedExpiry,
    };
    use cassiopeia_mapping::template::{input_reading::InputReading, template_input::TemplateInput};
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// A `Sensor` mapping document with `head`, the `scope` and `expiresAt` members it declares,
    /// spliced in beside its identity.
    fn sensor(head: &str) -> String {
        format!(
            r#"{{
                version: "v4",
                dataModel: "Sensor",
                identity: {{ entityName: "S-{{{{ id }}}}" }},
                {head}
                attributes: {{ temperature: {{ source: "{{{{ temperature }}}}" }} }},
            }}"#
        )
    }

    /// What the entity of the mapping format v4 `document` is written under for one record.
    fn head_of(document: &str, data: &Value) -> Result<EntityHead, ExpanderError> {
        let (mapping, resolver) = compiled_with_resolver(document);

        entity_head(&resolver, &mapping.entities()[0], TemplateInput::new(data, &InputReading::none()))
    }

    #[test]
    fn the_head_holds_the_scope_and_expires_at_the_record_resolves() {
        let head = head_of(
            &sensor(r#"scope: "/{{ country }}", expiresAt: "{{ until }}","#),
            &json!({"id": 1, "country": "Slovenia", "until": "2026-10-25T13:00:00Z"}),
        )
        .unwrap();

        assert_eq!(serde_json::to_value(head.scope.unwrap()).unwrap(), json!("/Slovenia"));
        assert_eq!(head.expiry, ResolvedExpiry::Instant(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
    }

    #[test]
    fn a_mapping_declaring_neither_gives_a_head_with_neither() {
        let head = head_of(&sensor(""), &json!({"id": 1})).unwrap();

        assert!(head.scope.is_none());
        assert_eq!(head.expiry, ResolvedExpiry::Absent);
    }

    #[test]
    fn a_scope_and_an_expires_at_over_fields_the_record_lacks_give_a_head_with_neither() {
        let head = head_of(&sensor(r#"scope: "/{{ country }}", expiresAt: "{{ until }}","#), &json!({"id": 1})).unwrap();

        assert!(head.scope.is_none());
        assert_eq!(head.expiry, ResolvedExpiry::Absent);
    }

    #[test]
    fn a_scope_error_is_returned_before_an_expiry_error() {
        let head = head_of(
            &sensor(r#"scope: "{{ flag }}", expiresAt: "{{ until + 1 }}","#),
            &json!({"id": 1, "flag": true}),
        );

        assert!(matches!(head, Err(ExpanderError::Scope(_))), "{head:?}");
    }

    #[test]
    fn an_expiry_template_that_fails_to_render_is_an_expiry_error_beside_a_scope_that_resolved() {
        let head = head_of(&sensor(r#"scope: "/Slovenia", expiresAt: "{{ until + 1 }}","#), &json!({"id": 1}));

        assert!(matches!(head, Err(ExpanderError::Expiry(_))), "{head:?}");
    }

    #[test]
    fn an_unreadable_expiry_leaves_the_head_without_an_instant_and_keeps_its_text_for_the_report() {
        let head = head_of(
            &sensor(r#"scope: "/Slovenia", expiresAt: "{{ until }}","#),
            &json!({"id": 1, "until": "the day after tomorrow"}),
        )
        .unwrap();

        assert_eq!(serde_json::to_value(head.scope.unwrap()).unwrap(), json!("/Slovenia"));
        assert_eq!(head.expiry, ResolvedExpiry::Unreadable("the day after tomorrow".into()));
        assert_eq!(head.expiry.instant(), None);
    }
}
