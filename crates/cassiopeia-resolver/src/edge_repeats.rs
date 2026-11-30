use cassiopeia_mapping::compiled::compiled_entity_template::CompiledEntityTemplate;

/// Which of a fragment's relationship edges reach the relationship store, by whether its mapping
/// re-declares its relationships on every observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EdgeRepeats {
    /// Every edge, as a mapping without `observedAt` gives it; the store leaves out a target an
    /// earlier fragment gave.
    Written,
    /// Only an edge no fragment earlier in the source has given yet, since a temporal mapping
    /// re-declares its static relationships on every observation.
    EarliestOnly,
}

impl EdgeRepeats {
    /// The repeats a fragment of `mapping` writes.
    pub(crate) const fn of(mapping: &CompiledEntityTemplate) -> EdgeRepeats {
        if mapping.is_temporal() {
            EdgeRepeats::EarliestOnly
        } else {
            EdgeRepeats::Written
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::edge_repeats::EdgeRepeats;
    use cassiopeia_mapping::template::runner::TemplateRunner;
    use cassiopeia_mapping_v4::read::compile;
    use pretty_assertions::assert_eq;
    use std::path::Path;

    /// What a fragment of the one entity template of the mapping format v4 document with
    /// `attributes` writes.
    fn repeats_of(attributes: &str) -> EdgeRepeats {
        let document = format!(r#"{{ version: "v4", dataModel: "Station", identity: {{ entityName: "{{{{ id }}}}" }}, attributes: {attributes} }}"#);
        let (mapping, _) = compile(&document, Path::new("station.json5"), &mut TemplateRunner::new()).unwrap();
        EdgeRepeats::of(&mapping.entities()[0])
    }

    #[test]
    fn a_mapping_without_observed_at_writes_every_edge_and_a_temporal_one_only_the_earliest_repeat() {
        assert_eq!(repeats_of(r#"{ t: { source: "{{ t }}" } }"#), EdgeRepeats::Written);
        assert_eq!(
            repeats_of(r#"{ t: { source: "{{ t }}", properties: { observedAt: { source: "{{ at }}" } } } }"#),
            EdgeRepeats::EarliestOnly
        );
    }
}
