use crate::{json_array::json_array, json_kind::JsonKind, types_listing::listed_type::ListedType};
use thiserror::Error;

/// Why a body is no page of the list of entity types a broker holds.
#[derive(Debug, Error)]
pub enum TypesDefect {
    /// The body is no JSON, with the parser's reason in the message, as `json_array` says.
    #[error("the list of entity types is no JSON: {reason}")]
    NotJson {
        /// Why the body is no JSON.
        reason: serde_json::Error,
    },

    /// The body is JSON, but no array.
    #[error("the list of entity types is a JSON {found}, not an array")]
    NotAnArray {
        /// What the body is.
        found: JsonKind,
    },

    /// An item of the array is no entity type with its count and its attributes, with the parser's
    /// reason in the message, as `json_array` says of a body that is no JSON.
    #[error("item {position} of the list of entity types is no entity type with its count and its attributes: {reason}")]
    NotAType {
        /// The item's place in the list, counted from 1.
        position: usize,
        /// Why the item is none.
        reason: serde_json::Error,
    },
}

/// Reads the body of a broker's `200` to a types request: a JSON array of the entity types it holds,
/// in its order, empty when the page holds none.
///
/// # Errors
///
/// Returns [`TypesDefect::NotJson`] for a body that is no JSON, [`TypesDefect::NotAnArray`] for one
/// that is no array, and [`TypesDefect::NotAType`] for the first item that is no entity type with its
/// count and its attributes.
pub fn read_types_page(body: &[u8]) -> Result<Vec<ListedType>, TypesDefect> {
    json_array(body, |reason| TypesDefect::NotJson { reason }, |found| TypesDefect::NotAnArray { found })?
        .into_iter()
        .zip(1..)
        .map(|(item, position)| serde_json::from_value(item).map_err(|reason| TypesDefect::NotAType { position, reason }))
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{
        json_kind::JsonKind,
        types_listing::types_page::{TypesDefect, read_types_page},
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn the_answer_orion_gives_is_read_in_its_order() {
        let body = br#"[{"type":"Bus","attrs":{"level":{"types":["Number"]}},"count":2},{"type":"Ferry","attrs":{"level":{"types":["Number"]}},"count":1},{"type":"Tram","attrs":{"level":{"types":["Number"]}},"count":4}]"#;

        let types = read_types_page(body).unwrap();

        assert_eq!(
            types
                .iter()
                .map(|listed| (listed.entity_type().to_string(), listed.count(), listed.attributes().len()))
                .collect::<Vec<_>>(),
            [("Bus".to_owned(), 2, 1), ("Ferry".to_owned(), 1, 1), ("Tram".to_owned(), 4, 1)]
        );
    }

    #[test]
    fn an_empty_array_lists_no_type() {
        assert_eq!(read_types_page(b"[]").unwrap(), []);
    }

    #[test]
    fn a_body_that_is_no_json_or_no_array_is_refused_naming_what_it_is() {
        assert!(matches!(read_types_page(b"<html>"), Err(TypesDefect::NotJson { .. })));
        let error = read_types_page(br#"{"error":"x"}"#).unwrap_err();

        assert!(matches!(error, TypesDefect::NotAnArray { found: JsonKind::Object }), "{error:?}");
        assert_eq!(error.to_string(), "the list of entity types is a JSON object, not an array");
    }

    #[test]
    fn an_item_that_is_no_entity_type_is_refused_naming_its_place_and_why() {
        let error = read_types_page(br#"[{"type":"Bus","attrs":{},"count":2},{"type":"Tram","attrs":{}}]"#).unwrap_err();

        assert!(
            matches!(&error, TypesDefect::NotAType { position: 2, reason } if reason.to_string().contains("missing field `count`")),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "item 2 of the list of entity types is no entity type with its count and its attributes: missing field `count`"
        );
    }
}
