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

/// What an entity's `expiresAt` resolves to for one record.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ResolvedExpiry {
    /// No expiry: the template declares none, or it resolves to nothing for the record.
    Absent,
    /// The instant the resolved value reads as.
    Instant(DateTime<Utc>),
    /// Text that reads as no instant, which costs the entity its expiry but not the entity itself.
    Unreadable(Box<str>),
}

impl ResolvedExpiry {
    /// The instant the entity is written with, if any.
    pub(crate) const fn instant(&self) -> Option<DateTime<Utc>> {
        match self {
            ResolvedExpiry::Instant(instant) => Some(*instant),
            ResolvedExpiry::Absent | ResolvedExpiry::Unreadable(_) => None,
        }
    }

    /// Records an unreadable expiry in `unreadable`, under the entity type `declared` produces, with
    /// `entity` as its exemplar, in parity with an attribute qualifier that would not read (ETSI GS
    /// CIM 009 v1.9.1 clause 4.5.1). An expiry that is absent or reads as an instant is no loss.
    pub(crate) fn record(&self, declared: &CompiledEntityTemplate, entity: &NgsiLdUri, unreadable: &UnreadableExpiries) {
        match self {
            ResolvedExpiry::Unreadable(text) => unreadable.record(declared.entity_type(), entity, text),
            ResolvedExpiry::Absent | ResolvedExpiry::Instant(_) => {}
        }
    }
}

