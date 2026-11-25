use crate::{unresolved_declaration::UnresolvedDeclaration, unresolved_template::UnresolvedTemplate};
use cassiopeia_batch_sink::batch_sink::BatchSink;
use cassiopeia_mapping::template::{error::TemplateError, failure_kind::FailureKind};
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use derive_more::{Deref, Into};
use derive_where::derive_where;
use std::hash::Hash;

/// What one batch lost because a template could not be resolved, one record per declaration of
/// type `K` that lost something and way its template failed (see [`UnresolvedDeclaration`]).
///
/// A template that fails to render for one record costs that record what the template declares, not
/// the whole entity: one optional attribute's gap must not take down everything else the record
/// carries. The loss is still named, here, so the run can say what it dropped and where. The key is
/// whatever names the declaration in the stage that met the loss: the extract stage keys on the
/// attribute it dropped, the expand stage on the path of the relationship whose link it left out.
#[derive(Deref, Into)]
#[derive_where(Default)]
pub struct UnresolvedTemplates<K>(BatchSink<UnresolvedDeclaration<K>, UnresolvedTemplate>);

impl<K> UnresolvedTemplates<K> {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> UnresolvedTemplates<K> {
        UnresolvedTemplates::default()
    }
}

impl<K: Clone + Hash + Eq> UnresolvedTemplates<K> {
    /// Records that `entity` lost what `declaration` names because its template failed with `error`.
    ///
    /// The first failure of each kind a declaration meets is kept as its example; every later one
    /// of that kind is counted against that same record.
    pub fn record(&self, declaration: &K, entity: &NgsiLdUri, error: TemplateError) {
        let key = UnresolvedDeclaration {
            // The key owns the declaration, which the caller only lends; this runs on the failure
            // path only.
            declaration: declaration.clone(),
            failure: FailureKind::from(&error),
        };
        self.0.tally_owned(key, || UnresolvedTemplate::first(entity, error));
    }
}

#[cfg(test)]
mod tests {
    use crate::{unresolved_declaration::UnresolvedDeclaration, unresolved_template::UnresolvedTemplate, unresolved_templates::UnresolvedTemplates};
    use cassiopeia_batch_sink::batch_sink::BatchSink;
    use cassiopeia_mapping::{
        reading::{refusal_kind::RefusalKind, required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            failure_kind::FailureKind,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    fn name(value: &str) -> NameBuf {
        NameBuf::new(value).expect("valid name")
    }

    fn urn(value: &str) -> NgsiLdUri {
        value.parse().unwrap()
    }

    fn entries(sink: UnresolvedTemplates<NameBuf>) -> Vec<(UnresolvedDeclaration<NameBuf>, UnresolvedTemplate)> {
        BatchSink::from(sink).into_entries().collect()
    }

    fn failure() -> TemplateError {
        TemplateError {
            location: TemplateLocation::new(
                Arc::from(Path::new("sensor.json5")),
                TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("codes").unwrap())),
            ),
            failure: Box::new(ResolutionFailure::Decode {
                template: TemplateSource::new("{{ codes | split(pat=' ') }}"),
                source: serde_json::from_str::<serde_json::Value>("[").unwrap_err(),
            }),
        }
    }

    /// A failure of the `codes` template's `as_integer` filter refusing `text`.
    fn refused(text: &str) -> TemplateError {
        TemplateError {
            location: TemplateLocation::new(
                Arc::from(Path::new("sensor.json5")),
                TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("codes").unwrap())),
            ),
            failure: Box::new(ResolutionFailure::Unreadable {
                template: TemplateSource::new("{{ codes | split(pat=',') | as_integer }}"),
                refusal: ValueRefusal::unusable(RequiredValue::Integer, text),
            }),
        }
    }

    #[test]
    fn a_fresh_sink_holds_nothing() {
        assert!(UnresolvedTemplates::<NameBuf>::new().is_empty());
    }

    #[test]
    fn every_entity_one_attribute_fails_on_is_counted_against_one_record() {
        let sink = UnresolvedTemplates::<NameBuf>::new();
        sink.record(&name("dafifCode"), &urn("urn:ngsi-ld:Country:A"), failure());
        sink.record(&name("dafifCode"), &urn("urn:ngsi-ld:Country:B"), failure());

        let entries = entries(sink);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1.entity, urn("urn:ngsi-ld:Country:A"));
        assert_eq!(entries[0].1.occurrences.get(), 2);
    }

    #[test]
    fn two_attributes_are_two_records_in_the_order_they_failed() {
        let sink = UnresolvedTemplates::<NameBuf>::new();
        sink.record(&name("dafifCode"), &urn("urn:ngsi-ld:Country:A"), failure());
        sink.record(&name("isoCode"), &urn("urn:ngsi-ld:Country:A"), failure());

        let entries = entries(sink);
        assert_eq!(entries[0].0.declaration, name("dafifCode"));
        assert_eq!(entries[1].0.declaration, name("isoCode"));
    }

    #[test]
    fn one_attribute_failing_two_ways_is_one_record_per_way_each_with_its_own_example() {
        let sink = UnresolvedTemplates::<NameBuf>::new();
        sink.record(&name("codes"), &urn("urn:ngsi-ld:Country:A"), failure());
        sink.record(&name("codes"), &urn("urn:ngsi-ld:Country:B"), refused("x"));
        sink.record(&name("codes"), &urn("urn:ngsi-ld:Country:C"), refused("y"));

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0.failure, FailureKind::Unresolved);
        assert_eq!(entries[0].1.occurrences.get(), 1);
        assert_eq!(entries[1].0.failure, FailureKind::Refused(RefusalKind::Unusable(RequiredValue::Integer)));
        assert_eq!(entries[1].1.entity, urn("urn:ngsi-ld:Country:B"));
        assert_eq!(entries[1].1.occurrences.get(), 2);
    }
}
