use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, type_name::TypeName};

/// What joins the types of an entity of several types in the name of the file holding them.
const TYPE_SEPARATOR: char = '+';

/// The name, without its extension, of the file holding the entities of `entity_type`: each type as
/// it is written, joined by `+` for an entity of several (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
///
/// A type name is its own file name. A type that is an IRI holds characters no file name can on some
/// system, `/` everywhere and `:`, `?` and `*` on Windows, so in an IRI `%`, `+` and each of those is
/// percent-encoded, keeping one file per distinct set of types: `+` as `%2B`, so no type is mistaken
/// for a separator. An IRI holds no other character a file name cannot (RFC 3987 clause 2.2).
#[must_use]
pub fn type_file_stem(entity_type: &EntityTypes) -> String {
    let mut stem = String::new();
    for (index, type_name) in entity_type.types().iter().enumerate() {
        if index > 0 {
            stem.push(TYPE_SEPARATOR);
        }
        match type_name {
            TypeName::Name(name) => stem.push_str(name.as_str()),
            TypeName::Iri(iri) => push_encoded(&mut stem, iri.as_str()),
        }
    }
    stem
}

/// Appends `iri` to `stem`, every character a file name cannot hold, and `%` and `+`, encoded.
fn push_encoded(stem: &mut String, iri: &str) {
    for character in iri.chars() {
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
    use crate::file::type_file_stem::type_file_stem;
    use cassiopeia_ngsi_ld::entity::{entity_types::EntityTypes, type_name::TypeName};
    use pretty_assertions::assert_eq;
    use vec1::Vec1;

    fn types(texts: &[&str]) -> EntityTypes {
        EntityTypes::from(Vec1::try_from_vec(texts.iter().map(|text| TypeName::new(text).unwrap()).collect()).unwrap())
    }

    #[test]
    fn a_type_name_is_its_own_file_name() {
        assert_eq!(type_file_stem(&types(&["WeatherObserved"])), "WeatherObserved");
        assert_eq!(type_file_stem(&types(&["ex:Device"])), "ex:Device");
    }

    #[test]
    fn several_types_are_joined_in_order() {
        assert_eq!(type_file_stem(&types(&["Building", "Venue"])), "Building+Venue");
    }

    #[test]
    fn an_iri_is_encoded_where_a_file_name_cannot_hold_it() {
        assert_eq!(
            type_file_stem(&types(&["https://smartdatamodels.org/dataModel.Building/Building"])),
            "https%3A%2F%2Fsmartdatamodels.org%2FdataModel.Building%2FBuilding"
        );
        assert_eq!(
            type_file_stem(&types(&["https://example.org/a+b%2F"])),
            "https%3A%2F%2Fexample.org%2Fa%2Bb%252F"
        );
        assert_eq!(
            type_file_stem(&types(&["https://example.org/t?q=a*b"])),
            "https%3A%2F%2Fexample.org%2Ft%3Fq=a%2Ab"
        );
    }
}
