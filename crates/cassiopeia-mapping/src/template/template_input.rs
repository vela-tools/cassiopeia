use crate::template::{entity_ids::EntityIds, input_reading::InputReading, record_bindings::RecordBindings};
use serde_json::Value as JsonValue;

/// What one template reads: a source record, what the input it came from is read with, and, for a
/// template compiled under [`TemplateNamespaces::Entities`](crate::template::template_namespaces::TemplateNamespaces::Entities),
/// the identifiers of the record's entities and the item the template is rendered for.
///
/// They are held apart so that the record stays exactly what the source gave. A path that starts at
/// `vars` reads the input's run variables, one that starts at `ids` or `item` in a template that
/// reads them reads those; every other path, and `this`, reads the record.
#[derive(Debug, Clone, Copy)]
pub struct TemplateInput<'a> {
    /// The source record.
    record: &'a JsonValue,
    /// What the record is read with: its input's run variables and the zone its times are in.
    reading: &'a InputReading,
    /// The identifiers of the entities the record produces, keyed by label, once they are known.
    ids: Option<&'a JsonValue>,
    /// The item an entity, or a list element, is rendered for, when there is one.
    item: Option<&'a JsonValue>,
}

impl<'a> TemplateInput<'a> {
    /// Pairs a source record with what its input is read with, binding no identifiers and no item.
    #[must_use]
    pub const fn new(record: &'a JsonValue, reading: &'a InputReading) -> TemplateInput<'a> {
        TemplateInput {
            record,
            reading,
            ids: None,
            item: None,
        }
    }

    /// The source record.
    #[must_use]
    pub const fn record(&self) -> &'a JsonValue {
        self.record
    }

    /// What the record is read with: its input's run variables and the zone its times are in.
    #[must_use]
    pub const fn reading(&self) -> &'a InputReading {
        self.reading
    }

    /// The identifiers of the entities the record produces, keyed by label, when they are bound.
    #[must_use]
    pub const fn ids(&self) -> Option<&'a JsonValue> {
        self.ids
    }

    /// The item the template is rendered for, when there is one.
    #[must_use]
    pub const fn item(&self) -> Option<&'a JsonValue> {
        self.item
    }

    /// Reads another record the same way, with the same identifiers and item, such as a nested
    /// object an attribute builds its members from.
    #[must_use]
    pub const fn with_record(self, record: &'a JsonValue) -> TemplateInput<'a> {
        TemplateInput { record, ..self }
    }

    /// Binds the identifiers of the entities the record produces.
    #[must_use]
    pub const fn with_ids(self, ids: &'a EntityIds) -> TemplateInput<'a> {
        TemplateInput {
            ids: Some(ids.as_value()),
            ..self
        }
    }

    /// Binds what a record kept for the entity's templates to read beside it: the identifiers and
    /// the item it bound, when it bound them.
    #[must_use]
    pub fn with_bindings(self, bindings: &'a RecordBindings) -> TemplateInput<'a> {
        TemplateInput {
            ids: bindings.ids().or(self.ids),
            item: bindings.item().or(self.item),
            ..self
        }
    }

    /// Binds the item the template is rendered for.
    #[must_use]
    pub const fn with_item(self, item: &'a JsonValue) -> TemplateInput<'a> {
        TemplateInput { item: Some(item), ..self }
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{input_reading::InputReading, template_input::TemplateInput};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn another_record_is_read_the_same_way() {
        let reading = InputReading::none();
        let record = json!({"id": 1});
        let nested = json!({"street": "Slovenska"});

        let input = TemplateInput::new(&record, &reading).with_record(&nested);

        assert_eq!(input.record(), &nested);
        assert_eq!(input.reading().address(), reading.address());
    }
}
