use crate::{
    document::{entity_label::EntityLabel, member_name::MemberName},
    refusal::path_segment::PathSegment,
};
use std::fmt::{Display, Formatter, Result as FmtResult};

/// The path to a declaration in a mapping document, such as `station.temperature.accuracy` or
/// `station.forecast[2]`: the label of its entity template, then the keys and array elements
/// leading to it. It is written between backticks, and the empty path as "the document".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeclarationPath(Vec<PathSegment>);

impl DeclarationPath {
    /// The path to the document itself.
    #[must_use]
    pub const fn document() -> DeclarationPath {
        DeclarationPath(Vec::new())
    }

    /// This path followed by the entity template `label`.
    #[must_use]
    pub fn label(&self, label: &EntityLabel) -> DeclarationPath {
        // The path outlives the document the label is read from.
        self.then(PathSegment::Label(label.clone()))
    }

    /// This path followed by the key `key`.
    #[must_use]
    pub fn key(&self, key: &str) -> DeclarationPath {
        self.then(PathSegment::Key(MemberName::from(key.to_owned())))
    }

    /// This path followed by the element at `index`, counted from zero, of the array it reached.
    #[must_use]
    pub fn element(&self, index: usize) -> DeclarationPath {
        self.then(PathSegment::Element(index.saturating_add(1)))
    }

    /// The steps of the path, in order.
    #[must_use]
    pub fn segments(&self) -> &[PathSegment] {
        &self.0
    }

    /// This path followed by `segment`.
    fn then(&self, segment: PathSegment) -> DeclarationPath {
        // Each path owns its steps, so a longer path copies the steps of the shorter one.
        let mut segments = self.0.clone();
        segments.push(segment);
        DeclarationPath(segments)
    }
}

// Manual because keys are joined by dots and elements written beside the key they index, which no
// derive writes for a list.
impl Display for DeclarationPath {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        if self.0.is_empty() {
            return formatter.write_str("the document");
        }
        formatter.write_str("`")?;
        for (index, segment) in self.0.iter().enumerate() {
            match segment {
                PathSegment::Element(_) => write!(formatter, "{segment}")?,
                PathSegment::Label(_) | PathSegment::Key(_) if index == 0 => write!(formatter, "{segment}")?,
                PathSegment::Label(_) | PathSegment::Key(_) => write!(formatter, ".{segment}")?,
            }
        }
        formatter.write_str("`")
    }
}

#[cfg(test)]
mod tests {
    use crate::{document::entity_label::EntityLabel, refusal::declaration_path::DeclarationPath};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_path_joins_its_keys_with_dots_and_writes_elements_beside_their_key() {
        let station = DeclarationPath::document().label(&EntityLabel::new("station").unwrap());

        assert_eq!(station.key("temperature").key("accuracy").to_string(), "`station.temperature.accuracy`");
        assert_eq!(station.key("forecast").element(1).key("value").to_string(), "`station.forecast[2].value`");
    }

    #[test]
    fn the_empty_path_is_the_document() {
        assert_eq!(DeclarationPath::document().to_string(), "the document");
        assert_eq!(DeclarationPath::document().key("entities").to_string(), "`entities`");
    }
}
