use crate::document::{member_name::MemberName, template_form::TemplateForm, value_declaration::ValueDeclaration};
use derive_where::derive_where;
use indexmap::IndexMap;
use serde_json::Value as JsonValue;

/// One member or item of a structured value declaration: a template, a literal, or an object or an
/// array of its own.
///
/// The parts of a list and a value built member by member, which mapping format v4 declares a whole
/// value with, are never a member or an item of a structure, so they have no variant here.
#[derive_where(Debug, Clone, PartialEq)]
pub enum StructuredValue<F: TemplateForm> {
    /// One template, whose resolved value is the member or item.
    Template(F::Template),
    /// A literal that is not text, taken as it is.
    Literal(JsonValue),
    /// A JSON object whose members are structured values, in declaration order.
    Object(IndexMap<MemberName, StructuredValue<F>>),
    /// A JSON array whose items are structured values, in order.
    Array(Vec<StructuredValue<F>>),
}

// Manual because each structured value is the value declaration of the same shape, which no derive
// maps across the two types.
impl<F: TemplateForm> From<StructuredValue<F>> for ValueDeclaration<F> {
    fn from(value: StructuredValue<F>) -> ValueDeclaration<F> {
        match value {
            StructuredValue::Template(template) => ValueDeclaration::Template(template),
            StructuredValue::Literal(literal) => ValueDeclaration::Literal(literal),
            StructuredValue::Object(members) => ValueDeclaration::Object(members),
            StructuredValue::Array(items) => ValueDeclaration::Array(items),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::{member_name::MemberName, structured_value::StructuredValue, template_form::Written, value_declaration::ValueDeclaration},
        template::TemplateSource,
    };
    use indexmap::IndexMap;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_structured_value_is_the_value_declaration_of_its_shape() {
        let template = || StructuredValue::<Written>::Template(TemplateSource::new("{{ t }}"));
        let members = || IndexMap::from([(MemberName::from("a".to_owned()), template())]);

        assert_eq!(ValueDeclaration::from(template()), ValueDeclaration::Template(TemplateSource::new("{{ t }}")));
        assert_eq!(
            ValueDeclaration::from(StructuredValue::<Written>::Literal(json!(7))),
            ValueDeclaration::Literal(json!(7))
        );
        assert_eq!(ValueDeclaration::from(StructuredValue::Object(members())), ValueDeclaration::Object(members()));
        assert_eq!(
            ValueDeclaration::from(StructuredValue::Array(vec![template()])),
            ValueDeclaration::Array(vec![template()])
        );
    }
}
