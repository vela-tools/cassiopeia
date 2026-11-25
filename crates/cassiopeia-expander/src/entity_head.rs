use crate::{error::ExpanderError, expansion_losses::ExpansionLosses, expiry_resolution::resolve_expiry, scope_resolution::resolve_scope};
use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    template::{resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::entity::{ngsi_ld_uri::NgsiLdUri, scope::NgsiLdScope};
use chrono::{DateTime, Utc};

/// What one entity of a record is written under: its id, and the scope and `expiresAt` the record
/// resolves for it. An entity without all three is not written.
#[derive(Debug)]
pub(crate) struct EntityHead {
    /// The entity's id.
    pub(crate) id: NgsiLdUri,
    /// The entity's scope, or `None` when no scope resolves for the record.
    pub(crate) scope: Option<NgsiLdScope>,
    /// The entity's `expiresAt`, or `None` when the record declares none or it reads as no instant.
    pub(crate) expires_at: Option<DateTime<Utc>>,
}

/// What the entity `template` produces as `id` is written under for the record `input` reads, or
/// why it cannot be written: a scope, then an `expiresAt`, that fails to resolve.
///
/// # Errors
/// Returns [`ExpanderError::Scope`] or [`ExpanderError::Expiry`].
pub(crate) fn entity_head(
    resolver: &TemplateResolver,
    template: &CompiledEntityTemplate,
    id: NgsiLdUri,
    input: TemplateInput<'_>,
    losses: &ExpansionLosses,
) -> Result<EntityHead, ExpanderError> {
    let scope = resolve_scope(resolver, template.scope().as_ref(), input)?;
    let expires_at = resolve_expiry(resolver, template, &id, input, &losses.expiries)?;
    Ok(EntityHead { id, scope, expires_at })
}

#[cfg(test)]
mod tests {
    use crate::{
        entity_head::{EntityHead, entity_head},
        error::ExpanderError,
        expander_fixture::compiled_with_resolver,
        expansion_losses::ExpansionLosses,
    };
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_mapping::template::{run_variables::RunVariables, template_input::TemplateInput};
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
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

    /// The id every test entity is written under.
    fn sensor_id() -> NgsiLdUri {
        "urn:ngsi-ld:Sensor:S-1".parse().unwrap()
    }

    /// What the entity of the mapping format v4 `document` is written under for one record, with
    /// the losses recorded meeting it.
    fn head_of(document: &str, data: &Value) -> (Result<EntityHead, ExpanderError>, ExpansionLosses) {
        let (mapping, resolver) = compiled_with_resolver(document);
        let losses = ExpansionLosses::new();

        let head = entity_head(
            &resolver,
            &mapping.entities()[0],
            sensor_id(),
            TemplateInput::new(data, &RunVariables::none()),
            &losses,
        );
        (head, losses)
    }

    #[test]
    fn the_head_holds_the_urn_and_the_scope_and_expires_at_the_record_resolves() {
        let (head, losses) = head_of(
            &sensor(r#"scope: "/{{ country }}", expiresAt: "{{ until }}","#),
            &json!({"id": 1, "country": "Slovenia", "until": "2026-10-25T13:00:00Z"}),
        );

        let head = head.unwrap();
        assert_eq!(head.id, sensor_id());
        assert_eq!(serde_json::to_value(head.scope.unwrap()).unwrap(), json!("/Slovenia"));
        assert_eq!(head.expires_at, Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
        assert!(losses.expiries.is_empty());
    }

    #[test]
    fn a_mapping_declaring_neither_gives_a_head_with_neither() {
        let (head, losses) = head_of(&sensor(""), &json!({"id": 1}));

        let head = head.unwrap();
        assert_eq!(head.id, sensor_id());
        assert!(head.scope.is_none());
        assert_eq!(head.expires_at, None);
        assert!(losses.expiries.is_empty());
    }

    #[test]
    fn a_scope_and_an_expires_at_over_fields_the_record_lacks_give_a_head_with_neither() {
        let (head, losses) = head_of(&sensor(r#"scope: "/{{ country }}", expiresAt: "{{ until }}","#), &json!({"id": 1}));

        let head = head.unwrap();
        assert!(head.scope.is_none());
        assert_eq!(head.expires_at, None);
        assert!(losses.expiries.is_empty());
    }

    #[test]
    fn a_scope_error_is_returned_before_an_expiry_error() {
        let (head, losses) = head_of(
            &sensor(r#"scope: "{{ flag }}", expiresAt: "{{ until + 1 }}","#),
            &json!({"id": 1, "flag": true}),
        );

        assert!(matches!(head, Err(ExpanderError::Scope(_))), "{head:?}");
        assert!(losses.expiries.is_empty());
    }

    #[test]
    fn an_expiry_template_that_fails_to_render_is_an_expiry_error_beside_a_scope_that_resolved() {
        let (head, losses) = head_of(&sensor(r#"scope: "/Slovenia", expiresAt: "{{ until + 1 }}","#), &json!({"id": 1}));

        assert!(matches!(head, Err(ExpanderError::Expiry(_))), "{head:?}");
        assert!(losses.expiries.is_empty());
    }

    #[test]
    fn an_unreadable_expiry_is_recorded_in_the_losses_and_leaves_the_head_without_one() {
        let (head, losses) = head_of(
            &sensor(r#"scope: "/Slovenia", expiresAt: "{{ until }}","#),
            &json!({"id": 1, "until": "the day after tomorrow"}),
        );

        let head = head.unwrap();
        assert_eq!(serde_json::to_value(head.scope.unwrap()).unwrap(), json!("/Slovenia"));
        assert_eq!(head.expires_at, None);
        let entries = BatchSink::from(losses.expiries).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0.to_string(), "Sensor");
        assert_eq!(entries[0].1.exemplar, sensor_id());
        assert_eq!(entries[0].1.unreadable.example.as_ref(), "the day after tomorrow");
    }
}
