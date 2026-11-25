use cassiopeia_mapping::{
    compiled::compiled_entity_template::CompiledEntityTemplate,
    template::{error::TemplateError, resolver::TemplateResolver, template_input::TemplateInput},
};
use cassiopeia_ngsi_ld::{
    entity::ngsi_ld_uri::NgsiLdUri,
    value::{omitted_nulls::OmittedNulls, types::Value as NgsiValue},
};
use cassiopeia_unreadable_timestamps::unreadable_expiries::UnreadableExpiries;
use chrono::{DateTime, Utc};

/// Resolves the entity `expiresAt` for one record from its entity template's `expiresAt`
/// declaration.
///
/// A template without the declaration yields `None`, as does a template whose plain path reads a
/// missing or empty field: a record that carries no expiry contributes none, exactly as it
/// contributes no scope. Resolved text is read in the same spellings as attribute date-times,
/// and a number as a Unix epoch. Text that reads as no instant costs the record its expiry but
/// not the record itself; the loss is recorded in `unreadable` under the entity type `declared`
/// produces, with `entity` as its exemplar, in parity with an attribute qualifier that would not
/// read (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
///
/// # Errors
///
/// Returns [`TemplateError`] when the template fails to resolve.
pub(crate) fn resolve_expiry(
    resolver: &TemplateResolver,
    declared: &CompiledEntityTemplate,
    entity: &NgsiLdUri,
    input: TemplateInput<'_>,
    unreadable: &UnreadableExpiries,
) -> Result<Option<DateTime<Utc>>, TemplateError> {
    let Some(expires_at) = declared.expires_at() else {
        return Ok(None);
    };
    let Some(rendered) = resolver.resolve_complete(expires_at, input)? else {
        return Ok(None);
    };

    // The value is only read for an instant and never written, so a null nested in it is no loss
    // to report.
    let Some(value) = NgsiValue::from_json(rendered, &mut OmittedNulls::default()) else {
        return Ok(None);
    };
    let instant = value.try_parse_datetime();
    if instant.is_none()
        && let Some(text) = value.reported_text()
    {
        unreadable.record(declared.entity_type(), entity, text.as_ref());
    }

    Ok(instant)
}

#[cfg(test)]
mod tests {
    use crate::{expander_fixture::compiled_with_resolver, expiry_resolution::resolve_expiry};
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_mapping::template::{error::TemplateError, run_variables::RunVariables, template_input::TemplateInput};
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use cassiopeia_unreadable_timestamps::unreadable_expiries::UnreadableExpiries;
    use chrono::{DateTime, TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// What the `expiresAt` of the mapping format v4 `document`'s entity resolves to for one record,
    /// and the expiries it could not read, as the entity type and the text of each.
    fn resolved_expiry(document: &str, data: &Value) -> (Result<Option<DateTime<Utc>>, TemplateError>, UnreadableExpiries) {
        let (mapping, resolver) = compiled_with_resolver(document);
        let unreadable = UnreadableExpiries::new();
        let entity: NgsiLdUri = "urn:ngsi-ld:Sensor:S-1".parse().unwrap();

        let expiry = resolve_expiry(
            &resolver,
            &mapping.entities()[0],
            &entity,
            TemplateInput::new(data, &RunVariables::none()),
            &unreadable,
        );
        (expiry, unreadable)
    }

    /// A `Sensor` mapping document with `expires_at`, which is empty or an `expiresAt` member, spliced in
    /// beside its identity.
    fn sensor(expires_at: &str) -> String {
        format!(
            r#"{{
                version: "v4",
                dataModel: "Sensor",
                identity: {{ entityName: "S-{{{{ id }}}}" }},
                {expires_at}
                attributes: {{ temperature: {{ source: "{{{{ temperature }}}}" }} }},
            }}"#
        )
    }

    #[test]
    fn an_expires_at_resolves_per_record_from_a_record_field() {
        let (expiry, unreadable) = resolved_expiry(
            &sensor(r#"expiresAt: "{{ until }}","#),
            &json!({"id": 1, "temperature": 21.5, "until": "2026-10-25T13:00:00Z"}),
        );

        assert_eq!(expiry.unwrap(), Some(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
        assert!(unreadable.is_empty());
    }

    #[test]
    fn a_numeric_expires_at_reads_as_an_epoch() {
        let (expiry, _) = resolved_expiry(&sensor(r#"expiresAt: "{{ until }}","#), &json!({"id": 1, "until": 1_775_253_620}));

        assert_eq!(expiry.unwrap(), Utc.timestamp_opt(1_775_253_620, 0).single());
    }

    #[test]
    fn an_expires_at_template_over_a_missing_field_leaves_the_fragment_without_one() {
        let (expiry, unreadable) = resolved_expiry(&sensor(r#"expiresAt: "{{ until }}","#), &json!({"id": 1, "temperature": 21.5}));

        assert_eq!(expiry.unwrap(), None);
        assert!(unreadable.is_empty());
    }

    #[test]
    fn an_unreadable_expires_at_drops_the_expiry_keeps_the_record_and_names_the_entity() {
        let (expiry, unreadable) = resolved_expiry(
            &sensor(r#"expiresAt: "{{ until }}","#),
            &json!({"id": 1, "temperature": 21.5, "until": "the day after tomorrow"}),
        );

        assert_eq!(expiry.unwrap(), None);
        let entries = BatchSink::from(unreadable).into_entries().collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0.to_string(), "Sensor");
        assert_eq!(entries[0].1.exemplar.to_string(), "urn:ngsi-ld:Sensor:S-1");
        assert_eq!(entries[0].1.unreadable.example.as_ref(), "the day after tomorrow");
        assert_eq!(entries[0].1.unreadable.occurrences.get(), 1);
    }

    #[test]
    fn an_expires_at_template_that_fails_to_render_is_the_failure_of_the_expiry_and_records_no_loss() {
        let (expiry, unreadable) = resolved_expiry(&sensor(r#"expiresAt: "{{ until + 1 }}","#), &json!({"id": 1}));

        assert!(expiry.is_err(), "{expiry:?}");
        assert!(unreadable.is_empty());
    }

    #[test]
    fn a_blank_expires_at_is_an_absent_member_rather_than_an_unreadable_one() {
        let (expiry, unreadable) = resolved_expiry(&sensor(r#"expiresAt: "{{ until }}","#), &json!({"id": 1, "until": "   "}));

        assert_eq!(expiry.unwrap(), None);
        assert!(unreadable.is_empty());
    }

    #[test]
    fn a_mapping_without_an_expires_at_produces_a_fragment_without_one() {
        let (expiry, unreadable) = resolved_expiry(&sensor(""), &json!({"id": 1, "temperature": 21.5}));

        assert_eq!(expiry.unwrap(), None);
        assert!(unreadable.is_empty());
    }
}
