use derive_more::{AsRef, Display};

/// The schema an entity was checked against, as a diagnostic names it: the identifier of the Smart
/// Data Model the schema describes, such as `dataModel.Building/Building`, or the path of the schema
/// file.
///
/// An entity is checked against the schema of every data model it follows, and two entity templates
/// of one type may follow different models, so a diagnostic about a schema names it, or two schemas'
/// findings would be one. The validator owns what a schema is and builds every label from one, so a
/// label is never validated again here.
#[derive(AsRef, Clone, Debug, Display, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[as_ref(str)]
pub struct SchemaLabel(Box<str>);

impl SchemaLabel {
    /// The label of the schema the validator names `schema`.
    #[must_use]
    pub fn new(schema: &str) -> SchemaLabel {
        SchemaLabel(Box::from(schema))
    }

    /// The label as a string slice.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::schema_label::SchemaLabel;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_label_is_rendered_as_the_schema_it_was_built_from() {
        let label = SchemaLabel::new("dataModel.Building/Building");

        assert_eq!(label.as_str(), "dataModel.Building/Building");
        assert_eq!(label.to_string(), "dataModel.Building/Building");
    }
}
