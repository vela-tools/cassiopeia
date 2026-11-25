use cassiopeia_batch_sink::recurring::Recurring;
use cassiopeia_mapping::template::error::TemplateError;
use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
use std::num::NonZeroU64;

/// What one declaration lost to a template that could not be resolved, over one batch.
///
/// Only the first entity and the first failure are kept. A template that fails on one record
/// usually fails on every record carrying the same gap (a null column, a malformed cell), so keying
/// the record on the entity would grow it with the input and hand the reporter a line per record.
/// The declaration is the failure; the entity is one place to go and look, and the count says how
/// far it spread.
#[derive(Debug)]
pub struct UnresolvedTemplate {
    /// The first entity that lost what the declaration names, kept so a mapping author can find a record that
    /// shows the failure.
    pub entity: NgsiLdUri,
    /// The first failure, kept whole so a report can walk its cause chain down to the templating
    /// engine's own reason.
    pub error: TemplateError,
    /// How many entities lost what the declaration names.
    pub occurrences: NonZeroU64,
}

impl UnresolvedTemplate {
    /// Opens a record for one declaration, holding `entity` and `error` as its first failure.
    #[must_use]
    pub fn first(entity: &NgsiLdUri, error: TemplateError) -> UnresolvedTemplate {
        UnresolvedTemplate {
            // The entity keeps its own identifier, and the record outlives it, so the identifier is
            // cloned; this runs once per declaration and batch, on the failure path only.
            entity: entity.clone(),
            error,
            occurrences: NonZeroU64::MIN,
        }
    }
}

impl Recurring for UnresolvedTemplate {
    fn count_more(&mut self, occurrences: NonZeroU64) {
        self.occurrences = self.occurrences.saturating_add(occurrences.get());
    }

    fn occurrences(&self) -> NonZeroU64 {
        self.occurrences
    }
}

#[cfg(test)]
mod tests {
    use crate::unresolved_template::UnresolvedTemplate;
    use cassiopeia_batch_sink::recurring::Recurring;
    use cassiopeia_mapping::{
        template::{
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    fn failure(source: &str) -> TemplateError {
        TemplateError {
            location: TemplateLocation::new(
                Arc::from(Path::new("sensor.json5")),
                TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("codes").unwrap())),
            ),
            failure: Box::new(ResolutionFailure::Decode {
                template: TemplateSource::new(source),
                source: serde_json::from_str::<serde_json::Value>("[").unwrap_err(),
            }),
        }
    }

    #[test]
    fn the_first_entity_and_failure_are_kept_however_many_follow() {
        let first: NgsiLdUri = "urn:ngsi-ld:Country:Bonaire".parse().unwrap();
        let mut record = UnresolvedTemplate::first(&first, failure("{{ a | split(pat=' ') }}"));
        record.count_another();
        record.count_another();

        assert_eq!(record.entity, first);
        assert!(
            matches!(record.error.failure.as_ref(), ResolutionFailure::Decode { template, .. } if *template == TemplateSource::new("{{ a | split(pat=' ') }}"))
        );
        assert_eq!(record.occurrences.get(), 3);
    }
}
