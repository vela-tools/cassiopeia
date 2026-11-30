use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, type_name::TypeName};
use derive_more::Display;

/// What joins the types of an entity of several types in the name of the file holding them.
const TYPE_SEPARATOR: char = '+';

/// The name, without its extension, of the file holding the entities of one set of types.
///
/// The types of an entity are a set (ETSI GS CIM 009 v1.9.1 clause 4.16), so the stem is the same
/// for every order the types are declared in: the types as they are written, sorted and joined by
/// `+`, each once. The order of an entity's own `type` is not touched.
///
/// A file name cannot hold every character a type can: `/` on every system, `:`, `?` and `*` on
/// Windows, where `:` also opens an alternate data stream. So in every type, name or IRI, each of
/// them is percent-encoded, and so are `%` and `+`, keeping one file per distinct set of types: `+`
/// as `%2B`, so no type is mistaken for a separator. A type name holds no other character a file
/// name cannot (ETSI GS CIM 009 v1.9.1 clause 4.6.2), nor does an IRI (RFC 3987 clause 2.2).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Display)]
pub struct TypeFileStem(String);

impl TypeFileStem {
    /// The stem of the file holding the entities of `entity_type`.
    #[must_use]
    pub fn of(entity_type: &EntityTypes) -> TypeFileStem {
        let mut texts = entity_type.types().iter().map(TypeName::as_str).collect::<Vec<&str>>();
        texts.sort_unstable();
        texts.dedup();
        let mut stem = String::new();
        for (index, text) in texts.into_iter().enumerate() {
            if index > 0 {
                stem.push(TYPE_SEPARATOR);
            }
            push_encoded(&mut stem, text);
        }
        TypeFileStem(stem)
    }
}

/// Appends `text` to `stem`, every character a file name cannot hold, and `%` and `+`, encoded.
fn push_encoded(stem: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '%' => stem.push_str("%25"),
            '+' => stem.push_str("%2B"),
            '/' => stem.push_str("%2F"),
            ':' => stem.push_str("%3A"),
            '?' => stem.push_str("%3F"),
            '*' => stem.push_str("%2A"),
            other => stem.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::file::type_file_stem::TypeFileStem;
    use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, type_name::TypeName};
    use pretty_assertions::assert_eq;
    use vec1::Vec1;

    fn types(texts: &[&str]) -> EntityTypes {
        EntityTypes::from(Vec1::try_from_vec(texts.iter().map(|text| TypeName::new(text).unwrap()).collect()).unwrap())
    }

    fn stem(texts: &[&str]) -> String {
        TypeFileStem::of(&types(texts)).to_string()
    }

    #[test]
    fn a_type_name_is_its_own_file_name() {
        assert_eq!(stem(&["WeatherObserved"]), "WeatherObserved");
    }

    #[test]
    fn a_compact_iri_name_is_encoded_where_a_file_name_cannot_hold_it() {
        assert_eq!(stem(&["ex:Device"]), "ex%3ADevice");
    }

    #[test]
    fn several_types_are_joined_sorted_whatever_order_they_are_declared_in() {
        assert_eq!(stem(&["Building", "Venue"]), "Building+Venue");
        assert_eq!(stem(&["Venue", "Building"]), "Building+Venue");
        assert_eq!(stem(&["B", "A", "C"]), "A+B+C");
    }

    #[test]
    fn a_type_declared_twice_is_written_once() {
        assert_eq!(stem(&["A", "B", "A"]), "A+B");
    }

    #[test]
    fn an_iri_is_encoded_where_a_file_name_cannot_hold_it() {
        assert_eq!(
            stem(&["https://smartdatamodels.org/dataModel.Building/Building"]),
            "https%3A%2F%2Fsmartdatamodels.org%2FdataModel.Building%2FBuilding"
        );
        assert_eq!(stem(&["https://example.org/a+b%2F"]), "https%3A%2F%2Fexample.org%2Fa%2Bb%252F");
        assert_eq!(stem(&["https://example.org/t?q=a*b"]), "https%3A%2F%2Fexample.org%2Ft%3Fq=a%2Ab");
    }

    #[test]
    fn types_of_one_set_in_different_orders_share_a_stem_and_distinct_sets_do_not() {
        assert_eq!(TypeFileStem::of(&types(&["ex:A", "B"])), TypeFileStem::of(&types(&["B", "ex:A"])));
        assert_ne!(TypeFileStem::of(&types(&["A", "B"])), TypeFileStem::of(&types(&["A"])));
    }
}
