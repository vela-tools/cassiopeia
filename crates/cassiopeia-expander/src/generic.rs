use crate::{error::ExpanderError, expander::Expander, expansion_losses::ExpansionLosses, record_expansion::RecordExpansion, router::MappingRouter};
use cassiopeia_common::parallelism::Parallelism;
use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, record::Record, source_position::SourcePosition};
use cassiopeia_mapping::template::{input_reading::InputReading, resolver::TemplateResolver};
use rayon::prelude::*;
use serde_json::Value;

/// Expands records into fragments, routing each to the mapping its source collection selects.
///
/// A `GenericExpander` is immutable after construction and holds its mappings behind `Arc`s via a
/// [`MappingRouter`], so it can be shared across the rayon workers that expand a batch. It expects
/// every mapping to have been compiled and the resolver to have been taken from the runner
/// afterwards.
pub struct GenericExpander {
    router: MappingRouter,
    resolver: TemplateResolver,
    parallelism: Parallelism,
    /// What this lane's records are read with: the run variables a mapping reads as
    /// `{{ vars.<name> }}`, and the zone the input writes its times in. They travel beside each
    /// record on its fragments rather than inside it, so the record stays what the source gave.
    reading: InputReading,
}

impl GenericExpander {
    /// Creates an expander for an already-compiled set of mappings and the resolver that backs them.
    ///
    /// `reading` is what this lane reads its records with: its effective run variables (the
    /// manifest's global `vars` overlaid by CLI `--var` and this input's own `vars`), and the zone
    /// its input states, carried on every fragment the lane produces.
    #[must_use]
    pub const fn new(router: MappingRouter, resolver: TemplateResolver, reading: InputReading) -> GenericExpander {
        GenericExpander {
            router,
            resolver,
            parallelism: Parallelism::Parallel,
            reading,
        }
    }

    /// Sets whether batch expansion runs across threads.
    #[must_use]
    pub const fn with_parallelism(mut self, parallelism: Parallelism) -> GenericExpander {
        self.parallelism = parallelism;
        self
    }
}

impl Expander for GenericExpander {
    fn expand(&self, record: Record, position: SourcePosition, losses: &ExpansionLosses) -> Vec<Result<Mapped<Fragment>, ExpanderError>> {
        match self.router.select(record.collection().as_ref()) {
            Ok(mapping) => RecordExpansion {
                resolver: &self.resolver,
                reading: &self.reading,
                position,
                losses,
            }
            .expand(mapping, Value::Object(record.into_data())),
            Err(unrouted) => vec![Err(unrouted)],
        }
    }

    fn expand_batch(&self, records: Vec<Record>, first: SourcePosition, losses: &ExpansionLosses) -> Vec<Result<Mapped<Fragment>, ExpanderError>> {
        let expand = |(offset, record)| self.expand(record, first.advanced(offset), losses);
        match self.parallelism {
            Parallelism::Parallel => records.into_par_iter().enumerate().flat_map_iter(expand).collect(),
            Parallelism::Sequential => records.into_iter().enumerate().flat_map(expand).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::ExpanderError,
        expander::Expander,
        expander_fixture::{ExpanderUnderTest, compiled, expander, expander_with_vars, record, record_in, urn},
        expansion_losses::ExpansionLosses,
        generic::GenericExpander,
        id_error::IdError,
        router::{CollectionRoutes, MappingRouter},
    };
    use cassiopeia_common::{collection::CollectionName, parallelism::Parallelism};
    use cassiopeia_ir::source_position::SourcePosition;
    use cassiopeia_mapping::template::{input_reading::InputReading, runner::TemplateRunner};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, json};
    use std::error::Error;

