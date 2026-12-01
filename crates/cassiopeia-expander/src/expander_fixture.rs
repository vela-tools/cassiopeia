use crate::{error::ExpanderError, expander::Expander, expansion_losses::ExpansionLosses, generic::GenericExpander, router::MappingRouter};
use cassiopeia_batch_sink::batch_sink::BatchSink;
use cassiopeia_common::collection::CollectionName;
use cassiopeia_ir::{fragment::Fragment, mapped::Mapped, record::Record, source_position::SourcePosition};
use cassiopeia_mapping::{
    compiled::compiled_mapping::CompiledMapping,
    template::{input_reading::InputReading, resolver::TemplateResolver, runner::TemplateRunner},
};
use cassiopeia_mapping_v4::read::compile;
use cassiopeia_mapping_v5::read::compile as compile_v5;
use serde_json::{Map, Value};
use std::{path::Path, sync::Arc};

/// The mapping document every fixture is compiled as, which a template error names.
pub(crate) const ORIGIN: &str = "test.json5";

/// The mapping format v4 `document`, compiled against `runner`.
pub(crate) fn compiled(document: &str, runner: &mut TemplateRunner) -> Arc<CompiledMapping> {
    let (mapping, _) = compile(document, Path::new(ORIGIN), runner).unwrap();
    Arc::new(mapping)
}

/// The mapping format v4 `document`, compiled, with the resolver that renders its templates.
pub(crate) fn compiled_with_resolver(document: &str) -> (Arc<CompiledMapping>, TemplateResolver) {
    let mut runner = TemplateRunner::new();
    let mapping = compiled(document, &mut runner);
    (mapping, runner.resolver())
}

/// An expander bundled with the fresh loss sinks its expansions record into, so a test that cares
/// about a sink can read it and every other test passes them through untouched.
pub(crate) struct ExpanderUnderTest {
    /// The expander under test.
    pub(crate) expander: GenericExpander,
    /// The sinks its expansions record into.
    pub(crate) losses: ExpansionLosses,
}

/// What a record expanded into: the fragments of the entities that are written, and the failures
/// of those that are not, each in the order the record describes them.
pub(crate) struct Expanded {
    /// The fragments of the entities that are written.
    pub(crate) written: Vec<Mapped<Fragment>>,
    /// The failures of the entities that are not.
    pub(crate) failed: Vec<ExpanderError>,
}

impl Expanded {
    /// The id of every entity that is written.
    pub(crate) fn urns(&self) -> Vec<String> {
        self.written.iter().map(urn).collect()
    }

    /// The fragment of the written entity `target`.
    pub(crate) fn entity(&self, target: &str) -> &Mapped<Fragment> {
        self.written.iter().find(|fragment| urn(fragment) == target).expect("the entity is written")
    }
}

impl ExpanderUnderTest {
    /// Expands `record` into its fragments, or into the first failure that keeps one of its
    /// entities from being written.
    pub(crate) fn expand(&self, record: Record) -> Result<Vec<Mapped<Fragment>>, ExpanderError> {
        Expander::expand(&self.expander, record, SourcePosition::first_of(0), &self.losses)
            .into_iter()
            .collect()
    }

    /// Expands `record`, keeping apart the entities that are written and those that are not.
    pub(crate) fn expand_entities(&self, record: Record) -> Expanded {
        let mut entities = Expanded {
            written: Vec::new(),
            failed: Vec::new(),
        };
        for entity in Expander::expand(&self.expander, record, SourcePosition::first_of(0), &self.losses) {
            match entity {
                Ok(fragment) => entities.written.push(fragment),
                Err(error) => entities.failed.push(error),
            }
        }
        entities
    }

    /// Every relationship whose template failed, as its dotted path, the first entity that lost
    /// it, and how many entities did.
    pub(crate) fn lost_links(self) -> Vec<(String, String, u64)> {
        BatchSink::from(self.losses.links)
            .into_entries()
            .map(|(path, lost)| (path.declaration.to_string(), lost.entity.to_string(), lost.occurrences.get()))
            .collect()
    }
}

/// An expander for the mapping format v4 `document`, running without variables.
pub(crate) fn expander(document: &str) -> ExpanderUnderTest {
    expander_with_vars(document, Map::new())
}

/// An expander for the mapping format v4 `document`, running with the variables `vars`.
pub(crate) fn expander_with_vars(document: &str, vars: Map<String, Value>) -> ExpanderUnderTest {
    let (mapping, resolver) = compiled_with_resolver(document);

    ExpanderUnderTest {
        expander: GenericExpander::new(MappingRouter::Single(mapping), resolver, InputReading::new(vars, None)),
        losses: ExpansionLosses::new(),
    }
}

/// An expander for the mapping format v5 `document`, running without variables.
pub(crate) fn v5_expander(document: &str) -> ExpanderUnderTest {
    let mut runner = TemplateRunner::new();
    let (mapping, _) = compile_v5(document, Path::new(ORIGIN), &mut runner).unwrap();
    ExpanderUnderTest {
        expander: GenericExpander::new(MappingRouter::Single(Arc::new(mapping)), runner.resolver(), InputReading::none()),
        losses: ExpansionLosses::new(),
    }
}

/// A record of no source collection holding `data`, which is a JSON object.
pub(crate) fn record(data: Value) -> Record {
    record_in(None, data)
}

/// A record of the source collection `collection` holding `data`, which is a JSON object.
pub(crate) fn record_in(collection: Option<CollectionName>, data: Value) -> Record {
    let Value::Object(map) = data else {
        panic!("test record must be a JSON object");
    };
    Record::new(collection, map)
}

/// The id of the entity `fragment` is written for.
pub(crate) fn urn(fragment: &Mapped<Fragment>) -> String {
    fragment.inner().target_id().to_string()
}

/// Every relationship object of a fragment as a `(key, object-urn)` pair, in the order the fragment
/// holds them: the key is the dotted path of a relationship, or its attribute and instance joined by
/// `#`.
pub(crate) fn edges(fragment: &Mapped<Fragment>) -> Vec<(String, String)> {
    fragment
        .inner()
        .objects()
        .iter()
        .map(|object| (object.key().to_string(), object.object().to_string()))
        .collect()
}

/// The entity every relationship object of a fragment points at, in the order the fragment holds
/// them.
pub(crate) fn object_urns(fragment: &Mapped<Fragment>) -> Vec<String> {
    fragment.inner().objects().iter().map(|object| object.object().to_string()).collect()
}