/// Resolves the entity `expiresAt` for one record from its entity template's `expiresAt`
/// declaration.
///
/// A template without the declaration resolves to [`ResolvedExpiry::Absent`], as does a template
/// whose plain path reads a missing or empty field: a record that carries no expiry contributes
/// none, exactly as it contributes no scope. Resolved text is read in the same spellings as
/// attribute date-times, and a number as a Unix epoch. Text that reads as no instant is
/// [`ResolvedExpiry::Unreadable`], which the caller records once the entity is known to be written,
/// so an expiry resolved more than once for one entity is recorded once.
///
/// # Errors
///
/// Returns [`TemplateError`] when the template fails to resolve.
pub(crate) fn resolve_expiry(
    resolver: &TemplateResolver,
    declared: &CompiledEntityTemplate,
    input: TemplateInput<'_>,
) -> Result<ResolvedExpiry, TemplateError> {
    let Some(expires_at) = declared.expires_at() else {
        return Ok(ResolvedExpiry::Absent);
    };
    let Some(rendered) = resolver.resolve_complete(expires_at, input)? else {
        return Ok(ResolvedExpiry::Absent);
    };

    // The value is only read for an instant and never written, so a null nested in it is no loss
    // to report.
    let Some(value) = NgsiValue::from_json(rendered, &mut OmittedNulls::default()) else {
        return Ok(ResolvedExpiry::Absent);
    };
    Ok(match (value.try_parse_datetime(), value.reported_text()) {
        (Some(instant), _) => ResolvedExpiry::Instant(instant),
        (None, Some(text)) => ResolvedExpiry::Unreadable(text.into()),
        (None, None) => ResolvedExpiry::Absent,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        expander_fixture::compiled_with_resolver,
        expiry_resolution::{ResolvedExpiry, resolve_expiry},
    };
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_mapping::template::{error::TemplateError, run_variables::RunVariables, template_input::TemplateInput};
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use cassiopeia_unreadable_timestamps::unreadable_expiries::UnreadableExpiries;
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// What the `expiresAt` of the mapping format v4 `document`'s entity resolves to for one record.
    fn resolved_expiry(document: &str, data: &Value) -> Result<ResolvedExpiry, TemplateError> {
        let (mapping, resolver) = compiled_with_resolver(document);

        resolve_expiry(&resolver, &mapping.entities()[0], TemplateInput::new(data, &RunVariables::none()))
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

    /// The expiries `expiry` records for the entity of the mapping format v4 `document`, as the
    /// entity type, the exemplar, the example and the count of each.
    fn recorded(document: &str, expiry: &ResolvedExpiry) -> Vec<(String, String, String, u64)> {
        let (mapping, _) = compiled_with_resolver(document);
        let unreadable = UnreadableExpiries::new();
        let entity: NgsiLdUri = "urn:ngsi-ld:Sensor:S-1".parse().unwrap();

        expiry.record(&mapping.entities()[0], &entity, &unreadable);

        BatchSink::from(unreadable)
            .into_entries()
            .map(|(types, lost)| {
                (
                    types.to_string(),
                    lost.exemplar.to_string(),
                    lost.unreadable.example.to_string(),
                    lost.unreadable.occurrences.get(),
                )
            })
            .collect()
    }

    #[test]
    fn an_expires_at_resolves_per_record_from_a_record_field() {
        let expiry = resolved_expiry(
            &sensor(r#"expiresAt: "{{ until }}","#),
            &json!({"id": 1, "temperature": 21.5, "until": "2026-10-25T13:00:00Z"}),
        );

        assert_eq!(expiry.unwrap(), ResolvedExpiry::Instant(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap()));
    }

    #[test]
    fn a_numeric_expires_at_reads_as_an_epoch() {
        let expiry = resolved_expiry(&sensor(r#"expiresAt: "{{ until }}","#), &json!({"id": 1, "until": 1_775_253_620}));

        assert_eq!(expiry.unwrap().instant(), Utc.timestamp_opt(1_775_253_620, 0).single());
    }

    #[test]
    fn an_expires_at_template_over_a_missing_field_leaves_the_fragment_without_one() {
        let expiry = resolved_expiry(&sensor(r#"expiresAt: "{{ until }}","#), &json!({"id": 1, "temperature": 21.5}));

        assert_eq!(expiry.unwrap(), ResolvedExpiry::Absent);
    }

    #[test]
    fn an_unreadable_expires_at_drops_the_expiry_and_keeps_its_text_for_the_report() {
        let expiry = resolved_expiry(
            &sensor(r#"expiresAt: "{{ until }}","#),
            &json!({"id": 1, "temperature": 21.5, "until": "the day after tomorrow"}),
        )
        .unwrap();

        assert_eq!(expiry, ResolvedExpiry::Unreadable("the day after tomorrow".into()));
        assert_eq!(expiry.instant(), None);
    }

    #[test]
    fn an_unreadable_expiry_is_recorded_under_the_entity_type_with_the_entity_as_its_exemplar() {
        let document = sensor(r#"expiresAt: "{{ until }}","#);

        let recorded = recorded(&document, &ResolvedExpiry::Unreadable("the day after tomorrow".into()));

        assert_eq!(
            recorded,
            [("Sensor".to_owned(), "urn:ngsi-ld:Sensor:S-1".to_owned(), "the day after tomorrow".to_owned(), 1)]
        );
    }

    #[test]
    fn an_absent_expiry_and_an_instant_record_no_loss() {
        let document = sensor(r#"expiresAt: "{{ until }}","#);
        let instant = ResolvedExpiry::Instant(Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap());

        assert_eq!(recorded(&document, &ResolvedExpiry::Absent), []);
        assert_eq!(recorded(&document, &instant), []);
    }

    #[test]
    fn an_expires_at_template_that_fails_to_render_is_the_failure_of_the_expiry() {
        let expiry = resolved_expiry(&sensor(r#"expiresAt: "{{ until + 1 }}","#), &json!({"id": 1}));

        assert!(expiry.is_err(), "{expiry:?}");
    }

    #[test]
    fn a_blank_expires_at_is_an_absent_member_rather_than_an_unreadable_one() {
        let expiry = resolved_expiry(&sensor(r#"expiresAt: "{{ until }}","#), &json!({"id": 1, "until": "   "}));

        assert_eq!(expiry.unwrap(), ResolvedExpiry::Absent);
    }

    #[test]
    fn a_mapping_without_an_expires_at_produces_a_fragment_without_one() {
        let expiry = resolved_expiry(&sensor(""), &json!({"id": 1, "temperature": 21.5}));

        assert_eq!(expiry.unwrap(), ResolvedExpiry::Absent);
    }
}