    #[test]
    fn a_dynamic_identity_produces_a_single_fragment_with_the_resolved_urn() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(fragments.len(), 1);
        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:AirQualityObserved:Station-1");
    }

    #[test]
    fn a_composite_identity_over_a_missing_null_or_empty_field_fails_the_entity_as_an_empty_identifier() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        for data in [
            json!({"temperature": 21.5}),
            json!({"id": null, "temperature": 21.5}),
            json!({"id": "", "temperature": 21.5}),
        ] {
            let error = expander.expand(record(data)).unwrap_err();

            assert!(matches!(error, ExpanderError::Id(IdError::Absent { .. })), "{error:?}");
        }
    }

    #[test]
    fn a_run_variable_resolves_in_the_identity() {
        let mut vars = Map::new();
        vars.insert("region".to_string(), json!("Ljubljana"));
        let expander = expander_with_vars(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ vars.region }}-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
            vars,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();

        assert_eq!(urn(&fragments[0]), "urn:ngsi-ld:Sensor:Ljubljana-1");
    }

    #[test]
    fn a_fragment_keeps_the_source_record_as_given_and_carries_the_lane_variables_beside_it() {
        let mut vars = Map::new();
        vars.insert("region".to_string(), json!("Ljubljana"));
        let expander = expander_with_vars(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ vars.region }}-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
            vars,
        );
        let source = json!({"id": 1, "temperature": 21.5, "vars": "a source field"});

        // The record is consumed by the expansion, while the test keeps the source to compare with.
        let fragments = expander.expand(record(source.clone())).unwrap();

        assert_eq!(**fragments[0].inner().source_data(), source);
        assert_eq!(fragments[0].inner().reading().variables(), &json!({"region": "Ljubljana"}));
    }

    #[test]
    fn a_run_variable_is_absent_when_the_lane_declares_none() {
        // A lane that sets no variables reads `{{ vars.region }}` as a missing variable, so the
        // composite identity names no entity, exactly as any other absent field would.
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S{{ vars.region }}-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let error = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap_err();

        assert!(matches!(error, ExpanderError::Id(IdError::Absent { .. })), "{error:?}");
    }

    #[test]
    fn a_mapping_scope_becomes_the_fragment_scope() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "S-{{ id }}" },
                scope: "/Ljubljana",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let fragments = expander.expand(record(json!({"id": 1, "temperature": 21.5}))).unwrap();
        let scope = fragments[0].inner().scope().as_ref().unwrap();

        assert_eq!(serde_json::to_value(scope).unwrap(), json!("/Ljubljana"));
    }

    #[test]
    fn an_expires_at_template_that_fails_to_render_keeps_the_entity_from_being_written_as_an_expiry_failure() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S-{{ id }}" },
                expiresAt: "{{ until + 1 }}",
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let result = expander.expand(record(json!({"id": 1})));

        assert!(matches!(result, Err(ExpanderError::Expiry(_))), "{result:?}");
        assert!(expander.losses.expiries.is_empty());
    }

    #[test]
    fn a_batch_places_every_fragment_after_its_record_s_earlier_fragments_and_records() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station-{{ id }}" },
                attributes: {
                    device: {
                        type: "Relationship",
                        syntheticEntity: {
                            version: "v4",
                            dataModel: "Device",
                            identity: { entityName: "Dev-{{ id }}" },
                            attributes: { name: { source: "{{ name }}" } },
                        },
                    },
                },
            }"#,
        );
        let first = SourcePosition::first_of(2).advanced(10);
        let records = (1..=3).map(|id| record(json!({"id": id, "name": "sensor"}))).collect();

        let positions: Vec<SourcePosition> = expander
            .expander
            .expand_batch(records, first, &expander.losses)
            .into_iter()
            .map(|fragment| *fragment.unwrap().inner().position())
            .collect();

        let fragments_of = |record: SourcePosition| [record.nth_fragment(0), record.nth_fragment(1)];
        assert_eq!(
            positions,
            [fragments_of(first), fragments_of(first.advanced(1)), fragments_of(first.advanced(2))].concat()
        );
    }

    #[test]
    fn a_sequential_batch_gives_the_fragments_of_a_parallel_one_in_the_same_order() {
        let document = r#"{
            version: "v4",
            dataModel: "Sensor",
            identity: { entityName: "S-{{ id }}" },
            attributes: { temperature: { source: "{{ temperature }}" } },
        }"#;
        let parallel = expander(document);
        let sequential = ExpanderUnderTest {
            expander: expander(document).expander.with_parallelism(Parallelism::Sequential),
            losses: ExpansionLosses::new(),
        };
        let records = || (1..=16).map(|id| record(json!({"id": id, "temperature": 20}))).collect::<Vec<_>>();
        let urns = |expander: &ExpanderUnderTest| {
            expander
                .expander
                .expand_batch(records(), SourcePosition::first_of(0), &expander.losses)
                .into_iter()
                .map(|fragment| urn(&fragment.unwrap()))
                .collect::<Vec<_>>()
        };

        assert_eq!(urns(&parallel), urns(&sequential));
        assert_eq!(urns(&sequential).first().map(String::as_str), Some("urn:ngsi-ld:Sensor:S-1"));
    }

    #[test]
    fn a_static_identity_with_varying_attributes_mints_the_identity_as_written_for_every_record() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "Sensor" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let first = expander.expand(record(json!({"temperature": 20}))).unwrap();
        let second = expander.expand(record(json!({"temperature": 21}))).unwrap();

        assert_eq!(urn(&first[0]), "urn:ngsi-ld:Sensor:Sensor");
        assert_eq!(urn(&second[0]), "urn:ngsi-ld:Sensor:Sensor");
    }

    #[test]
    fn a_temporal_mapping_keeps_the_same_urn_across_records() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "AirQualityObserved",
                identity: { entityName: "Station" },
                attributes: {
                    temperature: {
                        source: "{{ temperature }}",
                        properties: { observedAt: { source: "{{ timestamp }}" } },
                    },
                },
            }"#,
        );

        let first = expander
            .expand(record(json!({"temperature": 20, "timestamp": "2026-04-03T22:00:20Z"})))
            .unwrap();
        let second = expander
            .expand(record(json!({"temperature": 21, "timestamp": "2026-04-03T22:05:20Z"})))
            .unwrap();

        assert_eq!(urn(&first[0]), "urn:ngsi-ld:AirQualityObserved:Station");
        assert_eq!(urn(&second[0]), "urn:ngsi-ld:AirQualityObserved:Station");
    }

    fn collections_expander() -> ExpanderUnderTest {
        let mut runner = TemplateRunner::new();
        let camera = compiled(
            r#"{ version: "v4", dataModel: "Camera", identity: { entityName: "Cam-{{ id }}" }, attributes: { v: { source: "{{ v }}" } } }"#,
            &mut runner,
        );
        let sensor = compiled(
            r#"{ version: "v4", dataModel: "Sensor", identity: { entityName: "Sen-{{ id }}" }, attributes: { v: { source: "{{ v }}" } } }"#,
            &mut runner,
        );
        let resolver = runner.resolver();

        let mut mappings = CollectionRoutes::default();
        mappings.insert(CollectionName::from("Camera"), camera);
        mappings.insert(CollectionName::from("Flowcount"), sensor);
        ExpanderUnderTest {
            expander: GenericExpander::new(MappingRouter::Collections(mappings), resolver, InputReading::none()),
            losses: ExpansionLosses::new(),
        }
    }

    #[test]
    fn a_single_router_applies_its_mapping_whether_or_not_a_collection_is_present() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "S-{{ id }}" },
                attributes: { temperature: { source: "{{ temperature }}" } },
            }"#,
        );

        let without = expander.expand(record(json!({"id": 1, "temperature": 20}))).unwrap();
        let with = expander
            .expand(record_in(Some(CollectionName::from("Ignored")), json!({"id": 2, "temperature": 21})))
            .unwrap();

        assert_eq!(urn(&without[0]), "urn:ngsi-ld:Sensor:S-1");
        assert_eq!(urn(&with[0]), "urn:ngsi-ld:Sensor:S-2");
    }

    #[test]
    fn a_collections_router_routes_each_label_to_its_own_mapping() {
        let expander = collections_expander();

        let camera = expander
            .expand(record_in(Some(CollectionName::from("Camera")), json!({"id": 7, "v": 1})))
            .unwrap();
        let flow = expander
            .expand(record_in(Some(CollectionName::from("Flowcount")), json!({"id": 9, "v": 2})))
            .unwrap();

        assert_eq!(urn(&camera[0]), "urn:ngsi-ld:Camera:Cam-7");
        assert_eq!(urn(&flow[0]), "urn:ngsi-ld:Sensor:Sen-9");
    }

    #[test]
    fn an_unmatched_label_fails_expansion() {
        let expander = collections_expander();
        let error = expander
            .expand(record_in(Some(CollectionName::from("Nope")), json!({"id": 1, "v": 1})))
            .unwrap_err();
        assert!(matches!(error, ExpanderError::UnmatchedCollection(name) if name == CollectionName::from("Nope")));
    }

    #[test]
    fn a_record_without_a_label_under_collections_fails_expansion() {
        let expander = collections_expander();
        let error = expander.expand(record(json!({"id": 1, "v": 1}))).unwrap_err();
        assert!(matches!(error, ExpanderError::CollectionMissing));
    }

    #[test]
    fn a_failing_identity_template_names_its_declaration_and_the_missing_field() {
        let expander = expander(
            r#"{
                version: "v4",
                dataModel: "Sensor",
                identity: { entityName: "{{ missing | upper }}" },
                attributes: { temperature: { source: "{{ t }}" } },
            }"#,
        );

        let error = expander.expand(record(json!({"t": 1}))).unwrap_err();

        assert!(matches!(error, ExpanderError::Id(IdError::Template(_))), "{error:?}");
        assert_eq!(
            error.to_string(),
            "The identity.entityName template in the mapping document at 'test.json5' could not be resolved"
        );
        let hint = error.source().expect("the hint is chained");
        assert_eq!(
            hint.to_string(),
            "`{{ missing | upper }}` reads `missing`, which this record does not have: guard it with `{% if missing %}…{% endif %}` or default it with `missing | default(value=…)`"
        );
        assert!(hint.source().expect("Tera's report is chained").to_string().starts_with("Tera: "));
    }
}
