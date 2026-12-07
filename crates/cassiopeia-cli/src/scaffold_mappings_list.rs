use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
use serde_json::Value;

/// The text of the `mappings` list a scaffold writes beside its mappings, ready to paste as an
/// `ngsi-v2` input's `mappings`: a JSON5 array of `{ collection, mapping }`, one entry to a line, four
/// spaces of indent and a trailing comma, in the order of `entries`.
///
/// Each entry's `collection` is the NGSI-v2 type exactly as the broker serves it, since that is what
/// a record's collection is and what routing compares, and its `mapping` the file name the mapping
/// is written under, beside the list.
#[must_use]
pub fn mappings_list(entries: &[(&EntityType, &str)]) -> String {
    let mut text = entries.iter().fold(String::from("[\n"), |mut text, (collection, file)| {
        text.push_str("    { collection: ");
        text.push_str(&quoted(collection.as_str()));
        text.push_str(", mapping: ");
        text.push_str(&quoted(file));
        text.push_str(" },\n");
        text
    });
    text.push_str("]\n");
    text
}

/// `text` as a JSON string, escaped as JSON escapes it, which JSON5 reads as the same text.
fn quoted(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

#[cfg(test)]
mod tests {
    use crate::scaffold_mappings_list::mappings_list;
    use cassiopeia_ngsi_v2::entity::entity_type::EntityType;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_type_is_one_line_of_its_collection_and_file() {
        let types = ["Alert", "Room-1"].map(|served| EntityType::from(served.to_owned()));

        assert_eq!(
            mappings_list(&[(&types[0], "Alert.json5"), (&types[1], "Room_1.json5")]),
            "[\n    { collection: \"Alert\", mapping: \"Alert.json5\" },\n    { collection: \"Room-1\", mapping: \"Room_1.json5\" },\n]\n"
        );
    }

    #[test]
    fn a_collection_is_escaped_as_json_escapes_it() {
        let quoted = EntityType::from("A \"B\"".to_owned());

        assert_eq!(
            mappings_list(&[(&quoted, "A.json5")]),
            "[\n    { collection: \"A \\\"B\\\"\", mapping: \"A.json5\" },\n]\n"
        );
    }
}
