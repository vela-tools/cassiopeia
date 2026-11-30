use crate::{unusable_value::UnusableValue, value_loss::ValueLoss};
use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample};
use cassiopeia_ir::sited::Sited;
use cassiopeia_mapping::reading::required_value::RequiredValue;
use cassiopeia_ngsi_ld::entity::attribute_path::AttributePath;
use derive_more::{Deref, Into};

/// The values one batch dropped because their attribute's kind cannot hold them, one record per
/// [`UnusableValue`].
#[derive(Default, Deref, Into)]
pub struct UnusableValues(BatchSink<UnusableValue, CountedExample>);

impl UnusableValues {
    /// Opens an empty sink.
    #[must_use]
    pub fn new() -> UnusableValues {
        UnusableValues::default()
    }

    /// Records that the declaration at `attribute` carried `text`, which is not the `required`
    /// value, and lost what `loss` says.
    ///
    /// The first text a declaration fails on is kept as its example; every later one is counted
    /// against that same record.
    pub fn record(&self, attribute: Sited<AttributePath>, loss: ValueLoss, required: RequiredValue, text: &str) {
        self.0.tally_owned(UnusableValue { attribute, loss, required }, || CountedExample::first(text));
    }
}

#[cfg(test)]
mod tests {
    use crate::{unusable_value::UnusableValue, unusable_values::UnusableValues, value_loss::ValueLoss};
    use cassiopeia_batch_sink::{batch_sink::BatchSink, counted_example::CountedExample, recurring::Recurring};
    use cassiopeia_ir::sited::Sited;
    use cassiopeia_mapping::reading::required_value::RequiredValue;
    use cassiopeia_ngsi_ld::entity::{attribute::language_key::LanguageKey, attribute_path::AttributePath, name::NameBuf};
    use pretty_assertions::assert_eq;

    fn path(root: &str, nested: &[&str]) -> Sited<AttributePath> {
        let name = |value: &str| NameBuf::new(value).expect("valid name");
        Sited::new(None, AttributePath::new(name(root), nested.iter().copied().map(name).collect(), Vec::new()))
    }

    fn entries(sink: UnusableValues) -> Vec<(UnusableValue, CountedExample)> {
        BatchSink::from(sink).into_entries().collect()
    }

    #[test]
    fn a_fresh_sink_holds_nothing() {
        assert!(UnusableValues::new().is_empty());
    }

    #[test]
    fn every_value_one_declaration_fails_on_is_counted_against_one_record_keeping_the_first() {
        let sink = UnusableValues::new();
        sink.record(path("category", &[]), ValueLoss::Declaration, RequiredValue::Iri, "not an iri");
        sink.record(path("category", &[]), ValueLoss::Declaration, RequiredValue::Iri, "also not one");

        let entries = entries(sink);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0.attribute, path("category", &[]));
        assert_eq!(entries[0].1.example.as_ref(), "not an iri");
        assert_eq!(entries[0].1.occurrences().get(), 2);
    }

    #[test]
    fn a_sub_attribute_is_a_record_apart_from_a_top_level_attribute_of_the_same_name() {
        let sink = UnusableValues::new();
        sink.record(path("level", &[]), ValueLoss::Declaration, RequiredValue::Iri, "high");
        sink.record(path("temperature", &["level"]), ValueLoss::Declaration, RequiredValue::Iri, "low");

        let entries = entries(sink);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0.attribute, path("level", &[]));
        assert_eq!(entries[1].0.attribute, path("temperature", &["level"]));
    }

    #[test]
    fn two_language_entries_of_one_attribute_are_two_records_apart_from_the_attribute_itself() {
        let sink = UnusableValues::new();
        let entry = |language: &str| ValueLoss::LanguageEntry(LanguageKey::new(language).unwrap());
        sink.record(path("label", &[]), entry("en"), RequiredValue::LanguageMap, "7");
        sink.record(path("label", &[]), entry("sl"), RequiredValue::LanguageMap, "8");
        sink.record(path("label", &[]), entry("en"), RequiredValue::LanguageMap, "9");
        sink.record(path("label", &[]), ValueLoss::Declaration, RequiredValue::LanguageMap, "plain text");

        let losses: Vec<(ValueLoss, u64)> = entries(sink)
            .into_iter()
            .map(|(value, record)| (value.loss, record.occurrences().get()))
            .collect();
        assert_eq!(losses, [(entry("en"), 2), (entry("sl"), 1), (ValueLoss::Declaration, 1)]);
    }

    #[test]
    fn one_path_under_two_requirements_is_two_records() {
        let sink = UnusableValues::new();
        sink.record(path("label", &[]), ValueLoss::Declaration, RequiredValue::Iri, "one");
        sink.record(path("label", &[]), ValueLoss::Declaration, RequiredValue::LanguageMap, "two");

        assert_eq!(entries(sink).len(), 2);
    }
}
