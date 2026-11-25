use derive_more::{AsRef, Display, From};

/// The name of one member of a structured value a mapping declares, such as `pt-BR` in
/// `value: { "pt-BR": "{{ name }}" }`: a JSON member name, which any text is (RFC 8259 clause 4),
/// not an attribute name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, AsRef, Display, From)]
#[as_ref(str)]
#[display("{_0}")]
pub struct MemberName(String);

impl MemberName {
    /// The name as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::document::member_name::MemberName;
    use pretty_assertions::assert_eq;

    #[test]
    fn any_text_names_a_member() {
        for text in ["pt-BR", "", "two words", "9"] {
            assert_eq!(MemberName::from(text.to_owned()).as_str(), text);
        }
    }
}
